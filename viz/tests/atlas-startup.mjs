import assert from "node:assert/strict"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const app=pathToFileURL(resolve(process.env.VIZ_ATLAS_STARTUP_DIR??"target/viz","viz-lang-Atlas.html"))
const unavailableOnly=process.argv.includes("--unavailable-only")
const browser=await launchChrome()
const ready=page=>page.waitForFunction(()=>window.vizAtlas&&document.getElementById("loading").dataset.state==="ready")
const receipt=page=>page.evaluate(()=>vizAtlas.renderer.materials())
const pigments=page=>page.locator("#base").evaluate(async canvas=>{
  const bitmap=await createImageBitmap(await (await fetch(canvas.toDataURL())).blob())
  const context=new OffscreenCanvas(32,32).getContext("2d",{willReadFrequently:true})
  context.drawImage(bitmap,0,0,32,32)
  bitmap.close()
  const {data}=context.getImageData(0,0,32,32)
  const colors=new Set()
  for(let i=0;i<data.length;i+=4)colors.add(data[i]*65536+data[i+1]*256+data[i+2])
  return colors.size
})
async function open({mobile=false,gate=false,breakMoon=false,unavailable}={}){
  const errors=[]
  const page=await browser.newPage({viewport:mobile?{width:390,height:844}:{width:1280,height:840},
    isMobile:mobile,hasTouch:mobile})
  page.on("pageerror",error=>errors.push(error.message))
  await page.addInitScript(({unavailable,gate,breakMoon})=>{
    window.atlasContexts=[]
    const getContext=HTMLCanvasElement.prototype.getContext
    HTMLCanvasElement.prototype.getContext=function(type,...args){
      atlasContexts.push([this.id,type])
      return getContext.call(this,type,...args)
    }
    if(unavailable==="missing")Object.defineProperty(navigator,"gpu",{value:undefined})
    else if(unavailable==="adapter")Object.defineProperty(navigator,"gpu",{value:{requestAdapter:async()=>null}})
    else if(navigator.gpu){
      const request=GPUAdapter.prototype.requestDevice
      GPUAdapter.prototype.requestDevice=async function(...args){
        const device=await request.apply(this,args)
        window.atlasDevice=device
        return device
      }
    }
    if(gate||breakMoon){
      const original=HTMLImageElement.prototype.decode
      const pending=new Promise(resolve=>window.releaseMoon=resolve)
      HTMLImageElement.prototype.decode=async function(){
        const isMoon=this.src.startsWith("data:image/jpeg")&&this.src.length<1_000_000
        if(isMoon&&breakMoon)throw Error("Test lunar image failure")
        if(isMoon&&gate)await pending
        return original.call(this)
      }
    }
  },{unavailable,gate,breakMoon})
  return {page,errors}
}
const enter=(page,hash)=>page.goto(new URL("#"+hash,app).href)
try{
  for(const unavailable of ["missing","adapter"]){
    const {page,errors}=await open({unavailable})
    await enter(page,"earth")
    const alert=page.locator(".canvas-wrap [role=alert][data-webgpu-error]")
    await alert.waitFor()
    assert.match(await alert.textContent(),unavailable==="adapter"?/No WebGPU adapter/:/WebGPU is unavailable/)
    assert.equal(await page.locator(".canvas-wrap canvas").count(),0)
    assert.deepEqual(await page.evaluate(()=>[window.vizAtlas??null,atlasContexts]),[null,[]])
    assert.deepEqual(errors,[])
    await page.close()
  }
  if(!unavailableOnly){
    const {page,errors}=await open({gate:true})
    await enter(page,"earth")
    await ready(page)
    const adapter=await webGpuAdapter(page)
    assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
    assert.match(await page.locator("#backend").textContent(),/WebGPU/)
    assert.ok(await pigments(page)>12,"Earth must display its actual imagery")
    const contexts=await page.evaluate(()=>atlasContexts)
    assert.ok(contexts.some(([id,type])=>id==="base"&&type==="webgpu"))
    assert.ok(contexts.some(([id,type])=>id==="globe"&&type==="2d"))
    assert.ok(!contexts.some(([id,type])=>id==="base"&&type==="2d"))
    const earth=await receipt(page)
    assert.equal(earth.earth.state,"ready")
    assert.equal(earth.earth.preparations,1)
    assert.equal(earth.moon.logicalBytes,0)
    assert.equal(earth.moon.preparations,0)
    assert.equal(earth.outline.preparations,0)
    assert.ok(earth.earth.logicalBytes>0)
    await page.locator('[data-body="moon"]').press("Enter")
    await page.locator('#loading[data-state="loading"]').waitFor()
    assert.equal(await page.locator("#globe").getAttribute("aria-busy"),"true")
    assert.match(await page.locator("#loading").textContent(),/lunar imagery/)
    await page.locator('[data-body="match"]').press("Enter")
    await ready(page)
    const match=await receipt(page)
    assert.equal(match.outline.state,"ready")
    assert.equal(match.moon.state,"loading")
    assert.equal(new URL(page.url()).hash,"#match")
    await page.evaluate(()=>releaseMoon())
    await page.waitForFunction(()=>vizAtlas.renderer.materials().moon.state==="ready")
    assert.equal(new URL(page.url()).hash,"#match")
    assert.equal(await page.evaluate(()=>vizAtlas.state.body),"match")
    await page.locator('[data-body="moon"]').press("Enter")
    await ready(page)
    assert.equal(await page.locator("#globe").getAttribute("aria-busy"),"false")
    assert.ok(await pigments(page)>12,"Moon must display its actual imagery")
    await page.locator('[data-body="orbit"]').press("Enter")
    await ready(page)
    assert.deepEqual(Object.values(await receipt(page)).map(e=>e.preparations),[1,1,1])
    await page.locator("#play").press("Enter")
    const related=page.getByRole("button",{name:"Related studies"})
    await related.press("Enter")
    await page.getByRole("dialog",{name:"Related studies"}).waitFor()
    await page.keyboard.press("f")
    assert.equal(await page.evaluate(()=>document.body.classList.contains("full")),false)
    if(process.env.VIZ_SCENE_SHOTS)await page.getByRole("dialog",{name:"Related studies"}).screenshot({
      path:resolve(process.env.VIZ_SCENE_SHOTS,"atlas-related-key-modal.png"),
    })
    await page.keyboard.press("Escape")
    await page.getByRole("dialog",{name:"Related studies"}).waitFor({state:"hidden"})
    assert.ok(await page.evaluate(()=>vizAtlas.state.playing),"Dialog Escape must preserve playback")
    assert.ok(await related.evaluate(button=>button===document.activeElement))
    await page.locator("#play").press("Enter")
    await page.evaluate(()=>window.atlasDevice.destroy())
    const lost=page.locator(".canvas-wrap [role=alert][data-webgpu-error]")
    await lost.waitFor()
    assert.match(await lost.textContent(),/WebGPU device lost/)
    assert.equal(await page.locator(".canvas-wrap canvas").count(),0)
    assert.equal(await page.evaluate(()=>window.vizAtlas??null),null)
    assert.deepEqual(errors,[])
    await page.close()

    const phone=await open({mobile:true})
    for(const [route,used] of [["match",["outline"]],["moon",["moon"]],["launch",["earth","moon"]],
      ["orbit",["earth","moon"]],["local",["earth"]]]){
      const cold=new URL("#"+route,app)
      cold.searchParams.set("probe",route)
      if(route==="orbit")cold.searchParams.set("t",".375")
      await phone.page.goto(cold.href)
      await ready(phone.page)
      const layers=await receipt(phone.page)
      assert.deepEqual(Object.keys(layers).filter(key=>layers[key].state==="ready"),used)
      assert.ok(Object.entries(layers).every(([key,entry])=>entry.preparations===Number(used.includes(key))))
      assert.equal(new URL(phone.page.url()).hash,"#"+route)
      if(route==="orbit"){
        assert.equal(new URL(phone.page.url()).searchParams.get("t"),".375")
        assert.deepEqual(await phone.page.evaluate(()=>[vizAtlas.state.t,vizAtlas.state.playing]),[.375,false])
      }
    }
    assert.deepEqual(phone.errors,[])
    await phone.page.close()

    const failure=await open({breakMoon:true})
    await enter(failure.page,"moon")
    await failure.page.locator('#loading[data-state="unavailable"]').waitFor()
    assert.match(await failure.page.locator("#loading").textContent(),/Test lunar image failure/)
    await failure.page.locator('[data-body="earth"]').press("Enter")
    await ready(failure.page)
    assert.equal(new URL(failure.page.url()).hash,"#earth")
    assert.deepEqual(failure.errors,[])
    console.log("Atlas route-specific WebGPU startup, warm reuse, stale loads, recovery and device loss passed",adapter)
  }
}finally{await browser.close()}
