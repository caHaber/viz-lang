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
  await page.route("https://consumer-ports.test/**",route=>{
    const path=new URL(route.request().url()).pathname.slice(1)
    if(!path)return route.fulfill({contentType:"text/html",body:"<!doctype html><div id='plot' style='width:640px;height:420px'></div>"})
    if(path==="viz.wasm")return route.fulfill({contentType:"application/wasm",path:wasm})
    if(!path.endsWith(".js")||!files.has(path.slice(0,-3)))return route.abort()
    return route.fulfill({contentType:"text/javascript",body:readFileSync(new URL(path,web))})
  })
  await page.goto("https://consumer-ports.test/")
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))

  const result=await page.evaluate(async()=>{
    const {createRuntime}=await import("/engine.js")
    const {createView}=await import("/view.js")
    const source=`chart cloud(x:f64,y:f64,z:f64) {
      compute gpu; missing reject;
      link { projection x, y; histogram z, 4; }
      scatter3d(x,y,z);
    }`
    const rows=[[0,0,0],[.25,.5,.25],[.25,.5,.3125],[.75,.5,.25],[.125,.5,.375],[.875,.5,.375],[1,1,1]]
    const changed=`chart changed_share(bin:f64,bins:f64,total:f64,selected:f64) {
      compute gpu; missing reject;
      scatter((bin + 0.5) / bins, (selected / total) * 0.5) when total > 0.0;
    }`
    const name="changed_share"
    const runtime=await createRuntime()
    const device=await runtime.device()
    const failure=[]
    device.addEventListener("uncapturederror",event=>failure.push(event.error.message))
    const original=await runtime.prepare(source,"cloud",rows,[],{resident:true})
    const view=await createView(document.querySelector("#plot"),runtime,{renderer:"webgpu",labels:false})
    const calls={submissions:0,computePasses:0,maps:0,copies:0,writes:0}
    const instrument=(proto,key,observe)=>{
      const method=proto[key]
      proto[key]=function(...args){observe(...args);return method.apply(this,args)}
    }
    instrument(GPUQueue.prototype,"submit",()=>calls.submissions++)
    instrument(GPUQueue.prototype,"writeBuffer",(_buffer,_offset,data,_start,bytes)=>{calls.writes+=bytes??data.byteLength})
    instrument(GPUComputePassEncoder.prototype,"dispatchWorkgroups",()=>calls.computePasses++)
    instrument(GPUCommandEncoder.prototype,"copyBufferToBuffer",()=>calls.copies++)
    instrument(GPUBuffer.prototype,"mapAsync",()=>calls.maps++)
    const canvas=()=>Object.assign(document.createElement("canvas"),{width:192,height:160})
    const equal=(actual,expected,description)=>{
      if(JSON.stringify(actual)!==JSON.stringify(expected))
        throw Error(description+" · "+JSON.stringify({actual,expected}))
    }
    const reject=async(operation,pattern,code)=>{
      try{await operation()}
      catch(error){
        if(!pattern.test(error.message)||code&&error.code!==code)throw error
        return error
      }
      throw Error("Unexpected success for "+pattern)
    }
    const inspect=(child,bin)=>child.inspect({bin,counts:true,expected:child.state().revision})
    const replace=options=>runtime.replaceLinkedChart(original,{canvas:canvas(),source:changed,name,...options})
    function memory(){
      const {sharedHistogramBytes,sharedDensityBytes,sharedDomainBytes,additionalPeakBytes,referencedBytes}
        =runtime.histogramCharts(original)
      return {sharedHistogramBytes,sharedDensityBytes,sharedDomainBytes,additionalPeakBytes,referencedBytes}
    }
    const delta=before=>Object.fromEntries(Object.entries(calls).map(([key,value])=>[key,value-before[key]]))

    // Gate the fence for just the staged candidate. This lets the installed
    // consumer observe a new selector or source range before candidate commit.
    async function staleAtFence(options,change,selectorUpload){
      const real=GPUQueue.prototype.onSubmittedWorkDone
      let entered,release
      const waiting=new Promise(resolve=>{entered=resolve})
      const gate=new Promise(resolve=>{release=resolve})
      GPUQueue.prototype.onSubmittedWorkDone=function(...args){
        GPUQueue.prototype.onSubmittedWorkDone=real
        entered()
        return Promise.all([real.apply(this,args),gate]).then(()=>undefined)
      }
      const candidate=canvas()
      const maps=calls.maps
      const pending=reject(()=>replace({...options,canvas:candidate}),/current rendered slot revision/,"E_STALE")
      try{
        await Promise.race([waiting,pending.then(()=>{throw Error("No staged replacement draw")})])
        if(!candidate.getContext("webgpu").getConfiguration())throw Error("Candidate did not configure its canvas")
        await change()
      }finally{
        GPUQueue.prototype.onSubmittedWorkDone=real
        release()
      }
      const rejected=await pending
      equal(rejected.replacement.status,"rejected","Attempt status")
      equal(rejected.replacement.work,{submissions:1,computePasses:3,draws:1,settingsUploadBytes:176,
        automaticReadbackBytes:0,selectorUploadBytes:selectorUpload,completedSubmissions:1},"Attempt traffic")
      equal(calls.maps,maps,"A stale swap mapped the device")
      equal(runtime.histogramCharts(original).replacement.logicalBytes,0,"Staged buffers remained live")
      if(candidate.getContext("webgpu").getConfiguration())throw Error("Stale candidate canvas remained configured")
    }
    try{
      view.update(original)
      view.setProjection("density")
      await view.ready()
      const before=await runtime.attachHistogramChart(original,{canvas:canvas()})
      const peer=await runtime.attachHistogramChart(original,{canvas:canvas(),slot:"secondary",line:{row:16}})
      view.brush([0,0,.5,1])
      view.slice([.25,.5])
      view.redraw()
      await view.ready()
      const revision=before.state().revision
      const initial=before.state(),peerInitial=peer.state(),traffic={...calls}
      await reject(()=>replace({expected:peerInitial.revision,line:{column:8}}),/current rendered slot revision/,"E_STALE")
      await reject(()=>replace({expected:revision,line:{column:32}}),/density row or column/)
      const histogram=runtime.compiler.histogramChart(source,"cloud",rows.length,{source:changed,name})
      const density=runtime.compiler.histogramChart(source,"cloud",rows.length,{source:changed,name,port:"density-line"})
      await reject(()=>replace({expected:revision,expectedId:histogram.id,line:{column:8}}),/identity changed/)
      equal(calls,traffic,"Refused inputs did device work")
      equal(before.state(),initial,"Refused inputs changed the source slot")
      equal(peer.state(),peerInitial,"Refused inputs changed the peer slot")
      await staleAtFence({expected:revision,expectedId:density.id,line:{column:8}},async()=>{
        view.brush([0,0,.4,1])
        await view.ready()
      },4)
      if(before.state().closed||peer.state().closed)throw Error("A stale candidate detached a valid consumer")
      view.brush([0,0,.5,1])
      await view.ready()
      const oldBin=await inspect(before,1)
      const peerState=peer.state(),linkedState=structuredClone(original.resident.interaction)
      const beforeMemory=memory()

      // An explicit old-slot read may finish after replacement. It must not
      // publish bytes for the new attachment or corrupt the still-valid peer.
      const realMap=GPUBuffer.prototype.mapAsync
      let releaseMap
      const mapGate=new Promise(resolve=>{releaseMap=resolve})
      GPUBuffer.prototype.mapAsync=function(...args){
        GPUBuffer.prototype.mapAsync=realMap
        return Promise.all([realMap.apply(this,args),mapGate]).then(()=>undefined)
      }
      const oldRead=inspect(before,1)
      const atSubmit={...calls}
      const line={column:8}
      const replacing=replace({expected:before.state().revision,expectedId:density.id,line})
      line.column=17
      let current
      try{current=await replacing}
      finally{releaseMap()}
      equal(await oldRead,null,"A superseded read published an old attachment")
      equal(delta(atSubmit),{submissions:1,computePasses:3,maps:0,copies:0,writes:180},"Histogram to density traffic")
      equal(current.state().densityLine,{column:8},"Candidate did not preserve the issued selector")
      equal(peer.state(),peerState,"Peer changed after a cross-port commit")
      equal(original.resident.interaction,linkedState,"Replacement redrew the producer")
      if(!before.state().closed)throw Error("Old histogram remained live")
      const toDensity=current.replacement()
      equal(toDensity.before,beforeMemory,"Before memory")
      equal(toDensity.after,memory(),"After memory")
      equal(toDensity.peakAdditionalBytes,beforeMemory.additionalPeakBytes+
        current.state().additionalPeakBytes,"Overlapping candidate memory")
      equal(toDensity.peakReferencedBytes,toDensity.peakAdditionalBytes+
        beforeMemory.sharedHistogramBytes+beforeMemory.sharedDensityBytes+beforeMemory.sharedDomainBytes,"Shared resource deduplication")
      equal(toDensity.work.completedSubmissions,1,"Queue completion")
      const densityBin=await inspect(current,16)
      const peerBin=await inspect(peer,8)
      await reject(()=>runtime.replaceHistogramChart(original,{canvas:canvas(),expected:current.state().revision}),/histogram slot/)
      await reject(()=>current.inspect({bin:16,expected:revision}),/current revision/)

      const beforeSelector=peer.state(),pendingRevision=current.state().revision
      await staleAtFence({expected:pendingRevision,expectedId:histogram.id},
        ()=>current.setLine({column:24}),0)
      equal(current.state().densityLine,{column:24},"Stale swap lost the installed selector")
      equal(peer.state(),beforeSelector,"Stale selector race disturbed the peer")
      const beforeReturn={...calls}
      const returned=await replace({expected:current.state().revision,expectedId:histogram.id})
      equal(delta(beforeReturn),{submissions:1,computePasses:3,maps:0,copies:0,writes:176},"Density to histogram traffic")
      equal(peer.state(),beforeSelector,"Cross-port return changed the peer")
      if(!current.state().closed||returned.state().densityLine)throw Error("Expected only the new histogram attachment")
      const newBin=await inspect(returned,1)
      await device.queue.onSubmittedWorkDone()
      equal(failure,[],"Unexpected WebGPU validation errors")
      return {oldBin,densityBin,peerBin,newBin,toDensity,toHistogram:returned.replacement()}
    }finally{
      view.destroy()
      runtime.destroy()
    }
  })

  const values=bin=>[bin.total,bin.selected]
  assert.deepEqual(values(result.oldBin),[5,3])
  assert.deepEqual(values(result.newBin),[5,3])
  assert.deepEqual(values(result.densityBin),[2,2])
  assert.deepEqual(values(result.peerBin),[2,2])
  assert.ok(Math.abs(result.newBin.marks[0][1]-.3)<1e-6)
  assert.ok(Math.abs(result.densityBin.marks[0][1]-.5)<1e-6)
  assert.equal(result.toDensity.fromPort,"histogram")
  assert.equal(result.toDensity.toPort,"density-line")
  assert.equal(result.toDensity.work.selectorUploadBytes,4)
  assert.equal(result.toHistogram.fromPort,"density-line")
  assert.equal(result.toHistogram.toPort,"histogram")
  assert.equal(result.toHistogram.work.selectorUploadBytes,0)
  assert.deepEqual(errors,[])
  console.log("Checked cross-port swaps preserved the linked producer, peer, selectors and explicit readback accounting")
}finally{
  await browser.close()
}
