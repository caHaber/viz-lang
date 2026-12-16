// Browser runtime and rendering benchmark. Build with `node viz/build.mjs`
// before running; this script excludes build, browser startup, and file IO.
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {createServer} from "node:http"
import {readFileSync,writeFileSync,mkdirSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {resolve,sep,dirname} from "node:path"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const root=new URL("../../",import.meta.url), repo=fileURLToPath(root)
const site=resolve(repo,"target/viz")
const args=process.argv.slice(2)
function option(name,fallback){const i=args.indexOf(name);return i<0?fallback:args[i+1]}
const out=resolve(repo,option("--out","target/bench/browser.json"))
const samples=Number(option("--samples","5"))
assert.ok(Number.isInteger(samples)&&samples>0,"--samples must be a positive integer")
const files={wasm:readFileSync(resolve(site,"viz.wasm")).toString("base64"),
  iris:readFileSync(resolve(repo,"arrow/fixtures/iris.arrows")).toString("base64"),
  terrain:readFileSync(resolve(repo,"arrow/fixtures/terrain.arrows")).toString("base64"),
  source:readFileSync(resolve(repo,"examples/statistics/latency.viz"),"utf8")}
const childEnv={...process.env}
if(!childEnv.VIZ_Z3)try{readFileSync(resolve(repo,"target/solver/bin/z3"));childEnv.VIZ_Z3=resolve(repo,"target/solver/bin/z3")}catch{}
const kernel=JSON.parse(execFileSync("cargo",["run","--quiet","--locked","--offline","--","kernel","examples/statistics/latency.viz","latency"],{cwd:repo,env:childEnv,encoding:"utf8"}))
assert.ok(kernel.receipt,"latency kernel proof receipt missing")
const server=createServer((req,res)=>{
  const path=resolve(site,"."+decodeURIComponent(new URL(req.url,"http://localhost").pathname))
  if(path!==site&&!path.startsWith(site+sep)){res.writeHead(403).end();return}
  if(new URL(req.url,"http://localhost").pathname==="/"){res.writeHead(200,{"content-type":"text/html"}).end("<!doctype html><meta charset=utf-8><body></body>");return}
  try{const body=readFileSync(path);res.writeHead(200,{"content-type":path.endsWith(".js")?"text/javascript":path.endsWith(".wasm")?"application/wasm":"text/html"}).end(body)}
  catch{res.writeHead(404).end()}
})
await new Promise(r=>server.listen(0,"127.0.0.1",r))
const browser=await launchChrome()
try{
 const page=await browser.newPage({viewport:{width:900,height:550},deviceScaleFactor:1})
 await page.goto(`http://127.0.0.1:${server.address().port}/`)
 const adapter=await webGpuAdapter(page)
 assert.ok(adapter,"The browser benchmark requires WebGPU")
 assert.ok(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1",
   "Set VIZ_ALLOW_SOFTWARE_GPU=1 to benchmark a software adapter")
 console.log("Browser benchmark adapter",adapter)
 const result=await page.evaluate(async({files,samples,receipt})=>{
  const bytes=Uint8Array.from(atob(files.wasm),c=>c.charCodeAt(0))
  const source=files.source, kernelSource=source.split("pub chart")[0], rows=Array.from({length:2048},(_,i)=>[i,(i*97)%60001])
  const nums={}, metadata={}
  const time=async fn=>{const t=performance.now();const value=await fn();return {ms:performance.now()-t,value}}
  const wasmTimes=[],instanceTimes=[],kernelFirst=[],kernelCached=[],cpu=[],gpu=[],layouts=[]
  for(let i=0;i<samples;i++)wasmTimes.push((await time(()=>WebAssembly.compile(bytes))).ms)
  const module=await WebAssembly.compile(bytes)
  for(let i=0;i<samples;i++)instanceTimes.push((await time(()=>WebAssembly.instantiate(module,{}))).ms)
  const runtime=await (await import("./engine.js")).createRuntime(bytes,{compute:"wasm"})
  kernelFirst.push((await time(()=>runtime.std.wasm.compile(kernelSource,"capped_ms"))).ms)
  // Average hot compilations over a batch. One invocation can be shorter
  // than Chrome's reduced timer precision in an ordinary browser context.
  async function perCall(fn,n){
    const start=performance.now()
    for(let i=0;i<n;i++)await fn()
    return (performance.now()-start)/n
  }
  for(let i=0;i<samples;i++)kernelCached.push(await perCall(()=>runtime.std.wasm.compile(kernelSource,"capped_ms"),512))
  for(let i=0;i<samples;i++)cpu.push((await time(()=>runtime.prepare(source,"latency",rows))).ms)
  const chart=runtime.bind(source,"latency",rows)
  for(let i=0;i<samples;i++)layouts.push((await time(()=>runtime.layout(chart,900,550))).ms)
  for(const f of [files.iris,files.terrain]){
   const data=Uint8Array.from(atob(f),c=>c.charCodeAt(0));const info=await runtime.inspectArrow(data)
   metadata[info.schema||`arrow_${Object.keys(metadata).length}`]={bytes:data.byteLength,rows:info.rows??null}
  }
  const gpuRuntime=await (await import("./engine.js")).createRuntime(bytes,{receipts:[receipt]})
  let exec, chartExecution
  for(let i=0;i<samples;i++){
   const r=await time(()=>gpuRuntime.prepare(source,"latency",rows));gpu.push(r.ms);chartExecution=r.value.execution
   if(chartExecution.target!=="WebGPU compute")throw Error("WebGPU compute unavailable: "+JSON.stringify(chartExecution))
  }
  exec=chartExecution
  const {createView}=await import("./view.js")
  const node=document.createElement("div");Object.assign(node.style,{width:"900px",height:"550px"});document.body.append(node)
  const tMount=performance.now()
  const view=await createView(node,runtime)
  nums["render.webgpu.initialize_ms"]=[performance.now()-tMount]
  if(view.renderer!=="WebGPU")throw Error("WebGPU renderer unavailable: "+view.renderer)
  const t=performance.now();view.update(chart);await view.ready()
  const first=performance.now()-t,redraw=[]
  for(let i=0;i<samples;i++){
   const start=performance.now();view.redraw();await view.ready();redraw.push(performance.now()-start)
  }
  nums["render.webgpu.first_ready_ms"]=[first]
  nums["render.webgpu.redraw_ready_ms"]=redraw
  view.destroy();node.remove()
  const identity=(text,name)=>{
   const checked=runtime.compiler.check(text)
   return {name,checker:checked.checker,definition:checked.definitions[name].id}
  }
  metadata.latency={rows:rows.length,chart:identity(source,"latency")}
  // Large resident scatter workload: input allocation is reused and excluded from
  // timings; prepare, first draw, and steady redraw are measured separately.
  const scatterSource='use std::charts::scatter;'
  const count=1<<20, values=new Float32Array(count*2)
  for(let i=0;i<count;i++){const a=7*Math.PI*i/count;values[2*i]=Math.sin(a*3);values[2*i+1]=Math.cos(a*5)}
  const table=gpuRuntime.table(["x","y"],values)
  await gpuRuntime.device()
  const scatterCompiler=()=>gpuRuntime.compiler.compile(scatterSource,"scatter","webgpu")
  const scatterCompileCold=await time(scatterCompiler)
  const scatterCompileHot=[]
  for(let i=0;i<samples;i++)scatterCompileHot.push(await perCall(scatterCompiler,32))
  const scatterNode=document.createElement("div");Object.assign(scatterNode.style,{width:"900px",height:"550px"});document.body.append(scatterNode)
  const scatterView=await createView(scatterNode,gpuRuntime,{labels:false})
  if(scatterView.renderer!=="WebGPU")throw Error("WebGPU scatter renderer unavailable: "+scatterView.renderer)
  const scatterPrepare=[],scatterFirst=[],scatterRedraw=[],scatterUploads=[];let scatterModel
  for(let i=0;i<samples;i++){
   const p=await time(()=>gpuRuntime.prepareTable(scatterSource,"scatter",table));scatterPrepare.push(p.ms);scatterModel=p.value
   const transfers=scatterModel.execution.transfers
   scatterUploads.push(transfers.upload)
   if(transfers.upload!==(i===0?values.byteLength:0)||transfers.readback!==0||transfers.metadata!==0)
     throw Error("Unexpected device transfer on pass "+i+" "+JSON.stringify(transfers))
   if(scatterModel.execution?.target!=="WebGPU compute")throw Error("Scatter WebGPU compute unavailable: "+JSON.stringify(scatterModel.execution))
   let t=performance.now();scatterView.update(scatterModel);await scatterView.ready();scatterFirst.push(performance.now()-t)
   t=performance.now();scatterView.redraw();await scatterView.ready();scatterRedraw.push(performance.now()-t)
  }
  const scatterTransfer=scatterModel.execution.transfers||{}
  if(scatterTransfer.readback!==0||scatterTransfer.metadata!==0||!scatterModel.execution.resident ||
     (samples>1 && (scatterTransfer.upload!==0 || !scatterModel.execution.cache.input)))throw Error("Resident scatter contract failed")
  nums["scatter.1048576.storage_bytes"]=[scatterModel.execution.plan.storage_bytes]
  nums["scatter.1048576.metadata_bytes"]=[scatterTransfer.metadata]
  nums["scatter.1048576.compile_webgpu_cold_ms"]=[scatterCompileCold.ms]
  nums["scatter.1048576.compile_webgpu_hot_ms"]=scatterCompileHot
  nums["scatter.1048576.prepare_ms"]=scatterPrepare
  nums["scatter.1048576.render_first_ready_ms"]=scatterFirst
  nums["scatter.1048576.redraw_hot_ready_ms"]=scatterRedraw
  nums["scatter.1048576.input_bytes"]=[values.byteLength]
  nums["scatter.1048576.wasm_linear_bytes"]=[gpuRuntime.memoryBytes()]
  nums["scatter.1048576.initial_upload_bytes"]=[scatterUploads[0]]
  nums["scatter.1048576.initial_prepare_ms"]=[scatterPrepare[0]]
  if(samples>1){
   nums["scatter.1048576.reused_upload_bytes"]=scatterUploads.slice(1)
   nums["scatter.1048576.reused_prepare_ms"]=scatterPrepare.slice(1)
  }
  nums["scatter.1048576.readback_bytes"]=[scatterTransfer.readback??0]
  metadata.scatter_1048576={rows:count,columns:2,element_type:"f32",input_bytes:values.byteLength,chart:identity(scatterSource,"scatter")}
  scatterView.destroy();scatterNode.remove();table.destroy()
  const memory=runtime.memoryBytes()
  const transfer=chartExecution.transfers||{}
  Object.assign(nums,{
   "wasm.compile_ms":wasmTimes,"wasm.instantiate_ms":instanceTimes,
   "viz-lang.kernel_compile_first_ms":kernelFirst,"viz-lang.kernel_compile_cached_ms":kernelCached,
   "compute.cpu_wasm_prepare_ms":cpu,"compute.webgpu_prepare_ms":gpu,
   "layout.direct_ms":layouts,
   "memory.wasm_linear_bytes":[memory],"gpu.upload_bytes":[transfer.upload??0],"gpu.readback_bytes":[transfer.readback??0]
  })
  runtime.destroy();gpuRuntime.destroy()
  return {nums,metadata,execution:exec,chartExecution,memory}
 },{files,samples,receipt:kernel.receipt})
 // CDP heap measurement is queried from Node against the page session.
 const client=await page.context().newCDPSession(page)
 await client.send("Runtime.enable")
 const heap=await client.send("Runtime.getHeapUsage")
 result.nums["memory.js_heap_used_bytes"]=[heap.usedSize]
 await client.detach()
 const browserVersion=browser.version()
 const metrics={}
 for(const [key,raw] of Object.entries(result.nums)){
  assert.ok(raw.length>0&&raw.every(n=>Number.isFinite(n)&&n>=0),"Invalid samples for "+key)
  const sorted=[...raw].sort((a,b)=>a-b), percentile=p=>sorted[Math.min(sorted.length-1,Math.ceil(p*sorted.length)-1)]
  const unit=key.includes("bytes")?"bytes":"ms"
  metrics["browser."+key]={unit,raw,median:percentile(.5),p95:percentile(.95),max:sorted.at(-1)}
 }
 const report={schema_version:1,generated_at_utc:new Date().toISOString(),environment:{browser:"Chrome",browser_version:browserVersion,adapter,platform:process.platform,architecture:process.arch,viewport:"900x550",device_pixel_ratio:1,renderer:"WebGPU"},datasets:result.metadata,metrics,notes:[`samples=${samples}; cold compile, hot compile, prepare, WebGPU initialization, first queue-complete draw, and hot queue-complete redraw are separate`,`Scatter uses one reused interleaved f32 input buffer; input creation is outside timed regions`,`JS heap is V8 heap usedSize; Wasm linear memory is runtime.memoryBytes(); neither reports GPU VRAM`,`GPU upload/readback values are runtime execution telemetry; no automatic readback is requested`]}
 mkdirSync(dirname(out),{recursive:true});writeFileSync(out,JSON.stringify(report,null,2)+"\n")
 console.log(`Wrote ${out}`)
}finally{await browser.close();await new Promise(r=>server.close(r))}
