import assert from "node:assert/strict"
import {resolve} from "node:path"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const url=process.env.VIZ_VOLUME_FOCUS_URL??new URL("../../target/viz/viz-lang-Volume.html",import.meta.url).href
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:390,height:844},isMobile:true,hasTouch:true})
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.addInitScript(()=>{
    if(!globalThis.GPUDevice)return
    const pending=new WeakSet()
    const unblock=new Promise(resolve=>window.releaseVolumeUpload=resolve)
    const create=GPUDevice.prototype.createTexture
    GPUDevice.prototype.createTexture=function(options){
      if(options.label==="Checked scalar volume")window.volumeTestDevice=this
      return create.call(this,options)
    }
    const write=GPUQueue.prototype.writeTexture
    GPUQueue.prototype.writeTexture=function(destination,...args){
      if(destination.texture.label==="Checked scalar volume")pending.add(this)
      return write.call(this,destination,...args)
    }
    const complete=GPUQueue.prototype.onSubmittedWorkDone
    GPUQueue.prototype.onSubmittedWorkDone=async function(){
      const gated=pending.delete(this)
      if(gated)window.volumeUploadWaiting=true
      await complete.call(this)
      if(gated)await unblock
    }
  })
  await page.goto(url)
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter)
  if(adapter.software)assert.equal(process.env.VIZ_ALLOW_SOFTWARE_GPU,"1")
  await page.waitForFunction(()=>window.volumeUploadWaiting)
  await page.waitForSelector('#volumeStage[data-backend="canvas"][data-ready="true"]')
  const fallback=page.locator("#volumeFallback")
  await fallback.press("ArrowRight")
  assert.ok(await fallback.evaluate(node=>document.activeElement===node))
  if(process.env.VIZ_SCENE_SHOTS)await page.locator("#volumeStage").screenshot({
    path:resolve(process.env.VIZ_SCENE_SHOTS,"volume-phone-focused-fallback.png"),
  })
  await page.evaluate(()=>releaseVolumeUpload())
  await page.waitForSelector('#volumeStage[data-backend="webgpu"][data-ready="true"]')
  const slice=page.locator("#volumeSliceCanvas")
  assert.ok(await slice.evaluate(node=>document.activeElement===node),"Keep voxel focus when 3D becomes ready")
  await slice.press("ArrowRight")
  const camera=page.locator("#volumeZoomIn")
  await camera.focus()
  await page.evaluate(()=>volumeTestDevice.destroy())
  await page.waitForSelector('#volumeStage[data-backend="canvas"][data-ready="true"]')
  assert.ok(await fallback.evaluate(node=>document.activeElement===node),"Keep focus in the plot when 3D controls disappear")
  await fallback.press("ArrowDown")
  assert.deepEqual(errors,[])
  console.log("Volume focus follows the active voxel canvas after GPU activation and loss",adapter)
}finally{await browser.close()}
