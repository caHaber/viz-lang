import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {fileURLToPath,pathToFileURL} from "node:url"
import {createRuntime} from "../web/engine.js"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const directory=process.env.VIZ_VOLUME_LINKS_BUNDLES?
  pathToFileURL(resolve(process.env.VIZ_VOLUME_LINKS_BUNDLES)+"/"):new URL("../../target/viz/",import.meta.url)
const local=name=>new URL("viz-lang-"+name+".html",directory)
const site="https://viz.test/project/"
const viewOf=href=>JSON.parse(new URL(href).searchParams.get("view"))
const addView=(page,state,hash)=>page+"?"+new URLSearchParams({view:JSON.stringify(state)})+"#"+hash
const hasDevice=process.env.VIZ_VOLUME_LINKS_GPU==="1"
const browser=await launchChrome()
const errors=[]
const runtime=await createRuntime(readFileSync(new URL("viz.wasm",directory)),{compute:"wasm"})
const event=(page,selector,value,type)=>page.locator(selector).evaluate((el,[value,type])=>{
  el.value=String(value)
  el.dispatchEvent(new Event(type,{bubbles:true}))
},[value,type])
const volume=(page,backend)=>page.locator(`#volumeStage[data-ready="true"][data-backend="${backend}"]`).waitFor()
const link=(page,id)=>page.locator(id).evaluate(a=>a.href)
const fit=async page=>assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
async function studio(page,chart){
  await page.waitForFunction(chart=>document.getElementById("statusText").textContent.startsWith("Checked "+chart+" · "),chart)
  await page.locator("#volumeLinks").waitFor()
  await fit(page)
}
async function showRows(page){
  await page.locator("#dataTab").press("Enter")
  const input=JSON.parse(await page.locator("#editor").inputValue())
  await page.locator("#sourceTab").press("Enter")
  return Array.isArray(input)?input:input.rows
}
async function open(phone){
  const page=await browser.newPage({viewport:phone?{width:390,height:844}:{width:1280,height:900},
    isMobile:phone,hasTouch:phone})
  page.setDefaultTimeout(18_000)
  page.on("pageerror",error=>errors.push(error.message))
  if(phone||!hasDevice)await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await page.route(site+"viz-lang-*.html*",route=>{
    const name=new URL(route.request().url()).pathname.split("/").at(-1)
    return route.fulfill({contentType:"text/html",path:fileURLToPath(new URL(name,directory))})
  })
  return page
}
try{
  const desktop=await open(false)
  const backend=hasDevice?"webgpu":"canvas"
  await desktop.goto(site+"viz-lang-Volume.html#strata")
  await volume(desktop,backend)
  if(hasDevice){
    const adapter=await webGpuAdapter(desktop)
    assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
    console.log("Volume profile adapter",adapter)
    await desktop.locator("#volumeCanvas").press("ArrowRight")
    await desktop.locator("#volumeZoomIn").press("Enter")
  }
  await desktop.locator("#volumeAxis").selectOption("0")
  await event(desktop,"#volumeSlice",3,"input")
  await event(desktop,"#volumeThreshold",655,"input")
  await event(desktop,"#volumeOpacity",45,"input")
  await desktop.locator(hasDevice?"#volumeSliceCanvas":"#volumeFallback").press("ArrowRight")
  if(hasDevice)await desktop.locator("#volumeClip").check()
  await volume(desktop,backend)
  const first=await desktop.evaluate(()=>vizVolume.receipt())
  const studyLink=await link(desktop,"#volumeStudioProfile")
  const initial=viewOf(studyLink)
  assert.equal(new URL(studyLink).hash,"#shelf_profile")
  assert.deepEqual(initial.voxel,first.request.inspect)
  assert.equal(initial.axis,0)
  assert.equal(initial.threshold,655)
  assert.equal(initial.opacity,45)
  assert.equal(initial.clip,hasDevice)
  await desktop.locator("#volumeStudioProfile").press("Enter")
  await studio(desktop,"shelf_profile")
  const shelf=runtime.volumeProfile("strata",0,initial.voxel,initial.grid)
  assert.deepEqual(await showRows(desktop),shelf.rows)
  assert.match(await desktop.textContent("#chartTitle"),/shelf/i)
  assert.match(await desktop.textContent("#volumeRecordDetails"),/X .*m.*°C/)
  assert.equal(Number(await desktop.locator("#volumeRecord").inputValue()),initial.voxel[0])
  assert.deepEqual(viewOf(await link(desktop,"#toVolume")),initial)
  await desktop.locator("#volumeRecord").press("End")
  const current=viewOf(await link(desktop,"#toVolume"))
  assert.deepEqual(current.voxel,[shelf.dimensions[0]-1,...initial.voxel.slice(1)])
  assert.deepEqual({...current,voxel:initial.voxel},initial)
  await desktop.locator("#toVolume").press("Enter")
  await volume(desktop,backend)
  const second=await desktop.evaluate(()=>vizVolume.receipt())
  assert.deepEqual(second.request.inspect,current.voxel)
  assert.equal(second.slice.axis,0)
  for(const key of ["yaw","pitch","zoom","threshold","opacity"])
    assert.equal(second.request.view[key],first.request.view[key],key+" survives the round trip")
  if(hasDevice)assert.deepEqual(second.request.view.clip,[0,shelf.dimensions[0]-1])
  await desktop.close()

  const phone=await open(true)
  const plume=runtime.volumeProfile("plume")
  await phone.goto(site+"viz-lang-Studio.html#plume_profile")
  await studio(phone,"plume_profile")
  assert.deepEqual(await showRows(phone),plume.rows)
  assert.match(await phone.textContent("#volumeRecordDetails"),/Z .*m.*K anomaly/)
  await phone.locator("#volumeRecord").press("Home")
  await phone.locator("#plot canvas[role=img]").press("ArrowRight")
  const checkedView=viewOf(await link(phone,"#toVolume"))
  assert.equal(checkedView.voxel[2],1)
  await phone.locator("#toVolume").tap()
  await volume(phone,"canvas")
  assert.deepEqual((await phone.evaluate(()=>vizVolume.receipt())).request.inspect,checkedView.voxel)
  await phone.locator("#volumeAxis").selectOption("1")
  const slice=phone.locator("#volumeFallback")
  await slice.tap()
  const yView=viewOf(await link(phone,"#volumeStudioProfile"))
  assert.equal(yView.axis,1)
  await phone.locator("#volumeStudioProfile").tap()
  await studio(phone,"plume_profile")
  assert.deepEqual(await showRows(phone),runtime.volumeProfile("plume",1,yView.voxel,yView.grid).rows)
  const source=await phone.locator("#editor").inputValue()
  await phone.locator("#editor").fill(source+"\n// private volume profile edit")
  assert.equal(await phone.locator("#volumeLinks").isVisible(),false)
  assert.equal(await phone.locator("#toVolume").getAttribute("href"),null)
  assert.equal(new URL(phone.url()).searchParams.has("view"),false)
  await phone.evaluate(url=>{
    history.pushState(null,"",url)
    window.dispatchEvent(new PopStateEvent("popstate"))
  },addView(site+"viz-lang-Studio.html",checkedView,"plume_profile"))
  assert.match(await phone.locator("#editor").inputValue(),/private volume profile edit/)
  assert.equal(await phone.locator("#volumeLinks").isVisible(),false)
  assert.equal(new URL(phone.url()).searchParams.has("view"),false)

  for(const bad of [
    addView(site+"viz-lang-Studio.html",{...initial,grid:"0".repeat(64)},"shelf_profile"),
    addView(site+"viz-lang-Studio.html",checkedView,"shelf_profile"),
    addView(site+"viz-lang-Studio.html",{...initial,voxel:[999,0,0]},"shelf_profile"),
    addView(site+"viz-lang-Studio.html",initial,"shelf_profile").replace("#shelf_profile","&view=again#shelf_profile"),
  ]){
    await phone.goto(bad)
    await studio(phone,"shelf_profile")
    assert.match(await phone.textContent("#routeNotice"),/default checked profile/)
    assert.equal(new URL(phone.url()).searchParams.has("view"),false)
    assert.deepEqual(await showRows(phone),runtime.volumeProfile("strata").rows)
  }
  await phone.goto(site+"viz-lang-Volume.html#strata")
  await volume(phone,"canvas")
  await phone.locator("#volumeFile").setInputFiles(fileURLToPath(new URL("../examples/volume/strata.json",import.meta.url)))
  await phone.waitForURL("**#local")
  assert.equal(await phone.locator("#volumeStudioProfile").isVisible(),false)
  assert.equal(await phone.locator("#volumeStudioProfile").getAttribute("href"),null)
  assert.equal(new URL(phone.url()).searchParams.has("view"),false)
  const network=[]
  phone.on("request",request=>{if(/^https?:/.test(request.url()))network.push(request.url())})
  await phone.goto(addView(local("Volume").href,initial,"strata"))
  await volume(phone,"canvas")
  await phone.locator("#volumeStudioProfile").tap()
  await studio(phone,"shelf_profile")
  assert.equal(new URL(phone.url()).protocol,"file:")
  await phone.locator("#toVolume").tap()
  await volume(phone,"canvas")
  assert.equal(new URL(phone.url()).protocol,"file:")
  assert.deepEqual((await phone.evaluate(()=>vizVolume.receipt())).request.inspect,initial.voxel)
  assert.deepEqual(network,[])
  assert.deepEqual(errors,[])
  console.log("Checked Volume profile links passed on desktop, touch, Pages subpath and adjacent standalone files")
}finally{
  runtime.destroy()
  await browser.close()
}
