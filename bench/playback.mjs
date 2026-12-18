// Check the actual flight replay and two independent seek directions in the
// bundled page. Observer counts describe WebGPU calls made by application JS.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync,writeFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {parseArgs} from "node:util"
import {launchChrome,webGpuAdapter} from "../viz/tests/chrome.mjs"

const {values:options}=parseArgs({options:{
  bundle:{type:"string",default:"target/viz/viz-lang-Motion.html"},
  samples:{type:"string",default:"34"},out:{type:"string"},
}})
const samples=Number(options.samples)
assert.ok(Number.isInteger(samples)&&samples>=2&&samples<=1024)
const url=pathToFileURL(resolve(options.bundle))
const digest=createHash("sha256").update(readFileSync(url)).digest("hex")
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:1280,height:880},deviceScaleFactor:1})
  page.setDefaultTimeout(90_000)
  const errors=[]
  page.on("pageerror",e=>errors.push(e.message))
  await page.addInitScript(()=>{
    const work=window.observedGPU={bufferWrites:0,bufferBytes:0,textureWrites:0,externalCopies:0,
      maps:0,queueFences:0,submissions:0,bufferCopies:0,imageCopies:0,renderPasses:0,computePasses:0}
    const monitor=(type,method,count)=>{
      const original=type.prototype[method]
      type.prototype[method]=function(...args){
        const result=original.apply(this,args)
        count(...args)
        return result
      }
    }
    monitor(GPUQueue,"writeBuffer",(_buffer,_offset,source,first=0,length)=>{
      const element=source.BYTES_PER_ELEMENT??1
      work.bufferWrites++
      work.bufferBytes+=length===undefined?source.byteLength-first*element:length*element
    })
    monitor(GPUQueue,"writeTexture",()=>work.textureWrites++)
    monitor(GPUQueue,"copyExternalImageToTexture",()=>work.externalCopies++)
    monitor(GPUQueue,"submit",()=>work.submissions++)
    monitor(GPUQueue,"onSubmittedWorkDone",()=>work.queueFences++)
    monitor(GPUBuffer,"mapAsync",()=>work.maps++)
    monitor(GPUCommandEncoder,"copyBufferToBuffer",()=>work.bufferCopies++)
    for(const name of ["copyTextureToBuffer","copyBufferToTexture","copyTextureToTexture"])
      monitor(GPUCommandEncoder,name,()=>work.imageCopies++)
    monitor(GPUCommandEncoder,"beginRenderPass",()=>work.renderPasses++)
    monitor(GPUCommandEncoder,"beginComputePass",()=>work.computePasses++)
  })
  await page.goto(url.href)
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"),
    "Playback requires a WebGPU device. Intentional software runs need VIZ_ALLOW_SOFTWARE_GPU=1.")
  await page.locator('#motionStudy[data-ready="true"]').waitFor()
  const surfaces=page.locator('#motionPlots .plot canvas:first-child')
  assert.equal(await surfaces.count(),2)
  assert.ok(await surfaces.evaluateAll(canvases=>canvases.every(surface=>surface.getContext("webgpu"))))
  const record=await page.evaluate(async count=>{
    const el=id=>document.getElementById(id)
    const clock=el("motionTime"),main=el("motionStudy"),play=el("motionPlay")
    const frame=()=>new Promise(resolve=>requestAnimationFrame(()=>resolve(performance.now())))
    const wait=ms=>new Promise(resolve=>setTimeout(resolve,ms))
    const start=()=>({...window.observedGPU})
    const workSince=old=>Object.fromEntries(Object.entries(start()).map(([k,v])=>[k,v-old[k]]))
    const seek=i=>{
      clock.value=String(i)
      clock.dispatchEvent(new Event("input",{bubbles:true}))
      if(main.dataset.selected!==String(i)||!clock.hasAttribute("aria-valuetext"))
        throw Error("Shared observation did not change")
    }
    const summary=values=>{
      const sorted=values.slice().sort((a,b)=>a-b)
      const p=f=>sorted[Math.ceil(f*sorted.length)-1]
      return {samples:values,p50:p(.5),p95:p(.95)}
    }
    const last=Number(clock.max)
    seek(0)
    await wait(550)
    await frame()
    const initial=start()
    const realPlay=start(),frames=[]
    const observe=new MutationObserver(()=>{
      if(frames.at(-1)!==main.dataset.selected)frames.push(main.dataset.selected)
    })
    observe.observe(main,{attributes:true,attributeFilter:["data-selected"]})
    play.click()
    const limit=performance.now()+12000
    while(Number(clock.value)<2&&performance.now()<limit)await frame()
    if(main.dataset.playing==="true")play.click()
    observe.disconnect()
    if(!frames.length||Number(clock.value)<2)throw Error("Checked playback did not advance")
    await wait(550)
    const replay={frames,work:workSince(realPlay)}
    const passes=[]
    for(const direction of [1,-1]){
      seek(direction===1?0:last)
      await wait(550)
      await frame()
      const baseline=start(),dispatch=[],untilFrame=[]
      for(let n=1;n<=count;n++){
        const index=direction===1?n%(last+1):last-(n%(last+1))
        const before=performance.now()
        seek(index)
        dispatch.push(performance.now()-before)
        untilFrame.push((await frame())-before)
      }
      await wait(550)
      passes.push({direction,work:workSince(baseline),dispatchMs:summary(dispatch),untilFrameMs:summary(untilFrame)})
    }
    return {observations:last+1,initial,replay,passes}
  },samples)
  assert.ok(record.initial.submissions>0&&record.initial.bufferBytes>0,"WebGPU counters must observe the initial charts")
  for(const phase of [record.replay,...record.passes])
    assert.ok(Object.values(phase.work).every(value=>value===0),
      "Unexpected application WebGPU transfer, synchronization or redraw during selection "+JSON.stringify(phase.work))
  assert.deepEqual(errors,[])
  const report={schema:"viz-lang:playback@1",digest,adapter,chromium:browser.version(),viewport:[1280,880],
    scope:"Two materialized flight charts. Initial setup includes a seek. Replay uses the checked 1000 ms period. Seeks are one input per animation frame. Dispatch ends with synchronous handlers. The next animation callback measures scheduling, not presentation or GPU completion. Counters exclude browser compositor and overlay internals.",
    ...record}
  const output=JSON.stringify(report,null,2)+"\n"
  if(options.out)writeFileSync(options.out,output)
  else process.stdout.write(output)
}finally{await browser.close()}
