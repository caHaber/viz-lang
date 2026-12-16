import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {createHash} from "node:crypto"
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {createRuntime} from "../web/engine.js"
import {volumeContourPlane,volumeSlice} from "../web/volume-data.js"
import {contourPath} from "../web/volume-render.js"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const base=process.env.VIZ_CONTOUR_DIR?pathToFileURL(resolve(process.env.VIZ_CONTOUR_DIR)+"/"):
  new URL("../../target/viz/",import.meta.url)
const volumePage=new URL("viz-lang-Volume.html",base)
const studioPage=new URL("viz-lang-Studio.html",base)
const binary=process.env.VIZ_BIN
const dimensions=[5,4,3],origin=[-3,20,100],spacing=[2,5,7]
const values=Float32Array.from({length:dimensions.reduce((product,count)=>product*count)},(_,i)=>{
  const x=i%5,y=Math.floor(i/5)%4,z=Math.floor(i/20)
  return x+3*y+2*z
})
const metadata={
  format:"viz-volume@1",title:"Private linear field",provenance:"Synthetic linear contour test.",
  data_kind:"synthetic",frame:"local-cartesian-z-up",order:"x-fastest",sample_type:"float32-le",
  spatial_units:"cm",value_units:"g/L",dimensions,origin,spacing,
  extent:dimensions.map((count,i)=>[origin[i],origin[i]+(count-1)*spacing[i]]),
}
const volume={...metadata,values}
const payload=Buffer.alloc(values.byteLength)
values.forEach((value,index)=>payload.writeFloatLE(value,index*4))
const local={...metadata,data_base64:payload.toString("base64")}

// Check the three strided planes independently of the renderer and Wasm.
for(const [axis,index,shape,first,last] of [
  [0,1,[4,3],1,14],[1,2,[5,3],6,14],[2,1,[5,4],2,15]
]){
  const plane=volumeContourPlane(volume,axis,index)
  assert.deepEqual(plane.dimensions,shape)
  assert.deepEqual(plane.range,[first,last])
  const slice=volumeSlice(volume,axis,index)
  for(let y=0;y<shape[1];y++)for(let x=0;x<shape[0];x++){
    const [i,j,k]=slice.voxel(x,shape[1]-1-y)
    assert.equal(plane.values[x+y*shape[0]],i+3*j+2*k)
    assert.deepEqual(slice.pixel([i,j,k]),[x,shape[1]-1-y])
  }
}

const points=[]
globalThis.Path2D=class {
  moveTo(...point){points.push(point)}
  lineTo(...point){points.push(point)}
}
contourPath([[-3,20,5,35]],{x:11,y:23,width:50,height:40,slice:volumeSlice(volume,2,1)})
delete globalThis.Path2D
assert.deepEqual(points,[[16,58],[56,28]],"contour lines and voxel picks must share the half-cell offsets and Y reversal")

