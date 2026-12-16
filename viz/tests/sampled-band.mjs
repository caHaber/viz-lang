import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from "node:fs"
import {join} from "node:path"
import {createRuntime} from "../web/engine.js"

const wasm=readFileSync(process.argv[2]??new URL("../../target/viz/viz.wasm",import.meta.url))
const native=process.argv[3]
const runtime=await createRuntime(wasm,{compute:"wasm"})
const source=`chart trace(x:f64,y:f64,lo:f64,hi:f64) {
    missing gap; axes "Time", "Voltage"; units "s", "mV";
    sample minmax(21); uncertainty(lo,hi);
    line(x,y);
}`
const extrema=new Map([
  [1,[-50,-51,1]],[2,[50,-1,51]],[3,[0,-120,1]],[4,[0,-1,120]],
  [6,[-10,-11,1]],[7,[10,-1,11]],[8,[0,-35,1]],[9,[0,-1,35]],
])
const rows=Array.from({length:27},(_,i)=>[i,...extrema.get(i%14)??[0,-1,1]])
rows[13][2]=null
const sourceRows=[0,1,2,3,4,6,7,8,9,12,13,14,15,16,17,18,20,21,22,23,26]
try {
  const bound=await runtime.prepare(source,"trace",rows)
  const {execution,...filing}=bound
  const sample=execution.sampling
  assert.equal(execution.target,"Wasm")
  assert.equal(execution.transfers.readback,0) // CPU sampling has no device pass.
  assert.equal(sample.preserves_uncertainty,true)
  assert.equal(sample.gap_slots,1)
  assert.deepEqual(sample.projected_gaps,[[13,14]])
  assert.deepEqual(sample.source_rows,sourceRows)
  assert.deepEqual(filing.axes,["Time (s)","Voltage (mV)",""])
  assert.deepEqual(filing.uncertainty,sourceRows.map(i=>i===13?null:rows[i].slice(2)))
  assert.deepEqual(filing.series[0].points,sourceRows.map(i=>i===13?null:[i,rows[i][1],0]))
  const graph=runtime.graph(source,"trace")
  assert.deepEqual(graph.nodes.sampling.metadata.extrema,["min_y","max_y","min_lower","max_upper"])
  assert.equal(graph.nodes.sampling.metadata.buckets,"per_visible_run")
  assert.ok(graph.nodes.sampling.input_nodes.includes("uncertainty"))
  const scene=runtime.layout(filing,640,480)
  assert.ok(scene.ranges[1][0]<=-120&&scene.ranges[1][1]>=120)
  assert.deepEqual(scene.hits.map(hit=>sourceRows[hit.index]),sourceRows.filter(i=>i!==13))

  const typedRows=rows.map(row=>row.slice())
  typedRows[0][1]=-0
  typedRows[13][2]=-1
  const handle=runtime.table(["x","y","lo","hi"],Float32Array.from(typedRows.flat()))
  try {
    const typedSource=source.replace("line(x,y);","line(x,y) when x != 13.0;")
    const typed=await runtime.prepareTable(typedSource,"trace",handle,{resident:false})
    assert.deepEqual(typed.execution.sampling,sample)
    assert.ok(Object.is(typed.series[0].points[0][1],-0))
    assert.deepEqual(typed.uncertainty,filing.uncertainty)
  } finally { handle.destroy() }

  await assert.rejects(runtime.prepare(source.replace("minmax(21)","minmax(12)"),"trace",rows),{code:"E_SAMPLE_BUDGET"})
  const invalid=structuredClone(rows)
  invalid[5][2]=1
  await assert.rejects(runtime.prepare(source,"trace",invalid),{code:"E_UNCERTAINTY"})
  await assert.rejects(runtime.prepare(source.replace("missing gap","missing reject"),"trace",rows),{code:"E_ROW"})

  if(native){
    const temporary=mkdtempSync("target/sampled-band-")
    try{
      const file=join(temporary,"trace.viz")
      writeFileSync(file,source)
      const args=["plot",file,"trace","-"]
      const options={input:JSON.stringify(rows),encoding:"utf8"}
      assert.deepEqual(JSON.parse(execFileSync(native,[...args,"--json-chart"],options)),filing)
      assert.deepEqual(JSON.parse(execFileSync(native,args,options)).sampling,sample)
    } finally { rmSync(temporary,{recursive:true}) }
  }
}finally{runtime.destroy()}
console.log(native?"Native and Wasm sampled bands agree":"Wasm sampled band and provenance passed")
