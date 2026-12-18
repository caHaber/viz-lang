#!/usr/bin/env python3
"""Regenerate compact Arrow IPC fixtures; requires pyarrow (tested with 21.0.0)."""
import argparse
import json
from pathlib import Path
import pyarrow as pa
import pyarrow.ipc as ipc

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / 'arrow' / 'fixtures'
def source(path): return json.loads((ROOT / path).read_text())
def write_stream(name, schema, batches):
    with (OUT / name).open('wb') as f:
        with ipc.new_stream(f, schema, options=ipc.IpcWriteOptions(compression=None)) as w:
            for batch in batches: w.write_batch(batch)
def write_file(name, schema, batches):
    with (OUT / name).open('wb') as f:
        with ipc.new_file(f, schema, options=ipc.IpcWriteOptions(compression=None)) as w:
            for batch in batches: w.write_batch(batch)

def write_buoys():
    schema = pa.schema([
        pa.field('station', pa.string(), nullable=False),
        pa.field('sample_id', pa.int64(), nullable=False),
        pa.field('temperature', pa.float32(), nullable=False, metadata={'unit': 'degC'}),
        pa.field('oxygen', pa.float32(), metadata={'unit': 'mg/L'}),
        pa.field('drift', pa.float32(), nullable=False, metadata={'unit': 'm'}),
    ], metadata={'source': 'viz-lang synthetic buoy observations', 'license': 'CC0-1.0'})
    # Temperature and available oxygen values are drawn from the synthetic
    # 09:00 and 12:00 snapshots in viz/examples/buoys.json. Set a controlled
    # gap, use ordinal-aligned stations, and add synthetic IDs and drift.
    before = [
        ('B-12', 9007199254740992, 14.0, 8.5, -0.0),
        ('H-06', 9007199254740994, 15.7, 7.4, 0.0),
        ('N-04', 9007199254740995, 14.6, None, 0.0),
        ('C-07', 9007199254740996, 16.1, 7.7, 0.0),
    ]
    after = [
        ('B-12', 9007199254740993, 14.9, 8.6, 0.0),
        ('H-06', 9007199254740994, 16.0, None, 0.0),
        ('N-04', 9007199254740995, 17.1, 8.7, 0.0),
        ('C-07', 9007199254740996, 16.2, 7.5, 0.0),
        ('S-02', 9007199254740997, 17.9, 6.9, 0.0),
    ]
    for version, rows, sizes, time in [
        ('before', before, (1, 3), '09:00'),
        ('after', after, (2, 1, 2), '12:00'),
    ]:
        assert sum(sizes) == len(rows)
        with (OUT / f'buoy-{version}.arrows').open('wb') as stream:
            with ipc.new_stream(stream, schema, options=ipc.IpcWriteOptions(compression=None)) as writer:
                offset = 0
                for size in sizes:
                    records = [dict(zip(schema.names, row)) for row in rows[offset:offset + size]]
                    batch = pa.RecordBatch.from_pylist(records, schema=schema)
                    writer.write_batch(batch, custom_metadata={'snapshot_illustrative_utc': time})
                    offset += size


def write_utf8_layouts():
    schema = pa.schema([('species', pa.string()), ('petal_length', pa.float64())])
    iris = source('viz/examples/iris.json')
    petal = pa.array([row['petal'] for row in iris], pa.float64())
    species = [row['species'].encode() for row in iris]

    # Arrow C++ and Rust readers accept a 0-byte offsets buffer for a
    # zero-length string array, and earlier Arrow Java and Rust writers sent
    # one. PyArrow's builders always write one zero offset, so build it here.
    empty = pa.Array.from_buffers(pa.string(), 0, [None, pa.py_buffer(b''), pa.py_buffer(b'')])
    empty.validate(full=True)
    assert empty.buffers()[1].size == 0
    write_stream('iris-empty-batch.arrows', schema, [
        pa.RecordBatch.from_arrays([empty, pa.array([], pa.float64())], schema=schema),
        pa.RecordBatch.from_arrays([pa.array(species, pa.string()), petal], schema=schema),
    ])

    # The bytes under a null slot are undefined. Row 50 stands for a label an
    # upstream reader marked missing after it failed UTF-8 decoding, so the
    # slot keeps its Latin-1 bytes.
    species[50] = 'versicolor según'.encode('latin-1')
    payload = pa.array(species, pa.binary())
    validity = pa.array([row != 50 for row in range(len(species))], pa.bool_()).buffers()[1]
    masked = pa.Array.from_buffers(pa.string(), len(species),
        [validity, payload.buffers()[1], payload.buffers()[2]], null_count=1)
    masked.validate(full=True)
    write_stream('iris-null-species.arrows', schema,
        [pa.RecordBatch.from_arrays([masked, petal], schema=schema)])


