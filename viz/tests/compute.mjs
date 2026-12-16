// Exercise the compiler's WebGPU ABI in a real Chrome process. These checks
// deliberately use the browser runtime also used by the Studio page.
import {buildStandalone} from "./build.mjs"
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {createServer} from "node:http"
import {readFileSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {resolve, sep} from "node:path"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const root=new URL("../../",import.meta.url)
const repo=fileURLToPath(root)
buildStandalone()
const wasm=readFileSync(new URL("target/viz/viz.wasm",root))
const z3=new URL("target/solver/bin/z3",root)
const env={...process.env}
try { readFileSync(z3); env.VIZ_Z3=fileURLToPath(z3) } catch {}

// `viz kernel` returns the compiler checked kernel and its native proof receipt.
function kernel(sourcePath,name){
  const cmd=process.env.VIZ_BIN
  const raw=execFileSync(cmd||"cargo",[...(cmd?[]:["run","--quiet","--locked","--offline","--"]),"kernel",sourcePath,name],
    {cwd:repo,env,encoding:"utf8"})
  const result=JSON.parse(raw)
  assert.ok(result.kernel,"kernel command omitted kernel metadata")
  return result
}

const latency=kernel("examples/statistics/latency.viz","latency")
assert.ok(latency.receipt,"latency kernel needs a proof receipt")
const site=resolve(repo,"target/viz")
const server=createServer((request,response)=>{
  const pathname=decodeURIComponent(new URL(request.url,"http://localhost").pathname)
  const path=resolve(site,"."+pathname)
  if(path!==site&&!path.startsWith(site+sep)){response.writeHead(403).end();return}
  try {
    const body=readFileSync(path)
    const type=path.endsWith(".js")?"text/javascript":path.endsWith(".wasm")?"application/wasm":"text/html"
    response.writeHead(200,{"content-type":type}).end(body)
  } catch { response.writeHead(404).end() }
})
await new Promise(resolve=>server.listen(0,"127.0.0.1",resolve))
const browser=await launchChrome()
try {
  const page=await browser.newPage()
  const address=server.address()
  await page.goto(`http://127.0.0.1:${address.port}/viz-lang-Studio.html`)
  const info=await webGpuAdapter(page)
  assert.ok(info,"Chrome must expose a WebGPU adapter in a secure context")
  assert.ok(!info.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1",
    "Set VIZ_ALLOW_SOFTWARE_GPU=1 to run compute tests on a software adapter")


  const input=[[0,12],[1,1000],[2,1300],[3,60000]]
  const source=readFileSync(new URL("examples/statistics/latency.viz",root),"utf8")
  const range=readFileSync(new URL("viz/examples/extrema.viz",root),"utf8")
  const iris=JSON.parse(readFileSync(new URL("viz/examples/iris.json",root)))
  const limits=readFileSync(new URL("bench/fixtures/extrema.viz",root),"utf8")
  const result=await page.evaluate(async({wasm,receipt,source,input,range,iris,limits})=>{
    const {createRuntime}=await import("./engine.js")
    const bytes=Uint8Array.from(atob(wasm),c=>c.charCodeAt(0))
    const runtime=await createRuntime(bytes,{receipts:[receipt]})
    const gpu=await runtime.prepare(source,"latency",input)
    const reference=runtime.bind(source,"latency",input)
    const edited=source.replace("ms > 1000","ms > 900")
    const stale=await runtime.prepare(edited,"latency",input)
    const staleReference=runtime.bind(edited,"latency",input)
    const noProofRuntime=await createRuntime(bytes)
    const unproved=await noProofRuntime.prepare(source,"latency",input)
    noProofRuntime.destroy()
    const forged=structuredClone(receipt)
    forged.proved.capped_ms.query="0".repeat(64)
    const forgedRuntime=await createRuntime(bytes,{receipts:[forged]})
    const rejectedProof=await forgedRuntime.prepare(source,"latency",input)
    forgedRuntime.destroy()
    let precondition
    try { await runtime.prepare(source,"latency",[[0,60001]]) }
    catch(e) { precondition={code:e.code,message:e.message} }
    const intervals=await runtime.prepare(range,"extrema",iris)
    const compact=chart=>({execution:chart.execution,points:chart.series.map(s=>s.points)})
    const rows=Array.from({length:270},(_,i)=>[i%2,i===15?null:i-128])
    rows.push([9,null],[2,0],[3,2**40],[3,-(2**40)],[4,2**-40],[4,-(2**-40)])
    rows.push([5,1+1e-12],[5,1],[6,-0],[6,0])
    const bounds=await runtime.prepare(limits,"limits",rows)
    const exact=runtime.bind(limits,"limits",rows)
    const outside=await runtime.prepare(limits,"limits",[[0,2**41],[0,-(2**41)]])
    runtime.destroy()
    return {
      intervals:compact(intervals),bounds:compact(bounds),exact:compact(exact),outside:compact(outside),
      gpu:{execution:gpu.execution,points:gpu.series.map(s=>s.points)},
      reference:reference.series.map(s=>s.points),
      stale:{execution:stale.execution,points:stale.series.map(s=>s.points),reference:staleReference.series.map(s=>s.points)},
      unproved:{execution:unproved.execution,points:unproved.series.map(s=>s.points)},
      rejectedProof:{execution:rejectedProof.execution,points:rejectedProof.series.map(s=>s.points)},
      precondition,
    }
  },{wasm:wasm.toString("base64"),receipt:latency.receipt,source,input,range,iris,limits})
  const {gpu,reference}=result
  assert.equal(gpu.execution.target,"WebGPU compute",JSON.stringify(gpu.execution))
  assert.equal(gpu.execution.precision,"i32")
  assert.deepEqual(gpu.points,reference)
  assert.deepEqual(gpu.points[0],[[0,12,0],[1,1000,0],[2,1000,0],[3,1000,0]])
  assert.ok(gpu.execution.workgroups>0)

  for(const reduced of [result.intervals,result.bounds]){
    assert.equal(reduced.execution.target,"WebGPU compute",JSON.stringify(reduced.execution))
    assert.equal(reduced.execution.precision,"f32")
    assert.equal(reduced.execution.workgroups,reduced.execution.groups.length)
    assert.equal(reduced.execution.transfers.readback,2*16*reduced.execution.groups.length)
    assert.equal(reduced.execution.transfers.upload,8*reduced.execution.groups.reduce((a,b)=>a+b,0))
  }
  assert.deepEqual(result.intervals.execution.groups,[50,50,50])
  for(const [group,center,radius] of result.intervals.points[0]){
    const species=["setosa","versicolor","virginica"][group]
    const values=iris.filter(row=>row.species===species).map(row=>row.petal)
    assert.ok(Math.abs(center-radius-Math.min(...values))<1e-6)
    assert.ok(Math.abs(center+radius-Math.max(...values))<1e-6)
  }
  assert.deepEqual(result.bounds.execution.groups,[135,134,1,2,2,2,2])
  // The f32 device can collapse a narrow interval and choose either zero sign.
  assert.deepEqual(result.exact.points.map(points=>points[5][1]),[1,1+1e-12])
  assert.deepEqual(result.bounds.points.map(points=>points.map(point=>point[1]+0)),[
    [-128,-127,0,-(2**40),-(2**-40),1,0],[140,141,0,2**40,2**-40,1,0]])
  assert.equal(result.outside.execution.target,"Wasm")
  assert.match(result.outside.execution.reason,/outside the safe f32 reduction range/)
  assert.deepEqual(result.outside.points.map(points=>points[0][1]),[-(2**41),2**41])

  // A receipt is bound to the checked function body and solver query. Stale
  // edits and proof tampering must take the regular Wasm path.
  for(const fallback of [result.stale,result.unproved,result.rejectedProof]){
    assert.notEqual(fallback.execution.target,"WebGPU compute")
    assert.deepEqual(fallback.points,fallback.reference||reference)
  }

  // A row outside the proof precondition cannot be narrowed to i32. Wasm
  // rechecks it and returns the ordinary row diagnostic.
  assert.ok(result.precondition,"invalid precondition must be rechecked by Wasm")
  assert.match(result.precondition.message,/requires clause|precondition|60000/i)
  console.log("Chrome WebGPU kernel compute passed",info.architecture||"adapter",info.software?"software":"hardware",gpu.execution.workgroups,"workgroups")
  await page.close()
} finally {
  await browser.close()
  await new Promise(resolve=>server.close(resolve))
}
