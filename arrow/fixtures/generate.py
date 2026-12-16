#!/usr/bin/env python3
"""Regenerate compact Arrow IPC fixtures; requires pyarrow (tested with 21.0.0)."""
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
