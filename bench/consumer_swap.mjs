// Run on a quiet host with a matching Wasm/compiler checkout and WebGPU Chrome.
// node bench/consumer_swap.mjs --samples 31 --out target/consumer-swap.json
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync,writeFileSync} from "node:fs"
import {cpus,release} from "node:os"
import {resolve} from "node:path"
import {parseArgs} from "node:util"
import {launchChrome,webGpuAdapter} from "../viz/tests/chrome.mjs"

const {values}=parseArgs({options:{samples:{type:"string",default:"31"},
  warmup:{type:"string",default:"5"},wasm:{type:"string"},out:{type:"string"}}})
const samples=Number(values.samples),warmups=Number(values.warmup)
assert.ok(Number.isSafeInteger(samples)&&samples>=1&&samples<=200,"--samples must be in 1..200")
assert.ok(Number.isSafeInteger(warmups)&&warmups>=1&&warmups<=30,"--warmup must be in 1..30")
const digest=bytes=>createHash("sha256").update(bytes).digest("hex")
const wasm=readFileSync(resolve(values.wasm??process.env.VIZ_WASM??"target/viz/viz.wasm"))
const assets=new Map(["engine","view","interaction","dot-motion","palettes","stream","compact","histogram-chart"]
  .map(name=>[name+".js",readFileSync(new URL("../viz/web/"+name+".js",import.meta.url))]))
const thermal=()=>{
  try{return Number(readFileSync("/sys/class/thermal/thermal_zone0/temp","utf8").trim())/1000}
  catch{return null}
}

