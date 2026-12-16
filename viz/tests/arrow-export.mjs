// Wasm-owned typed blocks → Arrow streams → independently decoded table.
// Set VIZ_PYARROW to a Python interpreter with PyArrow for an external reader.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {execFileSync} from "node:child_process"
import {createRuntime} from "../web/engine.js"

const wasm=await WebAssembly.compile(readFileSync(new URL("../../target/viz/viz.wasm",import.meta.url)))
const runtime=await createRuntime(wasm,{compute:"wasm"})
const other=await createRuntime(wasm,{compute:"wasm"})
const floats=new Float32Array([73,-0,0,1.25,-.5,-2.75,4,1,2,1,2,77]).subarray(1,11)
const integers=new Int32Array([-2147483648,2147483647,-1,0,1,2,3,4,5,6])
const name="joined"
const checks=[
  ['pub chart joined(x:f64,y:f64){missing reject;scatter(x,y);}',floats,"F32"],
  ['pub chart joined(x:i64,y:i64){missing reject;scatter(to_float(x),to_float(y));}',integers,"I32"],
]
const metadata={source:"Synthetic · signed boundary test","viz.recipe":"independent X and Y"}
const fields={x:{unit:"s"},y:{unit:"µm"}}
const options={metadata,fields,batchRows:2}
const external=process.env.VIZ_PYARROW
function pyArrow(bytes,type){
  execFileSync(external,["-c",`
import sys, math, pyarrow as pa
r = pa.ipc.open_stream(sys.stdin.buffer)
t = sys.argv[1]
assert r.schema.names == ['x','y']
assert r.schema.metadata[b'source'].decode() == 'Synthetic · signed boundary test'
assert r.schema[0].metadata[b'unit'] == b's'
assert r.schema[1].metadata[b'unit'].decode() == 'µm'
expected = pa.int32() if t=='I32' else pa.float32()
assert all(f.type == expected and not f.nullable for f in r.schema)
b = list(r)
assert [len(chunk) for chunk in b] == [2,2,1]
data = pa.Table.from_batches(b).to_pydict()
if t=='I32':
    assert data == dict(x=[-2**31,-1,1,3,5],y=[2**31-1,0,2,4,6])
else:
    assert data == dict(x=[-0.,1.25,-2.75,1,1],y=[0,-.5,4,2,2])
    assert math.copysign(1,data['x'][0]) == -1
`,type],{input:bytes})
}
try{
  const retained=[]
  for(const [source,values,type] of checks){
    const columns=["x","y"]
    const table=runtime.table(columns,values)
    columns.reverse()
    values.fill(91)
    assert.throws(()=>other.exportArrow(table),{code:"E_DENSE"})
    assert.throws(()=>runtime.exportArrow({...table}),{code:"E_DENSE"})
    const bytes=runtime.exportArrow(table,options)
    retained.push([bytes,bytes.slice()])
    assert.deepEqual(bytes.slice(-8),new Uint8Array([255,255,255,255,0,0,0,0]))
    assert.deepEqual(await other.inspectArrow(bytes),{
      bytes:bytes.length,format:"Arrow IPC",metadata,rows:5,batches:3,
      columns:["x","y"].map(name=>({name,type,metadata:fields[name]})),
    })
    const expected=await runtime.prepareTable(source,name,table)
    const read=await other.prepareArrow(source,name,bytes)
    assert.deepEqual(read.series,expected.series)
    assert.deepEqual(read.series[0].points[0],type==="I32"?[-2147483648,2147483647,0]:[-0,0,0])
    if(external)pyArrow(bytes,type)
    for(const bad of [null,[],{batchRows:0},{batchRows:1.5},{batchRows:NaN},{batchRows:null},{batchRows:"1"},
      {fields:{z:{unit:"s"}}},{fields:{y:{unit:null}}},{metadata:{key:1}},{metadata:new Map()},
      {metadata:{" ":"abc"}},{metadata:{source:"a".repeat(65536)}},{compression:"unknown"}])
      assert.throws(()=>runtime.exportArrow(table,bad),{code:"E_ARROW_EXPORT"})
    assert.deepEqual(runtime.exportArrow(table,options),bytes)
    table.destroy()
    assert.throws(()=>runtime.exportArrow(table),{code:"E_DENSE"})
  }
  for(const value of [NaN,Infinity,-Infinity]){
    const invalid=runtime.table(["x","y"],new Float32Array([0,1,0,value]))
    assert.throws(()=>runtime.exportArrow(invalid),/non-finite f32 at row 1, column y/)
    invalid.destroy()
  }
  const large=runtime.table(["x","y","z","time","alpha"],new Float32Array(65536*5))
  assert.throws(()=>runtime.exportArrow(large,{batchRows:1}),/4096 batches/)
  const packed=runtime.exportArrow(large)
  assert.equal((await other.inspectArrow(packed)).batches,2,"message body bound limits rows per batch")
  runtime.destroy()
  assert.throws(()=>runtime.exportArrow(large),{code:"E_DENSE"})
  for(const [bytes,copy] of retained)assert.deepEqual(bytes,copy,"a new export must not alias the first")
}finally{runtime.destroy();other.destroy()}
console.log("Arrow f32/i32 round trips, signed zero, units, table ownership and bounded IPC batches passed"+(external?" with PyArrow":""))
