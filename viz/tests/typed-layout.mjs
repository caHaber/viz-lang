// The one-call reference renderer and existing typed + JSON route must return
// the same owned scenes. A reference API may never bypass device requirements.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"

const read=name=>readFileSync(new URL("../../"+name,import.meta.url))
const binary=await WebAssembly.compile(read("target/viz/viz.wasm"))
const runtime=await createRuntime(binary,{compute:"wasm"})
const other=await createRuntime(binary,{compute:"wasm",layoutFormat:"json"})
const series="pub chart points(x:f64,y:f64){missing reject;axes \"Time\",\"Height\";units \"s\",\"m\";scatter(x,y);}"
const rowCount=4096
const values=Float32Array.from({length:2*rowCount},(_,i)=>i%2?Math.sin(i/350):i/2)
const speed="pub chart bands(x:f64,y:f64){missing gap;uncertainty(y-0.25,y+0.25);line(x,y);}"
const sample=read("viz/examples/envelope.viz").toString().replace("2048","96")
  .replace("24500.0","1850.0").replace("26000.0","2100.0")
const inputs=[
  [series,"points",["x","y"],values],
  [speed,"bands",["x","y"],values.subarray(0,800)],
  [sample,"envelope",["sample","signal"],values],
  [read("examples/statistics/latency.viz").toString(),"latency",["sample","ms"],new Int32Array([0,0,1,300,2,1001,3,60000])],
  ["pub chart bins_test(x:f64){missing reject;bins 10;histogram(x);}","bins_test",["x"],new Float32Array([0,.25,.5,.5,.9,1])],
]
for(const [source,name,columns,data] of inputs){
  const input=runtime.table(columns,data)
  const model=await runtime.prepareTable(source,name,input)
  const active=runtime.retainTableLayout(source,null,input,680,380)
  assert.equal(active.execution.id,model.execution.id)
  assert.equal(active.execution.name,name)
  assert.equal(active.execution.target,"Wasm")
  assert.deepEqual(active.execution.stages,model.execution.stages)
  assert.deepEqual(active.execution.transfers,{upload:0,readback:0})
  assert.equal(active.execution.input.bytes,data.byteLength)
  assert.equal(active.descriptor.kind,model.kind)
  assert.deepEqual(active.descriptor.axes,model.axes)
  assert.deepEqual(active.descriptor.series,model.series.map(({name,color,points})=>({name,color,slots:points.length})))
  assert.ok(active.report().retention_charge_bytes>=active.descriptor.series[0].slots*24)
  assert.equal(active.report().table_input_bytes,data.byteLength)
  assert.ok(active.report().setup_request_bytes<source.length+220)
  if(name==="envelope"){
    assert.equal(active.execution.sampling.gap_slots,1)
    assert.deepEqual(active.execution.sampling,model.execution.sampling)
  }
  if(name==="points"){
    assert.ok(active.report().reply_json_bytes<20_000)
    assert.equal(active.report().hit_copy_bytes,rowCount*48)
    assert.equal(active.scene.hits[321].value[0],321)
    assert.equal(active.scene.hits[321].value[1],values[643])
  }
  const scene=active.scene
  assert.deepEqual(scene,other.layout(model,680,380))
  assert.throws(()=>other.retainTableLayout(source,name,input,680,380),{code:"E_DENSE"})
  input.destroy()
  assert.throws(()=>runtime.retainTableLayout(source,name,input,680,380),{code:"E_DENSE"})
  assert.deepEqual(active.layout(935,490),other.layout(model,935,490))
  assert.deepEqual(scene,other.layout(model,680,380))
  assert.throws(()=>active.layout(2,2),{code:"E_LAYOUT"})
  assert.equal(active.report().resizes,1)
  active.destroy()
  assert.equal(active.scene,null)
}
function rejects(source,name,columns,data,code){
  const input=runtime.table(columns,data)
  try{assert.throws(()=>runtime.retainTableLayout(source,name,input,600,400),{code})}
  finally{input.destroy()}
}
rejects(series,"points",["y","x"],values,"E_DENSE_SCHEMA")
rejects(series,"points",["x","y"],new Int32Array([0,1]),"E_DENSE_PRECISION")
rejects(series,"points",["x","y"],new Float32Array([0,NaN]),"E_DENSE_VALUE")
rejects(series,"points",["x","y"],new Float32Array([0,1e-40]),"E_DENSE_VALUE")
rejects(series,"points",["x","y"],new Float32Array(50001*2),"E_LIMIT")
rejects(series,"unknown",["x","y"],values,"E_UNKNOWN")
rejects(series+speed,null,["x","y"],values,"E_CHART")
rejects(read("viz/examples/stream-lab.viz").toString(),"streamed_ridge",["x","y","z"],new Float32Array([0,1,2]),"E_PERFORMANCE")

// The two entry points share a budget. Invalid dimensions never reserve it.
const percentileSource=read("viz/examples/percentiles.viz").toString()
const quantileGraph=runtime.graph(percentileSource,"percentiles")
const quantiles=await runtime.prepare(percentileSource,"percentiles",[["a",-1.5],["a",3.5],["b",4],["b",6]])
const helper="std::stats::type7_interpolate"
assert.equal(quantiles.execution.data_helpers[helper],quantileGraph.dependency_groups.data.definitions[helper])
assert.equal(quantiles.series[1].points[0][1],1)
assert.equal(quantiles.series[1].points[1][1],5)
const small=runtime.table(["x","y"],values.subarray(0,16))
for(let i=0;i<17;i++)assert.throws(()=>runtime.retainTableLayout(series,null,small,4,4),{code:"E_LAYOUT"})
const copies=Array.from({length:16},()=>runtime.retainTableLayout(series,null,small,500,360))
assert.throws(()=>runtime.retainLayout(runtime.bind(series,"points",[[1,2],[3,4]]),500,360),{code:"E_LAYOUT_LIMIT"})
copies[0].destroy()
const last=runtime.retainTableLayout(series,null,small,500,360)
runtime.destroy()
assert.ok([...copies,last].every(c=>c.report().closed))
assert.throws(()=>runtime.table(["a"],values),{code:"E_DENSE"})
other.destroy()
console.log("Typed table layout, JSON reference parity, strict contracts, lifetime and transfer accounting passed")
