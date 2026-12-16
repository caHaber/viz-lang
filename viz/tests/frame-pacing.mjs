// The device does real work. Only delivery of the queue-complete callbacks
// is held back, making event bursts reproducible even on a fast adapter.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const site=new URL("../../target/viz/",import.meta.url)
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:760,height:460}})
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.route("https://viz.test/**",route=>{
    const file=new URL(route.request().url()).pathname.slice(1)
    if(!file)return route.fulfill({contentType:"text/html",body:'<!doctype html><main style="position:relative;width:640px;height:400px"></main>'})
    if(!["engine.js","view.js","interaction.js","dot-motion.js","palettes.js","viz.wasm"].includes(file))return route.abort()
    return route.fulfill({contentType:file.endsWith(".wasm")?"application/wasm":"text/javascript",
      body:readFileSync(new URL(file,site))})
  })
  await page.goto("https://viz.test/")
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter,"Resident input pacing requires a WebGPU adapter")
  assert.ok(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1","Enable software WebGPU explicitly for emulated coverage")
  const result=await page.evaluate(async()=>{
    const {createRuntime}=await import("/engine.js")
    const {createView}=await import("/view.js")
    const runtime=await createRuntime()
    const root=document.querySelector("main")
    let presented
    const view=await createView(root,runtime,{renderer:"webgpu",labels:false,onChange:({view})=>presented=view})
    const source="pub chart orbit(a:f64,b:f64,c:f64){missing reject;compute gpu;link {projection x,y;histogram z,16;}rows |> scatter3d(a,b,c);}"
    const make=async n=>{
      const table=runtime.table(["a","b","c"],Float32Array.from({length:n*3},(_,i)=>(i%97)/97))
      try{return await runtime.prepareTable(source,"orbit",table)}finally{table.destroy()}
    }
    const tick=()=>new Promise(resolve=>requestAnimationFrame(()=>resolve()))
    const original=GPUQueue.prototype.onSubmittedWorkDone
    const map=GPUBuffer.prototype.mapAsync
    const releases=[]
    let hold=false,maps=0
    try{
      const model=await make(8193)
      const other=await make(8)
      view.update(model)
      await tick()
      await tick()
      await view.ready()
      GPUQueue.prototype.onSubmittedWorkDone=function(){
        const actual=original.call(this)
        if(!hold)return actual
        const delay=new Promise(release=>releases.push(release))
        return Promise.all([actual,delay]).then(()=>undefined)
      }
      GPUBuffer.prototype.mapAsync=function(...args){maps++;return map.apply(this,args)}
      const snapshot=()=>({pacing:view.framePacing,draws:view.model.resident.interaction.render_submissions,
        bins:view.model.resident.interaction.histogram_dispatches,maps,yaw:presented.yaw,wanted:view.view.yaw})
      const before=snapshot()
      hold=true
      for(let i=0;i<8;i++){
        for(let k=0;k<3;k++)view.rotate(.01,0)
        await tick()
      }
      const busy=snapshot()
      if(releases.length!==2)throw Error("Expected two held frame completions, got "+releases.length)
      releases.shift()()
      await original.call(await runtime.device().then(device=>device.queue))
      await tick()
      await tick()
      const caughtUp=snapshot()
      // A brush inspection must consume the latest pending interaction,
      // including a frame which could not be scheduled while backlogged.
      const overlay=root.querySelector("canvas[role=img]")
      const key=key=>overlay.dispatchEvent(new KeyboardEvent("keydown",{key,cancelable:true}))
      key("p")
      key("ArrowRight")
      const brushed=view.focus.brush
      const queued=snapshot()
      const counts=await view.selection()
      const flushed=snapshot()
      view.rotate(.07,.06)
      hold=false
      await view.ready()
      const ready=snapshot()
      // A new scene doesn't inherit a previous scene's outstanding work.
      view.rotate(.08,.02)
      view.update(other)
      await view.ready()
      const switched=snapshot()
      while(releases.length)releases.shift()()
      await tick()
      await tick()
      const settled=snapshot()
      return {before,busy,caughtUp,brushed,queued,counts,flushed,ready,switched,settled,transfers:model.resident.transfers}
    }finally{
      hold=false
      while(releases.length)releases.shift()()
      GPUQueue.prototype.onSubmittedWorkDone=original
      GPUBuffer.prototype.mapAsync=map
      view.destroy()
      runtime.destroy()
    }
  })
  const {before,busy,caughtUp,brushed,queued,counts,flushed,ready,switched,settled,transfers}=result
  assert.equal(busy.pacing.requested-before.pacing.requested,24)
  assert.equal(busy.pacing.submitted-before.pacing.submitted,2)
  assert.equal(busy.draws-before.draws,2)
  assert.equal(busy.pacing.outstanding,2)
  assert.equal(busy.pacing.peak,2)
  assert.equal(busy.pacing.deferred-before.pacing.deferred,1)
  assert.equal(busy.pacing.coalesced-before.pacing.coalesced,21)
  assert.ok(busy.pacing.waiting)
  assert.notEqual(busy.yaw,busy.wanted)
  assert.equal(caughtUp.yaw,busy.wanted)
  assert.equal(caughtUp.draws,busy.draws+1)
  assert.equal(caughtUp.bins,before.bins)
  assert.equal(caughtUp.maps,0)
  assert.ok(queued.pacing.waiting)
  assert.notDeepEqual(brushed,[0,0,1,1])
  assert.equal(counts.total,8193)
  assert.ok(counts.selected>0&&counts.selected<counts.total)
  assert.equal(flushed.draws,caughtUp.draws+1)
  assert.equal(flushed.bins,caughtUp.bins+1)
  assert.equal(flushed.maps,1)
  assert.equal(flushed.pacing.waiting,false)
  assert.equal(ready.yaw,ready.wanted)
  assert.equal(ready.draws,flushed.draws+1)
  assert.equal(ready.pacing.flushed-before.pacing.flushed,2)
  assert.equal(transfers.readback,0)
  assert.equal(transfers.inspection,12)
  assert.equal(switched.pacing.outstanding,0)
  assert.equal(switched.pacing.waiting,false)
  assert.deepEqual(settled,switched)
  assert.deepEqual(errors,[])
  console.log("24 input events in eight frames coalesced to three draws under held completions. Inspection, ready and scene replacement passed.")
}finally{await browser.close()}
