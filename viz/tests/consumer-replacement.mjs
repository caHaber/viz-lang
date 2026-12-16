// Exercises the native replacement fixture against the browser's actual
// Wasm checker, WebGPU pipelines and resident-linked draw state.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"
const web=new URL("../web/",import.meta.url)
const wasm=resolve(process.env.VIZ_WASM??"target/viz/viz.wasm")
const files=new Set(["engine","view","interaction","dot-motion","palettes","stream","compact","histogram-chart"])
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:740,height:680}})
  page.setDefaultTimeout(60_000)
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.route("https://replacement.test/**",route=>{
    const path=new URL(route.request().url()).pathname.slice(1)
    if(!path)return route.fulfill({contentType:"text/html",body:"<!doctype html><div id='plot' style='width:640px;height:420px'></div>"})
    if(path==="viz.wasm")return route.fulfill({contentType:"application/wasm",path:wasm})
    if(!path.endsWith(".js")||!files.has(path.slice(0,-3)))return route.abort()
    const file=new URL(path,web)
    return route.fulfill({contentType:"text/javascript",body:readFileSync(file)})
  })
  await page.goto("https://replacement.test/")
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))

  const observed=await page.evaluate(async()=>{
    const {createRuntime}=await import("/engine.js")
    const {createView}=await import("/view.js")
    const source=`chart cloud(x:f64,y:f64,z:f64) {
      compute gpu; missing reject;
      link { projection x, y; histogram z, 4; }
      scatter3d(x,y,z);
    }`
    const rows=[[0,0,0],[.25,.5,.25],[.75,.5,.25],[.125,.5,.375],[.875,.5,.375],[1,1,1]]
    const consumer=expression=>`chart reported_share(bin:f64,bins:f64,total:f64,selected:f64) {
      compute gpu; missing reject;
      scatter((bin + 0.5) / bins, ${expression}) when total > 0.0;
    }`
    const firstSource=consumer("selected / total")
    const revisedSource=consumer("(selected / total) * 0.5")
    const name="reported_share"
    const runtime=await createRuntime()
    const device=await runtime.device()
    const failure=[]
    device.addEventListener("uncapturederror",event=>failure.push(event.error.message))
    const original=await runtime.prepare(source,"cloud",rows,[],{resident:true})
    const view=await createView(document.querySelector("#plot"),runtime,{renderer:"webgpu",labels:false})
    const calls={submissions:0,passes:0,maps:[],copies:0,uploaded:0}
    const instrument=(proto,key,observe)=>{
      const method=proto[key]
      proto[key]=function(...args){observe(...args);return method.apply(this,args)}
    }
    instrument(GPUQueue.prototype,"submit",()=>calls.submissions++)
    instrument(GPUQueue.prototype,"writeBuffer",(_buffer,_offset,data,_start,bytes)=>{calls.uploaded+=bytes??data.byteLength})
    instrument(GPUComputePassEncoder.prototype,"dispatchWorkgroups",()=>calls.passes++)
    instrument(GPUCommandEncoder.prototype,"copyBufferToBuffer",(_a,_b,_c,_d,bytes)=>{calls.copies+=bytes})
    instrument(GPUBuffer.prototype,"mapAsync",(_mode,_offset,size)=>calls.maps.push(size??null))
    const histogramBuffers=[],destroyedBuffers=new WeakSet()
    const createBuffer=GPUDevice.prototype.createBuffer,destroyBuffer=GPUBuffer.prototype.destroy
    GPUDevice.prototype.createBuffer=function(descriptor){
      const buffer=createBuffer.call(this,descriptor)
      if(descriptor.label?.startsWith("Histogram chart "))histogramBuffers.push(buffer)
      return buffer
    }
    GPUBuffer.prototype.destroy=function(){
      destroyedBuffers.add(this)
      return destroyBuffer.call(this)
    }
    const canvas=()=>Object.assign(document.createElement("canvas"),{width:192,height:160})
    const copy=value=>structuredClone(value)
    const same=(before,after,message)=>{
      if(JSON.stringify(before)!==JSON.stringify(after))throw Error(message)
    }
    async function rejects(operation,pattern,code){
      try{await operation()}
      catch(error){
        if(!pattern.test(error.message)||code&&error.code!==code)throw error
        return error
      }
      throw Error("Unexpected success for "+pattern)
    }
    try{
      view.update(original)
      view.setProjection("density")
      await view.ready()
      const primaryCanvas=canvas(),peerCanvas=canvas()
      document.body.append(primaryCanvas,peerCanvas)
      const first=await runtime.attachHistogramChart(original,{canvas:primaryCanvas,source:firstSource,name})
      const peer=await runtime.attachHistogramChart(original,{canvas:peerCanvas,slot:"secondary",line:{row:16}})
      view.redraw()
      await view.ready()
      const stale=first.state().revision
      view.brush([0,0,.5,1])
      view.slice([.25,.5])
      await view.ready()
      const before=first.state(),peerBefore=peer.state()
      const producerBefore=copy(original.resident.interaction)
      const resources=runtime.histogramCharts(original)
      const countersBefore=copy(calls)
      const replace=options=>runtime.replaceHistogramChart(original,{canvas:canvas(),source:revisedSource,name,...options})
      if(!stale||stale.histogram===before.revision.histogram)throw Error("Expected an advanced brush revision")
      await rejects(()=>replace({expected:stale}),/current rendered slot revision/,"E_STALE")
      await rejects(()=>replace({expected:peerBefore.revision}),/current rendered slot revision/,"E_STALE")
      await rejects(()=>replace({expected:peerBefore.revision,slot:"secondary"}),/histogram slot/)
      await rejects(()=>replace({expected:before.revision,canvas:primaryCanvas}),/unused WebGPU canvas/)
      const incompatible=runtime.compiler.histogramChart(source,"cloud",rows.length+1,{source:revisedSource,name})
      await rejects(()=>replace({expected:before.revision,expectedId:incompatible.id}),/identity changed/)
      same(first.state(),before,"Ordinary guard failures disturbed the prior histogram")
      same(peer.state(),peerBefore,"Ordinary guard failures disturbed the density line")
      same(original.resident.interaction,producerBefore,"Ordinary guard failures redrew the producer")
      same(runtime.histogramCharts(original),resources,"Ordinary guard failures changed resource accounting")
      same(calls,countersBefore,"Ordinary guard failures did device work")

      // Pause actual candidate queue completion. The parent can submit a new
      // brush while the old output remains installed and inspectable.
      const realWait=GPUQueue.prototype.onSubmittedWorkDone
      let entered,release
      const waiting=new Promise(resolve=>{entered=resolve})
      const gate=new Promise(resolve=>{release=resolve})
      const racedCanvas=canvas()
      GPUQueue.prototype.onSubmittedWorkDone=function(...args){
        GPUQueue.prototype.onSubmittedWorkDone=realWait
        entered()
        return Promise.all([realWait.apply(this,args),gate]).then(()=>undefined)
      }
      const stagedStart=histogramBuffers.length
      const raced=rejects(()=>replace({expected:before.revision,canvas:racedCanvas}),/current rendered slot revision/,"E_STALE")
      const work={submissions:1,computePasses:3,draws:1,settingsUploadBytes:176,automaticReadbackBytes:0}
      const logicalBytes=first.state().storageBytes+176,colorBytes=racedCanvas.width*racedCanvas.height*4
      let racedState
      try{
        await Promise.race([waiting,raced.then(()=>{throw Error("The candidate never reached its queue boundary")})])
        same(first.state(),before,"The in-flight candidate replaced the old chart early")
        const staged=histogramBuffers.slice(stagedStart)
        if(staged.length!==4||staged.some(buffer=>destroyedBuffers.has(buffer)))
          throw Error("Expected four live, private candidate buffers")
        same(runtime.histogramCharts(original).replacement,
          {logicalBytes,colorBytes,peakLogicalBytes:logicalBytes,peakColorBytes:colorBytes},
          "Staged work did not disclose its logical payload and separate presentation")
        view.brush([.6,0,1,1])
        await view.ready()
        racedState={prior:first.state(),peer:peer.state(),producer:copy(original.resident.interaction)}
      }finally{
        GPUQueue.prototype.onSubmittedWorkDone=realWait
        release()
        await raced
      }
      same((await raced).replacement,{status:"rejected",work,peakLogicalBytes:logicalBytes,peakColorBytes:colorBytes},
        "Rejected submitted attempt lost its immutable work receipt")
      same(runtime.histogramCharts(original).replacement,
        {logicalBytes:0,colorBytes:0,peakLogicalBytes:logicalBytes,peakColorBytes:colorBytes},
        "Rejected attempt retained staged resources")
      same(first.state(),racedState.prior,"Rejecting an overtaken candidate disturbed the current histogram")
      same(peer.state(),racedState.peer,"Rejecting an overtaken candidate disturbed the current peer")
      same(original.resident.interaction,racedState.producer,"Rejecting an overtaken candidate redrew the producer")
      if(histogramBuffers.slice(stagedStart).some(buffer=>!destroyedBuffers.has(buffer)))
        throw Error("Stale candidate buffers remained live")
      if(racedCanvas.getContext("webgpu").getConfiguration())throw Error("Rejected candidate canvas stayed configured")

      view.brush([0,0,.5,1])
      await view.ready()
      const expected=first.state().revision
      const oldBin=await first.inspect({bin:1,counts:true,expected})
      const atCommit=copy(calls),liveBefore=copy(original.resident.interaction),lineBefore=peer.state()
      const sizeBefore=runtime.histogramCharts(original)
      const checked=runtime.compiler.histogramChart(source,"cloud",rows.length,{source:revisedSource,name})
      const next=await replace({expected,expectedId:checked.id,canvas:racedCanvas})
      const fresh=next.state()
      same(peer.state(),lineBefore,"Replacement changed the density-line slot")
      same(original.resident.interaction,liveBefore,"Replacement redrew the linked producer")
      const sizeAfter=runtime.histogramCharts(original)
      same([sizeAfter.referencedBytes,sizeAfter.additionalPeakBytes],
        [sizeBefore.referencedBytes,sizeBefore.additionalPeakBytes],"Committed logical storage grew")
      if(!first.state().closed)throw Error("Replaced histogram handle remained live")
      if(first.plan().id===next.plan().id)throw Error("Expected a different checked consumer definition")
      same(calls.maps,atCommit.maps,"Replacement mapped a GPU buffer")
      if(calls.copies!==atCommit.copies)throw Error("Replacement copied coordinate or counter buffers")
      const delta={submissions:calls.submissions-atCommit.submissions,passes:calls.passes-atCommit.passes,
        uploaded:calls.uploaded-atCommit.uploaded}
      const afterCommit=copy(calls)
      await rejects(()=>next.inspect({bin:1,expected}),/current revision/)
      same(calls,afterCommit,"Stale inspection used the device")
      const edited=await next.inspect({bin:1,counts:true,expected:fresh.revision})
      const untouched=await peer.inspect({bin:8,counts:true,expected:lineBefore.revision})
      same(next.replacement(),{status:"committed",work,peakLogicalBytes:logicalBytes,peakColorBytes:colorBytes},
        "Committed replacement did not preserve attempt-only work")
      const mapsBeforeGuard=calls.maps.length
      const suppressed=await replace({expected:next.state().revision,source:consumer("selected / total + 2.0")})
      same(calls.maps.length,mapsBeforeGuard,"Replacement automatically inspected its shader guard")
      const guard=await suppressed.inspect({bin:1,expected:suppressed.state().revision})
      same([guard.guard,guard.marks],[2,[]],"Out-of-domain projection did not suppress marks")
      const blockedCanvas=canvas()
      let submitted,finishGate
      const submittedFrame=new Promise(resolve=>{submitted=resolve})
      const closeGate=new Promise(resolve=>{finishGate=resolve})
      GPUQueue.prototype.onSubmittedWorkDone=function(...args){
        GPUQueue.prototype.onSubmittedWorkDone=realWait
        submitted()
        return Promise.all([realWait.apply(this,args),closeGate]).then(()=>undefined)
      }
      const retiringStart=histogramBuffers.length
      const pending=rejects(()=>replace({expected:suppressed.state().revision,canvas:blockedCanvas}),
        /producer was released/,"E_STALE")
      const maps=calls.maps.length
      try{
        await Promise.race([submittedFrame,pending.then(()=>{throw Error("No staged submission to retire")})])
        if(!blockedCanvas.getContext("webgpu").getConfiguration())throw Error("Expected staged configuration")
        original.resident.destroy()
        if(blockedCanvas.getContext("webgpu").getConfiguration())throw Error("Producer teardown left the candidate configured")
        const retired=histogramBuffers.slice(retiringStart)
        if(retired.length!==4||retired.some(buffer=>!destroyedBuffers.has(buffer)))
          throw Error("Producer teardown left staged buffers live while the queue was held")
        if(!suppressed.state().closed||!peer.state().closed)throw Error("Producer teardown left an active owner")
        same((await pending).replacement,{status:"rejected",work,peakLogicalBytes:logicalBytes,peakColorBytes:colorBytes},
          "Retired attempt did not report submitted work")
      }finally{
        GPUQueue.prototype.onSubmittedWorkDone=realWait
        finishGate()
      }
      same(calls.maps.length,maps,"Producer teardown mapped the staged candidate")
      return {oldBin,edited,untouched,expected,fresh,delta,readMaps:calls.maps.length,failures:failure}
    }finally{
      view.destroy()
      runtime.destroy()
    }
  })
  const {oldBin,edited,untouched,expected,fresh,delta,readMaps,failures}=observed
  assert.deepEqual(delta,{submissions:1,passes:3,uploaded:176})
  assert.deepEqual([fresh.updates,fresh.dispatches,fresh.draws,fresh.additionalSubmissions],[1,3,1,1])
  assert.equal(fresh.selectorUploadBytes,0)
  assert.equal(fresh.inspectionBytes,0)
  assert.equal(fresh.automaticReadbackBytes,0)
  const {attachment,...revision}=fresh.revision
  const {attachment:previousAttachment,...previousRevision}=expected
  assert.deepEqual(revision,previousRevision)
  assert.ok(attachment>previousAttachment)
  assert.deepEqual([oldBin.total,oldBin.selected,oldBin.marks[0].slice(0,2),oldBin.bytes],[4,2,[.375,.5],32])
  assert.deepEqual([edited.total,edited.selected,edited.marks[0].slice(0,2),edited.bytes],[4,2,[.375,.25],32])
  assert.deepEqual([untouched.densityLine,untouched.total,untouched.selected,untouched.marks[0].slice(0,2),untouched.bytes],
    [{row:16},1,1,[8.5/32,1],32])
  assert.equal(readMaps,4)
  assert.deepEqual(failures,[])
  assert.deepEqual(errors,[])
  console.log("Guarded browser histogram replacement matched native counts, preserved the producer and density peer, and rejected an in-flight stale request.")
}finally{await browser.close()}
