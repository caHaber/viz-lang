import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"
import {createRuntime} from "../web/engine.js"
import {checkVolume,decodeVolume,generateVolume,sampleVoxel,thermalVolumeSpec,volumeSlice,volumeTransfer,voxelCoordinates} from "../web/volume-data.js"

const raw=JSON.parse(readFileSync(new URL("../examples/volume/strata.json",import.meta.url),"utf8"))
const strata=checkVolume(raw)
assert.deepEqual(strata.dimensions,[20,14,12])
assert.equal(strata.values.byteLength,13_440)
assert.equal(sampleVoxel(strata,0,0,0),7)
assert.equal(sampleVoxel(strata,12,7,6),18.5)
assert.equal(sampleVoxel(strata,2,10,2),7.75)
assert.deepEqual(voxelCoordinates(strata,[10,7,7]),[12,10,-20])
assert.deepEqual(volumeSlice(strata,0,3).voxel(2,3),[3,2,8])
assert.deepEqual(volumeSlice(strata,1,7).voxel(2,3),[2,7,8])
assert.deepEqual(volumeSlice(strata,2,6).voxel(2,3),[2,10,6])
assert.throws(()=>sampleVoxel(strata,20,0,0),/outside/)
assert.throws(()=>checkVolume({...raw,frame:"longitude latitude"}),/Cartesian/)
assert.throws(()=>checkVolume({...raw,spacing:[24,20,0]}),/positive spacing/)
assert.throws(()=>checkVolume({...raw,extent:[[0,19],...raw.extent.slice(1)]}),/sample centres/)
assert.throws(()=>checkVolume({...raw,data_base64:raw.data_base64.slice(0,-4)}),/dimensions/)
assert.throws(()=>checkVolume({...raw,annotation:"unused"}),/Unknown volume file field: annotation/)
const canonical=Buffer.alloc(32).toString("base64")
const noncanonical=canonical.slice(0,-2)+"B="
assert.equal(atob(canonical),atob(noncanonical),"nonzero pad bits can decode to the same bytes")
assert.throws(()=>checkVolume({...raw,dimensions:[2,2,2],origin:[0,0,0],spacing:[1,1,1],
  extent:[[0,1],[0,1],[0,1]],data_base64:noncanonical}),/canonical Base64/)
const bad=Buffer.from(raw.data_base64,"base64")
bad.writeFloatLE(NaN,0)
assert.throws(()=>checkVolume({...raw,data_base64:bad.toString("base64")}),/finite/)
const affine=generateVolume(thermalVolumeSpec(),(x,y,z)=>x+2*y+3*z)
assert.equal(sampleVoxel(affine,0,0,0),-6)
assert.equal(sampleVoxel(affine,63,55,63),6)
assert.equal(affine.ingestedBytes,0)

const wasm=readFileSync(process.env.VIZ_VOLUME_WASM||new URL("../../target/viz/viz.wasm",import.meta.url))
const runtime=await createRuntime(wasm,{compute:"wasm"})
const plume=runtime.thermalVolume()
const plumeGridId=plume.plan.grid
try{
  const field=await runtime.std.wasm.compile("use std::geometry::thermal_plume;","thermal_plume")
  const oracle=generateVolume(thermalVolumeSpec(),(x,y,z)=>field.invoke(x,y,z))
  const actual=plume.takeValues()
  assert.equal(plume.values,null,"taking a snapshot releases the recipe's host copy")
  const expected=Buffer.from(oracle.values.buffer)
  assert.ok(Buffer.from(actual.buffer,actual.byteOffset,actual.byteLength).equals(expected),
    "all plume Float32 samples must match independent scalar Wasm evaluation")
  assert.match(plume.field_id,/^[a-f0-9]{64}$/)
  const shader=runtime.volumeShader()
  assert.match(shader.wgsl,/texture_3d<f32>/)
  assert.equal(shader.shader_hash,plume.plan.shader_hash)
  const input=decodeVolume(raw)
  const independent=await runtime.volumeGrid(input.metadata,input.values)
  try{
    assert.deepEqual(independent.metadata,input.metadata)
    assert.deepEqual(independent.takeValues(),strata.values)
    assert.equal(independent.plan.texture_bytes,13_440)
    const baseView={yaw:.5,pitch:.28,zoom:1.85,threshold:7,opacity:.8}
    const first=independent.frame([320,240],{...baseView,clip:[2,0]},[0,0,0])
    const last=independent.frame([320,240],{...baseView,clip:[2,11]},[0,0,11])
    assert.match(first.identity,/^[a-f0-9]{64}$/)
    assert.notEqual(first.identity,last.identity)
    assert.equal(first.uniforms[14],Math.fround(.5/12))
    assert.equal(last.uniforms[14],Math.fround(11.5/12))
    assert.throws(()=>independent.frame([320,240],{...baseView,clip:[2,12]}),/clip index/)
    assert.throws(()=>independent.frame([320,240],{...baseView,threshold:0,clip:null}),/threshold/)
  }finally{independent.destroy()}
  await assert.rejects(runtime.volumeGrid({...input.metadata,origin:[1e12,0,0],
    spacing:[1e-9,1,1]},input.values),/adjacent sample centres/)
}finally{
  plume.destroy()
  runtime.destroy()
}

