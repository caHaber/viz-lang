import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"
import {ridgeFractionFixture} from "../web/fraction-reference.js"

const root=new URL("../../",import.meta.url)
const read=path=>readFileSync(new URL(path,root))
const sourcePath="viz/examples/stream-lab.viz",dataPath="arrow/fixtures/normalized.arrows"
const source=read(sourcePath).toString(),arrow=read(dataPath)
const runtime=await createRuntime(readFileSync(process.argv[2]??new URL("target/viz/viz.wasm",root)),{compute:"wasm"})
try{
  const rows=await ridgeFractionFixture(runtime,source,arrow)
  assert.equal(rows.length,28)
  assert.equal(rows.reduce((sum,row)=>sum+row[2],0),2401)
  assert.equal(rows.reduce((sum,row)=>sum+row[3],0),25*49)
  assert.deepEqual(rows[8],[8,28,246,142])
  assert.deepEqual(rows[27],[27,28,13,0])

  const helper=runtime.compiler.graph(source,"streamed_ridge").nodes["links/normalization"].metadata
  const normalized=runtime.linkedNormalize([[-0,2,0],[1,2,4],[2,2,8]],helper.id)
  assert.deepEqual([...normalized],[0,.5,0,.5,.5,.5,1,.5,1])
  assert.equal(Object.is(normalized[0],-0),false)
  assert.deepEqual([...runtime.linkedNormalize([],helper.id)],[])
  assert.throws(()=>runtime.linkedNormalize([[1,2,3]],"stale"),{code:"E_STALE"})
  assert.throws(()=>runtime.linkedNormalize([[1e-40,2,3]],helper.id),{code:"E_LINK_NORMALIZATION"})

  // Independent fixture oracle uses the paired JSON records and the physical
  // split at x=0 km on this symmetric grid. Float64 ratios suffice here:
  // none of the interior sample positions changes bins at a Float32 tie.
  const points=JSON.parse(read("viz/examples/normalized.json"))
  const elevations=points.map(point=>point[2])
  const low=Math.min(...elevations),high=Math.max(...elevations)
  const expected=Array.from({length:28},(_,bin)=>[bin,28,0,0])
  for(const [x,,z] of points){
    const i=Math.min(27,Math.floor(28*(z-low)/(high-low)))
    expected[i][2]++
    if(x<=0)expected[i][3]++
  }
  assert.deepEqual(rows,expected)

  await assert.rejects(ridgeFractionFixture(runtime,source.replace("z / 100.0","z / 200.0"),arrow),/projection and schema/)
  await assert.rejects(ridgeFractionFixture(runtime,source.replace("projection x, y","projection y, x"),arrow),/projection and schema/)
  const customSelection=source.replace("histogram z, 28;","histogram z, 28; using linked_bin, any_selected;")
  await assert.rejects(ridgeFractionFixture(runtime,
    `use std::links::linked_bin;
     fn any_selected(x:f64,y:f64,z:f64,left:f64,bottom:f64,right:f64,top:f64,low:f64,high:f64)->bool {true}
     ${customSelection}`,arrow),/standard bin and selection/)
  await assert.rejects(ridgeFractionFixture(runtime,source,new Uint8Array(65537)),/bounded Arrow IPC/)
  await assert.rejects(ridgeFractionFixture(runtime,source,read("arrow/fixtures/terrain.arrows")))

  if(process.env.VIZ_GALLERY_GPU==="1"){
    const native=JSON.parse(execFileSync(process.env.VIZ_BIN||"target/debug/viz",[
      "stream-review",new URL(sourcePath,root).pathname,"streamed_ridge",new URL(dataPath,root).pathname,
      "2401","--brush","0","0","0.5","1","--brush-fraction","--fraction-bin","8","--inspect",
    ]))
    const histogram=native.inspection.histogram
    assert.deepEqual(histogram.all_bins,rows.map(row=>row[2]))
    assert.deepEqual(histogram.brushed_bins,rows.map(row=>row[3]))
    const bin=native.brush_fraction.bin_inspection
    assert.equal(bin.guard_code,0)
    assert.equal(bin.readback_bytes,24)
    assert.equal(native.transfers.automatic_readback_bytes,0)
    assert.ok(Math.abs(bin.mark[0]-8.5/28)<1e-6)
    assert.ok(Math.abs(bin.mark[1]-142/246)<1e-6)
  }
  console.log("Ridge fraction fixture agrees with the independent JSON grid"+(process.env.VIZ_GALLERY_GPU==="1"?" and native GPU counters":""))
}finally{runtime.destroy()}