const source=`chart cloud(x:f64,y:f64,z:f64) {
  compute gpu; missing reject;
  link { projection x, y; histogram z, 4; }
  scatter3d(x,y,z);
}`
const consumer=expression=>`chart reported_share(bin:f64,bins:f64,total:f64,selected:f64) {
  compute gpu; missing reject;
  scatter((bin + 0.5) / bins, ${expression}) when total > 0.0;
}`
const candidates=[consumer("selected / total"),consumer("(selected / total) * 0.5")]
const startTemperature=thermal()
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:1340,height:820},deviceScaleFactor:1})
  const pageErrors=[]
  page.on("pageerror",error=>pageErrors.push(error.message))
  await page.route("https://swap-bench.test/**",route=>{
    const path=new URL(route.request().url()).pathname.slice(1)
    if(!path)return route.fulfill({contentType:"text/html",
      body:"<!doctype html><style>main{display:flex}section{width:640px}.plot{width:640px;height:420px}</style><main></main>"})
    if(path==="viz.wasm")return route.fulfill({contentType:"application/wasm",body:wasm})
    if(assets.has(path))return route.fulfill({contentType:"text/javascript",body:assets.get(path)})
    return route.abort()
  })
  await page.goto("https://swap-bench.test/")
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"),
    "Real WebGPU adapter required. Explicitly set VIZ_ALLOW_SOFTWARE_GPU=1 to admit software WebGPU.")
  const observation=await page.evaluate(async({source,candidates,samples,warmups})=>{
    const {createRuntime}=await import("/engine.js")
    const {createView}=await import("/view.js")
    const name="reported_share",repeats=1536
    const pattern=[[0,0,0],[.25,.5,.25],[.75,.5,.25],[.125,.5,.375],[.875,.5,.375],[1,1,1]]
    const rows=Array.from({length:pattern.length*repeats},(_,i)=>pattern[i%pattern.length])
    const runtime=await createRuntime()
    const device=await runtime.device()
    const failures=[]
    device.addEventListener("uncapturederror",event=>failures.push(event.error.message))
    const same=(actual,expected,label)=>{
      if(JSON.stringify(actual)!==JSON.stringify(expected))throw Error(label+
        " expected "+JSON.stringify(expected)+" got "+JSON.stringify(actual))
    }
    const stableRevision=revision=>{
      const {attachment,...fixed}=revision
      return fixed
    }
    const modes=["retained_swap","detach_attach_redraw"]
    const lanes=[],restore=[]
    const capture=()=>{
      return {start:performance.now(),submits:[],submitCalls:[],fences:[],passes:0,draws:0,uploadBytes:0,copyBytes:0,maps:0}
    }
    let phase=null
    function instrument(proto,key,hook){
      const old=proto[key]
      proto[key]=function(...args){return hook.call(this,old,args)}
      restore.push(()=>{proto[key]=old})
    }
    const fence=GPUQueue.prototype.onSubmittedWorkDone
    instrument(GPUQueue.prototype,"submit",function(old,args){
      if(this!==device.queue||!phase)return old.apply(this,args)
      const attempt=phase,start=performance.now()
      const result=old.apply(this,args),submitted=performance.now()
      attempt.submits.push(submitted-attempt.start)
      attempt.submitCalls.push(submitted-start)
      const done=fence.call(this).then(()=>performance.now()-attempt.start)
      done.catch(()=>{})
      attempt.fences.push(done)
      return result
    })
    function metric(proto,key,observe){
      instrument(proto,key,function(old,args){
        const result=old.apply(this,args)
        if(phase)observe(phase,args)
        return result
      })
    }
    metric(GPUQueue.prototype,"writeBuffer",(sample,[,,data,offset=0,count])=>{
      const stride=data.BYTES_PER_ELEMENT??1
      sample.uploadBytes+=(count??data.byteLength/stride-offset)*stride
    })
    for(const key of ["dispatchWorkgroups","dispatchWorkgroupsIndirect"])
      metric(GPUComputePassEncoder.prototype,key,sample=>sample.passes++)
    for(const key of ["draw","drawIndirect","drawIndexed","drawIndexedIndirect"])
      metric(GPURenderPassEncoder.prototype,key,sample=>sample.draws++)
    metric(GPUCommandEncoder.prototype,"copyBufferToBuffer",(sample,args)=>sample.copyBytes+=args[4])
    metric(GPUBuffer.prototype,"mapAsync",sample=>sample.maps++)

    const benchResult={}
    const checker=runtime.compiler.check(source).checker
    const recipes=candidates.map(candidate=>runtime.compiler.histogramChart(source,"cloud",rows.length,{source:candidate,name}))
    const brush=[0,0,.5,1],slice=[.25,.5]
    function committedBytes(chart){
      const {views,sharedDomainBytes,sharedHistogramBytes,sharedDensityBytes}=runtime.histogramCharts(chart)
      const children=Object.values(views)
      return {slots:children.length,sharedLogicalBytes:sharedDomainBytes+sharedHistogramBytes+sharedDensityBytes,
        childLogicalBytes:children.reduce((n,child)=>n+child.storageBytes+child.settingsBytes+child.selectorBytes,0),
        childColorBytes:children.reduce((n,child)=>n+child.colorBytes,0)}
    }
    async function inspect(lane,variant){
      phase=capture()
      const {child,peer}=lane
      const mark=await child.inspect({bin:1,counts:true,expected:child.state().revision})
      const line=await peer.inspect({bin:8,counts:true,expected:peer.state().revision})
      const maps=phase.maps,copiedBytes=phase.copyBytes,submissions=phase.submits.length
      await Promise.all(phase.fences)
      phase=null
      same([mark.guard,mark.total,mark.selected,mark.marks[0].slice(0,2),mark.bytes],
        [0,4*repeats,2*repeats,[.375,variant ? .25 : .5],32],"checked consumer reference")
      same([line.guard,line.total,line.selected,line.marks[0].slice(0,2),line.bytes],
        [0,repeats,repeats,[8.5/32,1],32],"independent density-line reference")
      same([maps,copiedBytes,submissions],[2,64,2],"explicit map accounting")
      return {maps,copiedBytes,submissions,bin:{total:mark.total,selected:mark.selected,mark:mark.marks[0].slice(0,2)},
        peer:{total:line.total,selected:line.selected,mark:line.marks[0].slice(0,2)}}
    }
    try{
      for(const mode of modes){
        const section=document.querySelector("main").appendChild(document.createElement("section"))
        const root=section.appendChild(document.createElement("div"))
        root.className="plot"
        const canvas=()=>Object.assign(section.appendChild(document.createElement("canvas")),{width:192,height:160})
        const canvases=[canvas(),canvas()]
        const chart=await runtime.prepare(source,"cloud",rows,[],{resident:true})
        const view=await createView(root,runtime,{renderer:"webgpu",labels:false,onError:error=>failures.push(error.message)})
        const lane={mode,chart,view,canvases,variant:0}
        lanes.push(lane)
        view.update(chart)
        view.setProjection("density")
        await view.ready()
        lane.child=await runtime.attachHistogramChart(chart,{canvas:canvases[0],source:candidates[0],name,expectedId:recipes[0].id})
        lane.peer=await runtime.attachHistogramChart(chart,{canvas:canvas(),slot:"secondary",line:{row:16}})
        view.brush(brush)
        view.slice(slice)
        await new Promise(requestAnimationFrame)
        await view.ready()
        lane.bytes=committedBytes(chart)
        benchResult[mode]={samples:[],inspectionBefore:await inspect(lane,0),committedBytes:lane.bytes}
      }
      for(let i=0;i<warmups+samples;i++){
        for(const lane of i%2?lanes:[...lanes].reverse()){
          const {chart,view,peer,child,mode,canvases}=lane
          const expected=child.state().revision,peerBefore=peer.state()
          const metrics=()=>{const activity=chart.resident.interaction;return [
            activity.render_submissions,activity.histogram_dispatches,activity.density_dispatches]}
          const before=metrics(),variant=1-lane.variant
          const options={canvas:canvases[variant],source:candidates[variant],name,expectedId:recipes[variant].id}
          phase=capture()
          if(mode==="retained_swap"){
            lane.child=await runtime.replaceHistogramChart(chart,{...options,expected})
          }else{
            child.destroy()
            lane.child=await runtime.attachHistogramChart(chart,options)
            view.redraw()
            await view.ready()
          }
          const sample=phase,completedApiMs=performance.now()-phase.start
          const fenceTimes=await Promise.all(sample.fences)
          phase=null
          const after=metrics(),active=lane.child.state()
          same(stableRevision(active.revision),stableRevision(expected),"brush and range revisions moved")
          if(!child.state().closed||child.plan().id===lane.child.plan().id)
            throw Error("Expected a replaced consumer and a different checked identity")
          same(lane.child.plan().id,recipes[variant].id,"checked consumer identity changed")
          same(peer.state(),peerBefore,"density-line peer changed")
          same(committedBytes(chart),lane.bytes,"committed logical payload changed")
          same(after.map((value,j)=>value-before[j]),[mode==="retained_swap"?0:1,0,0],"producer pass counts")
          same([sample.submits.length,sample.passes,sample.uploadBytes,sample.copyBytes,sample.maps,active.automaticReadbackBytes],
            [1,3,176,0,0,0],"automatic swap work")
          const receipt=lane.child.replacement()
          if(mode==="retained_swap"){
            same(receipt.work,{submissions:1,computePasses:3,draws:1,settingsUploadBytes:176,automaticReadbackBytes:0},
              "guarded receipt work")
            const {replacement}=runtime.histogramCharts(chart)
            same([replacement.logicalBytes,replacement.colorBytes],[0,0],"candidate stayed staged")
            same([receipt.peakLogicalBytes,receipt.peakColorBytes],
              [active.storageBytes+active.settingsBytes,active.colorBytes],"candidate payload")
          }
          lane.variant=variant
          if(i>=warmups)benchResult[mode].samples.push({variant,
            startToSubmitMs:sample.submits[0],submitCallMs:sample.submitCalls[0],submitToFenceMs:fenceTimes[0]-sample.submits[0],
            startToFenceMs:fenceTimes[0],completedApiMs,
            submissions:sample.submits.length,computePasses:sample.passes,drawCalls:sample.draws,
            settingsUploadBytes:sample.uploadBytes,automaticCopyBytes:sample.copyBytes,automaticReadbackBytes:active.automaticReadbackBytes,
            maps:sample.maps,candidate:receipt})
        }
      }
      for(const lane of lanes)benchResult[lane.mode].inspectionAfter=await inspect(lane,lane.variant)
      same(failures,[],"uncaptured GPU errors")
      return {rows:rows.length,pattern,repeats,brush,slice,bins:4,peerLine:{row:16},checker,
        devicePixelRatio,childViewport:[192,160],producerCssViewport:[640,420],
        consumerIds:recipes.map(recipe=>recipe.id),results:benchResult}
    }finally{
      phase=null
      for(const lane of lanes)lane.view.destroy()
      runtime.destroy()
      for(const reset of restore.reverse())reset()
    }
  },{source,candidates,samples,warmups})

  assert.deepEqual(pageErrors,[])
  const timeKeys=["startToSubmitMs","submitCallMs","submitToFenceMs","startToFenceMs","completedApiMs"]
  const stats=raw_ms=>{
    const sorted=raw_ms.toSorted((a,b)=>a-b)
    return {p50_ms:sorted[Math.ceil(samples*.5)-1],p95_ms:sorted[Math.ceil(samples*.95)-1],raw_ms}
  }
  const {results,...workload}=observation
  for(const result of Object.values(results))
    result.timing=Object.fromEntries(timeKeys.map(key=>[key,stats(result.samples.map(sample=>sample[key]))]))
  const report={schema:"viz-lang:consumer-swap-bench@1",samples,warmups,adapter,chrome:browser.version(),
    host:{arch:process.arch,node:process.version,cpu:cpus()[0]?.model??null,kernel:release(),
      thermalZone0Celsius:{start:startTemperature,end:thermal()}},
    artifacts:{wasmSha256:digest(wasm),hostSha256:Object.fromEntries([...assets].map(([name,bytes])=>[name,digest(bytes)])),
      producerSha256:digest(source),consumerSha256:candidates.map(digest)},
    workload,results,pairedRetainedMinusDetachAttachMs:Object.fromEntries(timeKeys.map(key=>[key,stats(
      results.retained_swap.samples.map((sample,i)=>sample[key]-results.detach_attach_redraw.samples[i][key]))])),
    measurement:{
      comparison:"Two equivalent resident producers and peers in one browser/device. Alternate lane order, same replacement direction per pair. The detach/attach control gives up the old child immediately and redraws the parent without recomputing its histogram or density.",
      startToSubmitMs:"Wall time through checked setup, shader/pipeline creation and return from the single GPUQueue.submit call. This includes JS work before submit.",
      submitCallMs:"Host wall time inside GPUQueue.submit, excluding time spent waiting for completion.",
      submitToFenceMs:"From submit return until an observed onSubmittedWorkDone callback; includes queue and browser scheduling. No GPU timestamps or display-paint timing.",
      completedApiMs:"Wall time until replacement or attach plus redraw readiness resolves. Timed independently of the added queue observer's callback.",
      memory:"Logical child/shared payload and presentation bytes, not physical GPU allocation. Explicit inspections reported outside timed samples."
    }}
  const json=JSON.stringify(report,null,2)+"\n"
  if(values.out)writeFileSync(values.out,json)
  else process.stdout.write(json)
}finally{await browser.close()}