const tiny=2**-149
assert.deepEqual(volumeTransfer([-tiny,tiny],.5,1),{threshold:0,opacity:1})
assert.equal(volumeTransfer([-tiny,tiny],1,1).threshold,tiny)
const max=Math.fround(1e18)
assert.equal(volumeTransfer([-max,max],1,1).threshold,max)
assert.equal(volumeTransfer([-max,max],0,1).threshold,-max)

const url=process.env.VIZ_VOLUME_URL||new URL("../../target/viz/viz-lang-Volume.html",import.meta.url).href
const browser=await launchChrome()
const errors=[]
async function open({mobile=false,cpu=false,hash=""}={}){
  const page=await browser.newPage({viewport:mobile?{width:390,height:844}:{width:1280,height:900},
    hasTouch:mobile,isMobile:mobile,deviceScaleFactor:1})
  page.on("pageerror",error=>errors.push(error.message))
  page.on("console",message=>{if(message.type()==="error")errors.push(message.text())})
  page.on("request",request=>{if(url.startsWith("file:")&&/^https?:/.test(request.url()))errors.push(request.url())})
  if(cpu)await page.addInitScript(()=>{
    Object.defineProperty(navigator,"gpu",{value:undefined})
    const draw=CanvasRenderingContext2D.prototype.drawImage
    CanvasRenderingContext2D.prototype.drawImage=function(source,...bounds){
      if(this.canvas.id==="volumeFallback"&&source.width===2&&source.height===2)window.volumeExtremeSliceBounds=bounds
      return draw.call(this,source,...bounds)
    }
  })
  else await page.addInitScript(()=>{
    window.volumeBufferMaps=0
    window.volumeGpuAudit={failBinding:false,pushes:0,pops:0,destroyedTextures:0,textureWrites:[]}
    if(!window.GPUBuffer)return
    const {pushErrorScope,popErrorScope,createTexture,createBindGroup}=GPUDevice.prototype
    GPUDevice.prototype.pushErrorScope=function(...args){volumeGpuAudit.pushes++;return pushErrorScope.apply(this,args)}
    GPUDevice.prototype.popErrorScope=function(...args){volumeGpuAudit.pops++;return popErrorScope.apply(this,args)}
    const textures=new WeakSet()
    GPUDevice.prototype.createTexture=function(descriptor){
      const texture=createTexture.call(this,descriptor)
      if(descriptor.label==="Checked scalar volume")textures.add(texture)
      return texture
    }
    const {writeTexture}=GPUQueue.prototype
    GPUQueue.prototype.writeTexture=function(destination,data,layout,size){
      const result=writeTexture.call(this,destination,data,layout,size)
      if(textures.has(destination.texture))volumeGpuAudit.textureWrites.push(data.byteLength)
      return result
    }
    const {destroy}=GPUTexture.prototype
    GPUTexture.prototype.destroy=function(...args){
      if(textures.has(this))volumeGpuAudit.destroyedTextures++
      return destroy.apply(this,args)
    }
    GPUDevice.prototype.createBindGroup=function(descriptor){
      if(descriptor.label==="Checked volume binding"&&volumeGpuAudit.failBinding){
        volumeGpuAudit.failBinding=false
        throw Error("Injected bind group failure")
      }
      return createBindGroup.call(this,descriptor)
    }
    const map=GPUBuffer.prototype.mapAsync
    GPUBuffer.prototype.mapAsync=function(...args){window.volumeBufferMaps++;return map.apply(this,args)}
  })
  await page.goto(url+hash)
  try{
    await page.waitForFunction(expectGpu=>{
      const app=document.getElementById("volumeApp")
      const active=app.dataset.fallback===(expectGpu?"false":"true")
      return active&&!document.getElementById("volumeControls").disabled&&
        document.getElementById("volumeRenderTime").textContent.includes("ms")
    },!cpu,{timeout:60_000})
  }catch(error){
    const debug=await page.evaluate(()=>({
      title:document.getElementById("volumeTitle")?.textContent,
      notice:document.getElementById("volumeStatus")?.textContent,
      backend:document.getElementById("volumeBackend")?.textContent,
      reason:document.getElementById("volumeBackend")?.title,
    }))
    throw Error(JSON.stringify({debug,errors}),{cause:error})
  }
  assert.ok(await page.evaluate(()=>document.body.scrollWidth<=innerWidth))
  return page
}
const paint=page=>page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
async function ready(page){
  await page.waitForSelector('#volumeStage[data-ready="true"]')
}
async function shot(page){
  await ready(page)
  await paint(page)
  return page.locator("#volumeCanvas").screenshot()
}