args = argparse.ArgumentParser(description=__doc__)
args.add_argument('--buoy-only', action='store_true', help='write only the two buoy streams')
args.add_argument('--utf8-only', action='store_true', help='write only the two Iris string layout streams')
options = args.parse_args()
if options.buoy_only or options.utf8_only:
    if options.buoy_only: write_buoys()
    if options.utf8_only: write_utf8_layouts()
    raise SystemExit(0)

iris = source('viz/examples/iris.json')
fields = list(iris[0])
ischema = pa.schema([(k, pa.string() if isinstance(iris[0][k], str) else pa.float64()) for k in fields])
ibatches = [pa.RecordBatch.from_pylist(iris[i:i+64], schema=ischema) for i in range(0,len(iris),64)]
write_stream('iris.arrows', ischema, ibatches); write_file('iris.arrow', ischema, ibatches)

sschema = pa.schema([('i32',pa.int32()),('i64',pa.int64()),('f32',pa.float32()),('f64',pa.float64()),('bool',pa.bool_()),('utf8',pa.string())])
rows = [
 {'i32':-2147483648,'i64':-9223372036854775807,'f32':-1.25,'f64':-1.234567890123,'bool':True,'utf8':'alpha'},
 {'i32':-7,'i64':-9000000000,'f32':-0.0,'f64':-0.0,'bool':False,'utf8':'βeta'},
 {'i32':None,'i64':None,'f32':None,'f64':None,'bool':None,'utf8':None},
 {'i32':0,'i64':0,'f32':0.0,'f64':0.0,'bool':False,'utf8':''},
 {'i32':7,'i64':9000000000,'f32':1.5,'f64':1.234567890123,'bool':True,'utf8':'雪'},
 {'i32':2147483647,'i64':9223372036854775807,'f32':3.25,'f64':1e100,'bool':None,'utf8':'end'}]
sb=[pa.RecordBatch.from_pylist(rows[i:i+2],schema=sschema) for i in range(0,len(rows),2)]
write_stream('signed.arrows',sschema,sb)
lat=source('examples/statistics/latency.json')
ls=pa.schema([('sample',pa.int32()),('ms',pa.int32())]); write_stream('latency.arrows',ls,[pa.RecordBatch.from_pylist([{'sample':x,'ms':y} for x,y in lat],schema=ls)])
vals=[-3+i*.125 for i in range(49)]
ts=pa.schema([('x',pa.float32()),('y',pa.float32())]); terrain=[{'x':x,'y':y} for y in vals for x in vals]
write_stream('terrain.arrows',ts,[pa.RecordBatch.from_pylist(terrain,schema=ts)])

# A controlled surface with explicit coordinate and value metadata.
import math
ns = pa.schema([
    pa.field('x', pa.float32(), metadata={'unit':'km','axis':'east'}),
    pa.field('y', pa.float32(), metadata={'unit':'km','axis':'north'}),
    pa.field('z', pa.float32(), metadata={'unit':'cm','measure':'elevation'}),
], metadata={'frame':'local-enu','source':'viz-lang synthetic folded ridge'})
norm = [{'x':x, 'y':y, 'z':round(60+22*math.sin(x*1.3)*math.cos(y)+38*math.exp(-((x-0.9)**2+(y-1.2)**2)),5)}
        for y in vals for x in vals]
write_stream('normalized.arrows',ns,[pa.RecordBatch.from_pylist(norm[i:i+512],schema=ns) for i in range(0,len(norm),512)])
(ROOT / 'viz/examples/normalized.json').write_text(json.dumps([[r['x'],r['y'],r['z']] for r in norm],separators=(',',':'))+'\n')

write_buoys()
write_utf8_layouts()