const runtime=await createRuntime(readFileSync(new URL("viz.wasm",base)),{compute:"wasm"})
try{
  const {values,range,...plane}=volumeContourPlane(volume,2,1)
  const checked=await runtime.contours({...plane,level:6.5},values)
  assert.equal(checked.format,"viz-contours@1")
  assert.ok(checked.segments.length>0)
  for(const segment of checked.segments){
    assert.equal(segment.length,4)
    for(let i=0;i<4;i+=2){
      const value=2+(segment[i]-origin[0])/spacing[0]+3*(segment[i+1]-origin[1])/spacing[1]
      assert.ok(Math.abs(value-6.5)<1e-9)
    }
  }
}finally{runtime.destroy()}
const browser=await launchChrome()
const errors=[]
const hosted="https://contours.test/project/"
const volumeHTML=readFileSync(volumePage,"utf8")
const shimTarget="  const runtime=createRuntime(wasmBytes())"
assert.ok(volumeHTML.includes(shimTarget),"Volume test needs a runtime setup hook")
const controlledVolume=volumeHTML.replace(shimTarget,shimTarget+`
  void runtime.then(rt=>{
    const run=rt.contours
    window.contourTestGate={hold:false,pending:[]}
    rt.contours=async (spec,values)=>{
      if(window.contourTestGate.hold){
        await new Promise(release=>window.contourTestGate.pending.push({level:spec.level,release}))
      }
      return run(spec,values)
    }
  })
`)
const useGpu=process.env.VIZ_CONTOUR_GPU==="1"
const receipt=page=>page.evaluate(()=>vizVolume.receipt())
const settings=async(page,id)=>{
  const link=await page.locator(id).evaluate(node=>node.href)
  return JSON.parse(new URL(link).searchParams.get("view"))
}
async function ready(page,kind){
  await page.locator(`#volumeStage[data-backend="${kind}"][data-ready="true"]`).waitFor()
}
async function contour(page,level,state="ready"){
  await page.locator(`#volumeContourStatus[data-state="${state}"]`).waitFor()
  await page.waitForFunction(level=>{
    const report=vizVolume.receipt()?.observed.contours
    return report?.level===level&&report.identity
  },level)
  return (await receipt(page)).observed.contours
}
function nativeReplay(data,request,error){
  const result=spawnSync(binary,["volume-contours",data,"-"],{
    input:JSON.stringify(request),encoding:"utf8",maxBuffer:8<<20,
  })
  if(result.error)throw result.error
  assert.equal(result.status===0,!error,result.stderr)
  const answer=JSON.parse(error?result.stderr:result.stdout)
  if(error)assert.equal(answer.code,error)
  return answer
}
async function savedContour(page,{touch=false,open=true}={}){
  const details=page.locator("#volumeContourReplay")
  if(open){
    if(touch)await details.locator("summary").tap()
    else await details.locator("summary").press("Enter")
  }
  const button=page.locator("#volumeContourDownload")
  const [download]=await Promise.all([page.waitForEvent("download"),touch?button.tap():button.press("Enter")])
  assert.equal(download.suggestedFilename(),"volume-contours-request.json")
  const request=JSON.parse(readFileSync(await download.path(),"utf8"))
  await download.delete()
  const report=await receipt(page)
  const replay=report.contour
  assert.deepEqual(request,replay.request)
  assert.deepEqual(Object.keys(request).sort(),["axis","expected_grid","expected_identity","index","level"])
  assert.equal(request.expected_grid,report.grid_id)
  assert.equal(request.axis,report.slice.axis)
  assert.equal(request.index,report.slice.index)
  assert.equal(request.level,report.observed.contours.level)
  assert.equal(replay.plane_identity,report.observed.contours.identity)
  assert.equal(replay.placement,"checked Wasm CPU")
  assert.equal(replay.automatic_readback_bytes,0)
  assert.equal(report.request.expected_identity.length,64)
  assert.ok(!Object.hasOwn(report.request,"level"))
  const identity=createHash("sha256")
    .update(JSON.stringify([replay.profile,request.expected_grid,request.axis,request.index,replay.plane_identity]))
    .digest("hex")
  assert.equal(request.expected_identity,identity)
  return replay
}
function matchesNative(input,replay){
  if(!binary)return
  const reproduced=nativeReplay(input,replay.request)
  assert.equal(reproduced.identity,replay.request.expected_identity)
  assert.equal(reproduced.plane.identity,replay.plane_identity)
  assert.equal(reproduced.plane.segments.length,replay.segments)
  assert.equal(reproduced.coordinate,replay.coordinate)
  assert.equal(reproduced.plane.value_units,replay.value_units)
  assert.equal(reproduced.plane.spatial_units,replay.spatial_units)
}
async function level(page,value){
  const input=page.locator("#volumeContourLevel")
  await input.fill(String(value))
  await input.press("Enter")
}
async function open(mobile=false,disableGpu=true){
  const page=await browser.newPage({viewport:mobile?{width:390,height:844}:{width:1366,height:900},
    hasTouch:mobile,isMobile:mobile})
  page.on("pageerror",error=>errors.push(error.message))
  if(disableGpu)await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await page.route(hosted+"viz-lang-*.html*",handler=>{
    const pathname=new URL(handler.request().url()).pathname
    const body=pathname.endsWith("Studio.html")?readFileSync(studioPage):controlledVolume
    return handler.fulfill({contentType:"text/html",body})
  })
  page.setDefaultTimeout(15_000)
  return page
}
try{
  const desktop=await open(false,!useGpu)
  const kind=useGpu?"webgpu":"canvas"
  await desktop.goto(hosted+"viz-lang-Volume.html#strata")
  await ready(desktop,kind)
  if(useGpu){
    const adapter=await webGpuAdapter(desktop)
    assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
    console.log("Contour test adapter",adapter)
  }
  let report=await receipt(desktop)
  assert.equal(report.observed.contours.enabled,false)
  assert.equal(report.observed.contours.requests,0)
  const canvas=desktop.locator(useGpu?"#volumeSliceCanvas":"#volumeFallback")
  await canvas.press("ArrowRight")
  await canvas.press("ArrowUp")
  const picked=(await receipt(desktop)).request.inspect
  await desktop.selectOption("#volumeAxis","0")
  await ready(desktop,kind)
  assert.deepEqual((await receipt(desktop)).request.inspect,picked,"axis changes keep the exact three-dimensional voxel")
  const beforeOverlay=await receipt(desktop)
  await desktop.locator("#volumeContour").press("Space")
  const midpoint=Number(await desktop.inputValue("#volumeContourLevel"))
  const initial=await contour(desktop,midpoint)
  assert.ok(initial.segments>0)
  assert.equal(initial.value_units,"°C")
  assert.equal(initial.input_bytes,14*12*4)
  report=await receipt(desktop)
  const submitted=report.observed.webgpu.session?.submits
  const writes=report.observed.webgpu.session?.texture_writes
  assert.equal(submitted,beforeOverlay.observed.webgpu.session?.submits)
  assert.equal(writes,beforeOverlay.observed.webgpu.session?.texture_writes)
  const shelfRequest=await savedContour(desktop)
  assert.equal(await desktop.locator("#volumeContourCommand").inputValue(),
    "viz volume-contours strata volume-contours-request.json")
  assert.match(await desktop.locator("#volumeContourReplaySummary").textContent(),/^X slice /)
  const command=desktop.getByRole("textbox",{name:"Native contour command"})
  await command.focus()
  assert.ok(await command.evaluate(input=>input.readOnly&&input===document.activeElement))
  matchesNative("strata",shelfRequest)
  if(binary){
    nativeReplay("plume",shelfRequest.request,"E_STALE")
    nativeReplay("strata",{...shelfRequest.request,level:midpoint+.01},"E_STALE")
  }
  await canvas.press("ArrowDown")
  await desktop.waitForFunction(before=>vizVolume.receipt()?.request.inspect.some((value,i)=>value!==before[i]),picked)
  let after=await receipt(desktop)
  assert.equal(after.observed.contours.identity,initial.identity)
  assert.equal(after.observed.contours.requests,initial.requests)
  assert.equal(after.observed.webgpu.session?.submits,submitted)
  assert.equal(after.observed.webgpu.session?.texture_writes,writes)
  await desktop.locator("#volumeOpacity").press("ArrowLeft")
  await ready(desktop,kind)
  after=await receipt(desktop)
  assert.equal(after.observed.contours.requests,initial.requests)
  assert.equal(after.observed.automatic_readback_bytes,0)
  assert.equal(after.observed.webgpu.session?.texture_writes,writes)

  // Hold one old operation so the latest level arrives before it completes.
  await desktop.evaluate(()=>{contourTestGate.hold=true})
  const previous=midpoint+.1,last=midpoint-.1
  await level(desktop,previous)
  await desktop.waitForFunction(()=>contourTestGate.pending.length===1)
  await level(desktop,midpoint+.2)
  await level(desktop,last)
  assert.deepEqual(await desktop.evaluate(()=>contourTestGate.pending.map(job=>job.level)),[previous])
  await desktop.evaluate(()=>contourTestGate.pending.shift().release())
  await desktop.waitForFunction(()=>contourTestGate.pending.length===1)
  assert.deepEqual(await desktop.evaluate(()=>contourTestGate.pending.map(job=>job.level)),[last])
  const pendingReport=await receipt(desktop)
  const waiting=pendingReport.observed.contours
  assert.equal(pendingReport.contour,null)
  assert.equal(await desktop.locator("#volumeContourDownload").isDisabled(),true)
  assert.equal(await desktop.locator("#volumeContourCommand").isVisible(),false)
  assert.equal(waiting.level,last)
  assert.equal(waiting.identity,undefined,"obsolete completion cannot paint or become the receipt result")
  assert.equal(waiting.discarded,1)
  await desktop.evaluate(()=>{
    contourTestGate.hold=false
    contourTestGate.pending.shift().release()
  })
  const newest=await contour(desktop,last)
  assert.equal(newest.requests,initial.requests+2)

  await level(desktop,1e9)
  assert.equal((await contour(desktop,1e9,"empty")).segments,0)
  const empty=await savedContour(desktop,{open:false})
  assert.equal(empty.segments,0)
  matchesNative("strata",empty)
  await desktop.locator("#volumeContourMidpoint").press("Enter")
  await contour(desktop,midpoint)
  const saved=await settings(desktop,"#volumeStudioProfile")
  assert.equal(saved.contour,midpoint)
  await desktop.locator("#volumeShare").press("Enter")
  const replay=await desktop.inputValue("#volumeViewAddress")
  assert.equal(JSON.parse(new URL(replay).searchParams.get("view")).contour,midpoint)
  await desktop.locator("#volumeStudioProfile").press("Enter")
  await desktop.waitForFunction(()=>document.querySelector("#statusText")?.textContent.startsWith("Checked shelf_profile"))
  assert.equal((await settings(desktop,"#toVolume")).contour,midpoint)
  await desktop.locator("#toVolume").press("Enter")
  await ready(desktop,kind)
  await contour(desktop,midpoint)
  assert.deepEqual((await receipt(desktop)).request.inspect,saved.voxel)
  await desktop.locator("#volumeContour").press("Space")
  assert.equal(Object.hasOwn(await settings(desktop,"#volumeStudioProfile"),"contour"),false)
  assert.equal((await receipt(desktop)).contour,null)
  const corrupt=new URL(replay)
  corrupt.searchParams.set("view",JSON.stringify({...saved,contour:1e25}))
  await desktop.goto(corrupt.href)
  await ready(desktop,kind)
  assert.equal(await desktop.locator("#volumeContour").isChecked(),false)
  assert.match(await desktop.locator("#volumeStatus").textContent(),/invalid/)
  await desktop.close()

  const phone=await open(true)
  await phone.goto(hosted+"viz-lang-Volume.html")
  await ready(phone,"canvas")
  const controls=await phone.locator("#volumeControls").boundingBox()
  const diagnostics=await phone.locator(".volume-stats").boundingBox()
  assert.ok(controls.y<diagnostics.y,"mobile slice controls must precede the diagnostic counters")
  await phone.locator("#volumeContour").tap()
  const plume=await contour(phone,Number(await phone.inputValue("#volumeContourLevel")))
  assert.equal(plume.value_units,"K anomaly")
  const plumeRequest=await savedContour(phone,{touch:true})
  matchesNative("plume",plumeRequest)
  await phone.locator("#volumeFile").setInputFiles({
    name:"linear-volume.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(local)),
  })
  await phone.waitForFunction(()=>document.querySelector("#volumeApp")&&document.querySelector("#volumeDataset").value==="local")
  await ready(phone,"canvas")
  await phone.locator("#volumeContour").tap()
  await level(phone,6.5)
  const localResult=await contour(phone,6.5)
  assert.equal(localResult.value_units,"g/L")
  assert.equal(localResult.input_bytes,5*4*4)
  assert.ok(localResult.segments>0)
  const localReplay=await savedContour(phone,{touch:true})
  assert.equal(localReplay.input,"original-volume.json")
  assert.equal(await phone.locator("#volumeContourCommand").inputValue(),
    "viz volume-contours original-volume.json volume-contours-request.json")
  const privateReceipt=JSON.stringify(await receipt(phone))
  for(const sensitive of ["linear-volume.json",metadata.title,metadata.provenance,"data_base64",local.data_base64])
    assert.ok(!privateReceipt.includes(sensitive),"local replay must omit private metadata and input")
  if(binary){
    const directory=mkdtempSync("target/browser-contours-")
    try{
      const original=resolve(directory,"local-grid.json")
      writeFileSync(original,JSON.stringify(local))
      matchesNative(original,localReplay)
    }finally{rmSync(directory,{recursive:true,force:true})}
  }
  assert.equal(await phone.locator("#volumeShare").isDisabled(),true)
  assert.equal(await phone.locator("#volumeStudioProfile").getAttribute("href"),null)
  assert.equal(new URL(phone.url()).search,"")
  assert.ok(await phone.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  const lit=await phone.locator("#volumeFallback").evaluate(canvas=>{
    const pixels=canvas.getContext("2d").getImageData(0,0,canvas.width,canvas.height).data
    for(let i=0;i<pixels.length;i+=4)if(pixels[i]===145&&pixels[i+1]===255&&pixels[i+2]===226)return true
    return false
  })
  assert.ok(lit,"the checked local contour was painted into the CPU slice")
  const slice=phone.locator("#volumeFallback")
  await slice.scrollIntoViewIfNeeded()
  const touch=await slice.evaluate(canvas=>{
    const {left,top,width,height}=canvas.getBoundingClientRect()
    const scale=Math.min((canvas.clientWidth-48)/10,(canvas.clientHeight-48)/20)
    const x=canvas.clientWidth/2+(3.5/5-.5)*10*scale
    const y=canvas.clientHeight/2+(2.5/4-.5)*20*scale
    return [left+x*width/canvas.clientWidth,top+y*height/canvas.clientHeight]
  })
  await phone.touchscreen.tap(...touch)
  assert.deepEqual((await receipt(phone)).request.inspect,[3,1,1])
  assert.equal((await receipt(phone)).observed.contours.identity,localResult.identity)
  await phone.selectOption("#volumeAxis","1")
  await contour(phone,6.5)
  assert.deepEqual((await receipt(phone)).request.inspect,[3,1,1])
  await phone.reload()
  await phone.locator('#volumeApp[data-needs-file="true"]').waitFor()
  assert.equal(await phone.locator("#volumeStudioProfile").getAttribute("href"),null)
  assert.deepEqual(errors,[])
  console.log("Volume contours and request downloads passed across keyboard, phone touch, share links and private input"+
    (binary?" with native CLI identity parity and stale guards":""))
}finally{
  await browser.close()
}