try{
  const desktop=await open()
  const adapter=await webGpuAdapter(desktop)
  assert.ok(adapter)
  assert.ok(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1")
  assert.equal(await desktop.textContent("#volumeTitle"),"Thermal plume")
  assert.equal(await desktop.textContent("#volumeBytes"),"917,504 B")
  assert.equal(await desktop.textContent("#volumeIngested"),"0 B")
  assert.match(await desktop.textContent("#volumeUpload"),/^917,504 B · .* ms$/)
  assert.equal(await desktop.textContent("#volumeReadback"),"0 B")
  assert.match(await desktop.textContent("#volumeProvenance"),/thermal_plume/)
  const first=await shot(desktop)
  const getReceipt=page=>page.evaluate(()=>vizVolume.receipt())
  const firstReceipt=await getReceipt(desktop)
  assert.equal(firstReceipt.grid_id,plumeGridId)
  assert.equal(firstReceipt.plan.texture_bytes,917_504)
  assert.equal(firstReceipt.plan.uniform_bytes,64)
  assert.equal(firstReceipt.observed.renderer,"webgpu")
  assert.equal(firstReceipt.observed.cpu_slice.draws>0,true)
  const firstTraffic=firstReceipt.observed.webgpu.session
  assert.equal(firstTraffic.texture_writes,1)
  assert.equal(firstTraffic.texture_upload_bytes,917_504)
  assert.equal(firstTraffic.uniform_upload_bytes,firstTraffic.submits*64)
  assert.equal(firstTraffic.completed_submits,firstTraffic.submits)
  assert.equal(firstReceipt.observed.automatic_readback_bytes,0)
  assert.match(firstReceipt.request.expected_identity,/^[a-f0-9]{64}$/)
  assert.deepEqual(firstReceipt.request.viewport,firstReceipt.plan.size)
  assert.ok(first.length>9000,"the rendered volume should contain more detail than a clear colour")
  await desktop.locator("#volumeSliceCanvas").press("ArrowRight")
  await desktop.selectOption("#volumeAxis","0")
  await desktop.locator("#volumeSlice").press("End")
  await paint(desktop)
  const inspected=await getReceipt(desktop)
  assert.equal(inspected.observed.webgpu.session.submits,firstTraffic.submits)
  assert.equal(inspected.request.inspect[0],63)
  assert.notEqual(inspected.request.expected_identity,firstReceipt.request.expected_identity)
  assert.equal(inspected.request.view.clip,null)
  const stage=desktop.locator("#volumeStage")
  const plot=desktop.locator("#volumeCanvas")
  await plot.scrollIntoViewIfNeeded()
  const bounds=await plot.boundingBox()
  const centre=[bounds.x+bounds.width/2,bounds.y+bounds.height/2]
  await desktop.mouse.move(...centre)
  await desktop.mouse.down()
  await desktop.mouse.move(centre[0]+15,centre[1]+9,{steps:9})
  await desktop.waitForSelector('#volumeStage[data-resolution-mode="interactive"]')
  assert.equal(await stage.getAttribute("data-ready"),"false")
  assert.ok(await desktop.locator("#volumeExport").isDisabled())
  assert.equal(await plot.evaluate(canvas=>Math.max(canvas.width,canvas.height)),240)
  await plot.evaluate(canvas=>{
    for(let i=0;i<40;i++)canvas.dispatchEvent(new KeyboardEvent("keydown",{key:i%2?"ArrowLeft":"ArrowRight",bubbles:true,cancelable:true}))
  })
  await desktop.mouse.up()
  await ready(desktop)
  const motionReceipt=await getReceipt(desktop)
  const afterMotion=motionReceipt.observed.webgpu.session
  assert.ok(afterMotion.interactive_submits>firstTraffic.interactive_submits)
  assert.ok(afterMotion.interactive_submits-firstTraffic.interactive_submits<49,"rapid motion must coalesce GPU work")
  assert.equal(afterMotion.settled_submits-firstTraffic.settled_submits,1)
  assert.equal(afterMotion.completed_submits,afterMotion.submits)
  assert.equal(afterMotion.uniform_upload_bytes-firstTraffic.uniform_upload_bytes,
    64*(afterMotion.submits-firstTraffic.submits))
  assert.equal(afterMotion.texture_upload_bytes,firstTraffic.texture_upload_bytes)
  assert.deepEqual(motionReceipt.observed.webgpu.settled_resolution,firstReceipt.request.viewport)
  assert.equal(Math.max(...motionReceipt.observed.webgpu.interactive_resolution),240)
  await paint(desktop)
  assert.equal(await getReceipt(desktop).then(result=>result.observed.webgpu.session.submits),afterMotion.submits)
  await desktop.selectOption("#volumeAxis","2")
  await desktop.locator("#volumeSlice").fill(String(firstReceipt.slice.index))

  await desktop.locator("#volumeCanvas").press("ArrowRight")
  const orbit=await shot(desktop)
  assert.notDeepEqual(orbit,first)
  await desktop.check("#volumeClip")
  assert.notDeepEqual(await shot(desktop),orbit)
  const before=await desktop.textContent("#volumeVoxel")
  await desktop.selectOption("#volumeAxis","2")
  assert.equal(await desktop.textContent("#volumeVoxel"),before)
  await desktop.selectOption("#volumeAxis","0")
  assert.equal(await desktop.textContent("#volumeVoxel"),before)
  await desktop.locator("#volumeSlice").press("Home")
  assert.match(await desktop.textContent("#volumeSlicePosition"),/^X -157.5 m$/)
  assert.notEqual(await desktop.textContent("#volumeVoxel"),before)
  await desktop.locator("#volumeSlice").press("End")
  assert.match(await desktop.textContent("#volumeSlicePosition"),/^X 157.5 m$/)
  assert.equal(await desktop.textContent("#volumeVoxel"),before)
  const volumeCanvas=desktop.locator("#volumeCanvas")
  await volumeCanvas.scrollIntoViewIfNeeded()
  const view=await volumeCanvas.boundingBox(),x=view.x+view.width/2,y=view.y+view.height/2
  const client=await desktop.context().newCDPSession(desktop)
  const pinch=(type,r)=>client.send("Input.dispatchTouchEvent",{type,touchPoints:r?
    [{x:x-r,y,id:1},{x:x+r,y,id:2}]:[]})
  const beforePinch=await shot(desktop)
  await pinch("touchStart",30)
  await pinch("touchMove",50)
  await pinch("touchEnd",0)
  assert.notDeepEqual(await shot(desktop),beforePinch)
  await client.detach()
  assert.equal(await desktop.textContent("#volumeReadback"),"0 B")
  const clipReceipt=await getReceipt(desktop)
  assert.deepEqual(clipReceipt.request.view.clip,[0,63])
  assert.equal(clipReceipt.request.inspect[0],63)
  const [download]=await Promise.all([desktop.waitForEvent("download"),desktop.click("#volumeExport")])
  assert.equal(download.suggestedFilename(),"volume-receipt.json")
  const report=JSON.parse(readFileSync(await download.path(),"utf8"))
  assert.deepEqual(report.request,clipReceipt.request)
  assert.ok(!Object.hasOwn(report,"values")&&!Object.hasOwn(report,"data_base64"))

  await desktop.evaluate(()=>{volumeGpuAudit.failBinding=true})
  await desktop.selectOption("#volumeDataset","strata")
  await desktop.waitForFunction(()=>document.getElementById("volumeStatus").textContent.includes("Injected bind group failure"))
  await ready(desktop)
  const failed=await getReceipt(desktop)
  assert.equal(failed.observed.renderer,"canvas2d")
  // The texture transfer completes before the injected binding failure.
  // The fallback must retain the cost of the abandoned candidate.
  assert.deepEqual(await desktop.evaluate(()=>volumeGpuAudit.textureWrites),[917_504,13_440])
  assert.equal(failed.observed.webgpu.session.texture_writes,2)
  assert.equal(failed.observed.webgpu.session.texture_upload_bytes,917_504+13_440)
  await desktop.waitForFunction(()=>volumeGpuAudit.destroyedTextures===1)
  assert.equal(await desktop.evaluate(()=>volumeGpuAudit.pushes-volumeGpuAudit.pops),0)
  await desktop.selectOption("#volumeDataset","plume")
  await desktop.waitForSelector('#volumeStage[data-backend="webgpu"][data-ready="true"]')
  await desktop.selectOption("#volumeDataset","strata")
  await desktop.waitForFunction(()=>document.getElementById("volumeUpload").textContent.startsWith("13,440 B ·")&&
    document.getElementById("volumeApp").dataset.fallback==="false")
  assert.equal(await desktop.textContent("#volumeTitle"),"Shelf thermocline")
  await ready(desktop)
  const afterSwitch=await getReceipt(desktop)
  assert.deepEqual(await desktop.evaluate(()=>volumeGpuAudit.textureWrites),[917_504,13_440,917_504,13_440])
  assert.equal(afterSwitch.observed.webgpu.session.texture_upload_bytes,2*(917_504+13_440))
  assert.equal(afterSwitch.observed.webgpu.session.texture_writes,4)
  assert.equal(await desktop.evaluate(()=>volumeGpuAudit.pushes-volumeGpuAudit.pops),0)
  assert.equal(await desktop.evaluate(()=>window.volumeBufferMaps),0)
  assert.ok(desktop.url().endsWith("#strata"))
  await desktop.close()

  const mobile=await open({mobile:true,cpu:true,hash:"#strata"})
  assert.equal(await mobile.textContent("#volumeTitle"),"Shelf thermocline")
  assert.equal(await mobile.textContent("#volumeBytes"),"13,440 B")
  assert.equal(await mobile.textContent("#volumeUpload"),"0 B")
  assert.match(await mobile.textContent("#volumeVoxel"),/^19.5 °C · X 12, Y -10, Z -20 m$/)
  const fallback=mobile.locator("#volumeFallback")
  assert.equal(await fallback.isVisible(),true)
  assert.equal(await mobile.locator("#volumeSliceCanvas").isVisible(),false)
  await fallback.press("ArrowRight")
  assert.match(await mobile.textContent("#volumeVoxel"),/^19.625 °C · X 36/)
  await fallback.scrollIntoViewIfNeeded()
  const box=await fallback.boundingBox()
  await mobile.touchscreen.tap(box.x+box.width*.45,box.y+box.height*.5)
  assert.doesNotMatch(await mobile.textContent("#volumeVoxel"),/^19.625 °C · X 36/)
  await mobile.locator("#volumeOpacity").fill("0")
  assert.equal(await mobile.textContent("#volumeOpacityValue"),"0%")
  assert.match(await mobile.textContent("#volumeVoxel"),/°C/)
  await mobile.locator("#volumeFile").setInputFiles({
    name:"local.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify({...raw,title:"Local independent volume"})),
  })
  await mobile.waitForFunction(()=>document.getElementById("volumeTitle").textContent==="Local independent volume")
  await mobile.locator("#volumeFile").setInputFiles({
    name:"invalid.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify({...raw,spacing:[24,20,0]})),
  })
  await mobile.waitForFunction(()=>document.getElementById("volumeStatus").dataset.error==="true")
  assert.match(await mobile.textContent("#volumeStatus"),/positive spacing/)
  assert.equal(await mobile.textContent("#volumeTitle"),"Local independent volume")
  assert.equal(new URL(mobile.url()).hash,"#local")
  await mobile.evaluate(()=>location.hash="#strata")
  await mobile.waitForFunction(()=>document.getElementById("volumeTitle").textContent==="Shelf thermocline")
  await mobile.evaluate(()=>location.hash="#local")
  await mobile.waitForFunction(()=>document.getElementById("volumeTitle").textContent==="Local independent volume")
  await mobile.reload()
  await mobile.waitForSelector('#volumeApp[data-needs-file="true"]')
  assert.equal(new URL(mobile.url()).hash,"#local")
  assert.equal(await mobile.textContent("#volumeTitle"),"Open a local volume")
  assert.match(await mobile.textContent("#volumeStatus"),/This link does not contain a dataset/)
  assert.equal(await mobile.locator("#volumeStage").isVisible(),false)
  assert.equal(await mobile.locator("#volumeFile").isVisible(),true)
  await mobile.selectOption("#volumeDataset","strata")
  await mobile.waitForFunction(()=>document.getElementById("volumeTitle").textContent==="Shelf thermocline")
  assert.equal(await mobile.locator("#volumeStage").isVisible(),true)
  const unusual=Buffer.alloc(32)
  for(let i=0;i<8;i++)unusual.writeFloatLE(i%2?tiny:-tiny,4*i)
  const extreme={...raw,title:"Narrow Float32 grid",dimensions:[2,2,2],origin:[0,0,0],
    spacing:[1,100000,1],extent:[[0,1],[0,100000],[0,1]],data_base64:unusual.toString("base64")}
  await mobile.locator("#volumeFile").setInputFiles({
    name:"narrow.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(extreme)),
  })
  await mobile.waitForFunction(()=>document.getElementById("volumeTitle").textContent==="Narrow Float32 grid")
  await mobile.locator("#volumeThreshold").fill("1000")
  await ready(mobile)
  const extremeReport=await getReceipt(mobile)
  assert.equal(Math.fround(extremeReport.request.view.threshold),tiny)
  assert.match(await mobile.textContent("#volumeThresholdValue"),/e-45/)
  assert.equal(extremeReport.observed.renderer,"canvas2d")
  assert.equal(extremeReport.observed.webgpu.session,null)
  const extremeBounds=await mobile.evaluate(()=>{
    const [x,y,width,height]=volumeExtremeSliceBounds
    const canvas=document.getElementById("volumeFallback")
    return {x,y,width,height,canvas:[canvas.clientWidth,canvas.clientHeight]}
  })
  assert.equal(extremeBounds.width,2)
  assert.ok(extremeBounds.x>=0&&extremeBounds.y>=0)
  assert.ok(extremeBounds.height<=extremeBounds.canvas[1],"a narrow volume must fit within the vertical raster")
  assert.ok(await mobile.evaluate(()=>document.body.scrollWidth<=innerWidth))
  await mobile.close()
  assert.deepEqual(errors,[])
  console.log("Volume checked grid, Float32 sampling, WebGPU orbit/clipping, mobile Canvas fallback and local validation passed",
    adapter.software?"(software WebGPU)":"(hardware WebGPU)")
}finally{await browser.close()}
