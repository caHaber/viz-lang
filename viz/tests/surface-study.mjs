// Check the exact level and source voxel across the live slice, surface
// display, Studio profile, downloadable native request and browser history.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {execFileSync} from "node:child_process"
import {fileURLToPath} from "node:url"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const app=new URL("../../target/viz/",import.meta.url)
const viewer=new URL("viz-lang-Volume.html",app).href
const manifest=JSON.parse(readFileSync(new URL("gallery.json",app)))
const example=scene=>manifest.examples.find(record=>record.id==="volume-"+scene+"-surface").surface
const browser=await launchChrome()
const errors=[]
const report=page=>page.evaluate(()=>window.vizVolume.receipt())
const fit=async page=>assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1))
const follow=async(page,selector)=>new URL(await page.locator(selector).evaluate(link=>link.href))
const read=async(page,id,value,type="input")=>{
  await page.locator("#volume"+id).evaluate((el,[v,t])=>{el.value=v;el.dispatchEvent(new Event(t,{bubbles:true}))},[value,type])
}
async function open(phone=false){
  const page=await browser.newPage({viewport:phone?{width:360,height:800}:{width:1220,height:870},isMobile:phone,hasTouch:phone})
  page.setDefaultTimeout(45_000)
  page.on("pageerror",error=>errors.push(error.message))
  if(phone)await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  return page
}
async function ready(page,backend="webgpu",style="surface"){
  await page.waitForFunction(({backend,style})=>{
    const stage=document.querySelector("#volumeStage")?.dataset
    const contour=document.querySelector("#volumeContourStatus")?.dataset.state
    return stage?.style===style&&stage.backend===backend&&stage.ready==="true"&&
      (style!=="surface"||["ready","empty"].includes(contour))
  },{backend,style})
  return report(page)
}
function replay(scene,request){
  if(!process.env.VIZ_BIN)return
  const path=scene==="plume"?scene:fileURLToPath(new URL("gallery-data/strata.json",app))
  const result=JSON.parse(execFileSync(process.env.VIZ_BIN,["volume-plan",path,"-"],{input:JSON.stringify(request),encoding:"utf8"}))
  assert.equal(result.request.expected_identity,request.expected_identity)
  assert.equal(result.request.style,"surface")
  assert.equal(result.plan.surface.algorithm,"surface_nets")
}
try{
  const desktop=await open()
  await desktop.goto(viewer+"#plume-surface")
  const adapter=await webGpuAdapter(desktop)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
  const original=await ready(desktop)
  const initial=example("plume")
  assert.deepEqual(original.request.inspect,initial.request.inspect)
  assert.deepEqual(original.request.view,initial.request.view)
  assert.equal(original.grid_id,initial.grid)
  assert.equal(original.plan.surface.level_crossing_id,initial.plan.surface.level_crossing_id)
  assert.equal(original.contour.request.level,original.request.view.threshold)
  assert.ok(original.plan.size[0]>480,"The settled mesh uses the larger raster")
  const session=report=>report.observed.webgpu.session
  assert.equal(session(original).surface_extractions,1)
  assert.equal(session(original).texture_writes,1)
  assert.equal(session(original).surface_inspection_bytes,0)
  assert.equal(original.observed.automatic_readback_bytes,0)
  assert.equal(original.observed.surface_inspection,null)
  replay("plume",original.request)
  await desktop.locator("#volumeInspectSurface").press("Enter")
  await desktop.waitForFunction(()=>document.querySelector("#volumeQuadCount").textContent.includes("quads"))
  const counted=await ready(desktop)
  assert.equal(session(counted).surface_inspection_bytes,4)
  assert.equal(counted.observed.surface_inspection.bytes,4)
  assert.ok(counted.observed.surface_inspection.quads>0)
  assert.equal(counted.request.expected_identity,original.request.expected_identity)
  await desktop.locator("#volumeCanvas").press("ArrowRight")
  await desktop.locator("#volumeClip").check()
  await desktop.locator("#volumeAxis").selectOption("0")
  const moved=await ready(desktop)
  assert.notEqual(moved.request.view.yaw,original.request.view.yaw)
  assert.deepEqual(moved.request.view.clip,[0,original.request.inspect[0]])
  assert.equal(session(moved).surface_extractions,1)
  assert.deepEqual(moved.observed.surface_inspection,counted.observed.surface_inspection)

  await read(desktop,"ContourLevel","4.2","change")
  const exact=await ready(desktop)
  assert.equal(exact.request.view.threshold,Math.fround(4.2))
  assert.equal(exact.contour.request.level,exact.request.view.threshold)
  assert.equal(session(exact).surface_extractions,2)
  assert.equal(exact.observed.surface_inspection,null)
  await read(desktop,"ContourLevel","1000","change")
  assert.equal(await desktop.getAttribute("#volumeContourStatus","data-state"),"error")
  assert.equal((await report(desktop)).request.expected_identity,exact.request.expected_identity)
  await read(desktop,"Threshold","320")
  const changed=await ready(desktop)
  assert.notEqual(changed.request.view.threshold,exact.request.view.threshold)
  assert.equal(changed.contour.request.level,changed.request.view.threshold)
  assert.equal(session(changed).surface_extractions,3)
  assert.equal(session(changed).surface_inspection_bytes,4)
  assert.equal(session(changed).texture_writes,1)
  const download=desktop.waitForEvent("download")
  await desktop.locator("#volumeNative").press("Enter")
  const file=await download
  assert.equal(file.suggestedFilename(),"volume-request.json")
  const request=JSON.parse(readFileSync(await file.path()))
  assert.deepEqual(request,changed.request)
  replay("plume",request)

  await desktop.locator("#volumeDensity").press("Enter")
  const density=await ready(desktop,"webgpu","ray_march")
  assert.ok(!density.plan.surface)
  assert.equal(session(density).texture_writes,1)
  assert.equal(await desktop.locator("#volumeInspectSurface").isVisible(),false)
  await desktop.locator("#volumeSurface").press("Enter")
  const again=await ready(desktop)
  assert.equal(session(again).surface_extractions,3)
  assert.equal(again.request.view.threshold,request.view.threshold)
  assert.equal(session(again).texture_writes,1)
  await desktop.close()

  // A shared surface still carries an exact native request on a device
  // without WebGPU. The visible Canvas fallback is the CPU slice.
  const phone=await open(true)
  await phone.goto(viewer+"#strata-surface")
  const first=await ready(phone,"canvas")
  assert.deepEqual(first.request.view,example("strata").request.view)
  assert.equal(first.observed.renderer,"canvas2d")
  assert.equal(first.observed.webgpu.queue_complete_draw,null)
  assert.equal(first.contour.request.level,first.request.view.threshold)
  assert.ok(await phone.locator("#volumeInspectSurface").isHidden())
  assert.match(await phone.textContent("#volumeStyleNote"),/requires WebGPU/)
  await fit(phone)
  await phone.tap("#volumeContourVoxel")
  const picked=await ready(phone,"canvas")
  assert.notEqual(picked.request.view.threshold,first.request.view.threshold)
  assert.equal(picked.request.view.threshold,picked.contour.request.level)
  await phone.tap("#volumeShare")
  const address=await phone.inputValue("#volumeViewAddress")
  const state=JSON.parse(new URL(address,viewer).searchParams.get("view"))
  assert.equal(state.style,"surface")
  assert.equal(state.contour,picked.request.view.threshold)
  const entry=await follow(phone,"#volumeStudioProfile")
  assert.deepEqual(JSON.parse(entry.searchParams.get("view")),state)
  await phone.tap("#volumeStudioProfile")
  await phone.locator("#volumeLinks").waitFor()
  await fit(phone)
  await phone.locator("#volumeRecord").press("ArrowRight")
  const next=JSON.parse((await follow(phone,"#toVolume")).searchParams.get("view"))
  assert.notDeepEqual(next.voxel,state.voxel)
  assert.deepEqual({...next,voxel:state.voxel},state)
  await phone.tap("#toVolume")
  const back=await ready(phone,"canvas")
  assert.deepEqual(back.request.inspect,next.voxel)
  assert.equal(back.request.view.threshold,picked.request.view.threshold)
  assert.equal(back.contour.request.level,state.contour)
  assert.equal(back.slice.index,next.voxel[state.axis])
  replay("strata",back.request)
  await fit(phone)

  for(const invalid of [{...state,style:"mesh"},{...state,contour:4.1},{...state,contour:1000}]){
    const url=new URL(viewer+"#strata")
    url.searchParams.set("view",JSON.stringify(invalid))
    await phone.goto(url.href)
    await ready(phone,"canvas","ray_march")
    assert.equal(await phone.getAttribute("#volumeStatus","data-error"),"true")
    assert.ok(!new URL(phone.url()).searchParams.has("view"))
  }
  assert.deepEqual(errors,[])
  console.log("Surface study passed with retained WebGPU mesh, guarded requests, Studio profile round trip, and mobile Canvas contour fallback")
}finally{await browser.close()}
