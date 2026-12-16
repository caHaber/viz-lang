// The CPU replay uses the same bounded Arrow fixture and checked reference
// predicate whether the page is served or opened directly from disk.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {createRuntime} from "../web/engine.js"
import {createStreamReference} from "../web/stream-reference.js"
import {launchChrome} from "./chrome.mjs"

const stage=resolve(process.env.VIZ_STREAM_REFERENCE_DIR??"target/viz")
const stream=resolve(stage,"viz-lang-Stream.html")
const fixture=readFileSync(new URL("../../arrow/fixtures/normalized.arrows",import.meta.url))
const program=readFileSync(new URL("../examples/stream-lab.viz",import.meta.url),"utf8")
const runtime=await createRuntime(readFileSync(resolve(stage,"viz.wasm")),{compute:"wasm"})
const [east,north,elevation]=[-2.625,-2.75,0.5455833053588868]
const original=[east,north,elevation]
const range=(shape,low)=>({shape,min:[-3,-3,low],max:[3,3,1.10]})
try{
  const reference=createStreamReference(runtime,program,fixture,2401)
  const raised=await reference.chart(range("box",.60))
  await reference.prepareLookup(raised)
  assert.deepEqual(reference.inspect(raised,101),{ordinal:101,retained:false,point:original})
  const full=await reference.chart(range("box",.35))
  assert.deepEqual(reference.inspect(full,101),{ordinal:101,retained:true,point:original})
  const ellipse=await reference.chart(range("ellipse",.35))
  assert.deepEqual(reference.inspect(ellipse,101),{ordinal:101,retained:false,point:original})
  assert.equal(reference.inspect(ellipse,1200).retained,true)
  assert.throws(()=>reference.inspect(raised,2401),/outside/)
}finally{runtime.destroy()}

const origin="http://127.0.0.1"
const browser=await launchChrome()
const retainedColor=[32,45,133,255]
const filteredColor=[247,246,241,255]
const report=async page=>JSON.parse(await page.locator("#stream-report-json").textContent())
const ready=page=>page.locator('#stream-status[data-mode="cpu"][data-ready="true"]').waitFor()
const status=page=>page.locator("#stream-source-status")
async function open(mobile=false){
  const errors=[],network=[]
  const page=await browser.newPage({viewport:mobile?{width:390,height:844}:{width:1180,height:850},
    isMobile:mobile,hasTouch:mobile})
  page.on("pageerror",error=>errors.push(error.message))
  page.on("request",request=>{if(/^https?:/.test(request.url()))network.push(request.url())})
  await page.addInitScript(()=>{
    window.readbacks=0
    if(globalThis.GPUBuffer){
      const map=GPUBuffer.prototype.mapAsync
      GPUBuffer.prototype.mapAsync=function(...args){window.readbacks++;return map.apply(this,args)}
    }
    Object.defineProperty(navigator,"gpu",{value:undefined})
  })
  await page.route(origin+"/**",route=>{
    const path=new URL(route.request().url()).pathname
    if(path==="/stream")return route.fulfill({path:stream,contentType:"text/html"})
    if(path==="/data/normalized.arrows")
      return route.fulfill({body:fixture,contentType:"application/vnd.apache.arrow.stream"})
    return route.abort()
  })
  return {page,errors,network}
}
const color=(page,ordinal)=>page.locator("#stream-source-canvas").evaluate((canvas,id)=>
  Array.from(canvas.getContext("2d").getImageData(id%49,Math.floor(id/49),1,1).data),ordinal)
async function checkedRow(page,ordinal,retained,point){
  await page.locator("#stream-residency-report").evaluate(details=>details.open=true)
  await page.waitForFunction(({ordinal,retained})=>{
    const text=document.querySelector("#stream-report-json").textContent
    if(!text)return false
    const report=JSON.parse(text)
    return report.sourceInspection?.ordinal===ordinal&&report.sourceInspection?.retained===retained
  },{ordinal,retained})
  const value=await report(page)
  assert.equal(value.backend,"cpu")
  assert.equal(value.activity,null)
  assert.equal(value.sourceInspection.backend,"cpu")
  assert.equal(value.sourceInspection.bytes,0)
  assert.ok(!Object.hasOwn(value.sourceInspection,"slot"))
  if(point)assert.deepEqual(value.sourceInspection.point,point)
  assert.equal(await page.evaluate(()=>readbacks),0)
}
try{
  const desktop=await open()
  const {page}=desktop
  await page.goto(origin+"/stream")
  await ready(page)
  assert.equal(await page.locator("#stream-source-canvas").count(),0)
  assert.match(await page.locator("#stream-source-unavailable").textContent(),/requires WebGPU/)
  await page.getByRole("link",{name:"Open CPU row lookup"}).press("Enter")
  await page.waitForURL(url=>url.searchParams.get("study")==="source-row")
  await ready(page)
  await checkedRow(page,101,true,original)
  assert.equal(new URL(page.url()).searchParams.get("study"),"source-row")
  assert.equal(await page.locator("#stream-source-mode").textContent(),"CPU reference")
  assert.equal(await page.locator("#stream-source-brushed-key").isVisible(),false)
  assert.deepEqual(await color(page,101),retainedColor)
  await page.getByRole("button",{name:"Raise minimum to 0.60 m"}).press("Enter")
  await ready(page)
  await checkedRow(page,101,false,original)
  assert.deepEqual(await color(page,101),filteredColor)
  assert.match(await status(page).textContent(),/Ordinal 101.*filtered out.*0\.545583 m.*CPU reference/)
  await page.getByRole("button",{name:"Restore full range"}).press("Enter")
  await ready(page)
  await checkedRow(page,101,true,original)
  const canvas=page.getByRole("img",{name:"CPU reference source grid, east right and north down"})
  await canvas.press("ArrowRight")
  assert.equal(await page.inputValue("#stream-source-ordinal"),"102")
  await canvas.press("Enter")
  await checkedRow(page,102,true)
  await canvas.press("Escape")
  assert.equal(await page.locator("#stream-source-crosshair").isVisible(),false)
  assert.equal((await report(page)).sourceInspection,null)
  const ordinal=page.getByRole("spinbutton",{name:"Ordinal"})
  await ordinal.fill("2401")
  await ordinal.press("Enter")
  assert.match(await status(page).textContent(),/0 to 2,400/)
  await ordinal.fill("101")
  await ordinal.press("Enter")
  await checkedRow(page,101,true,original)
  assert.deepEqual(desktop.errors,[])
  await page.close()

  const phone=await open(true)
  const offline=pathToFileURL(stream)
  offline.searchParams.set("study","source-row")
  await phone.page.goto(offline.href)
  await ready(phone.page)
  await checkedRow(phone.page,101,true,original)
  assert.ok(await phone.page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  await phone.page.selectOption("#stream-shape","ellipse")
  await phone.page.waitForFunction(()=>document.querySelector("#stream-status").textContent==="Range applied · CPU reference")
  await ready(phone.page)
  assert.deepEqual(await color(phone.page,101),filteredColor)
  const map=phone.page.getByRole("img",{name:"CPU reference source grid, east right and north down"})
  await map.scrollIntoViewIfNeeded()
  const [x,y]=await map.evaluate(canvas=>{
    const {left,top,width,height}=canvas.getBoundingClientRect()
    return [left+width/2,top+height/2]
  })
  await phone.page.touchscreen.tap(x,y)
  await checkedRow(phone.page,1200,true,[0,0,.6400517272949219])
  assert.deepEqual(phone.network,[],"Offline study performs no network requests")
  assert.deepEqual(phone.errors,[])
  const comparison=await open(true)
  const replay=JSON.parse(readFileSync(resolve(stage,"gallery.json"))).examples.find(e=>e.id==="stream").density_line.comparison
  await comparison.page.goto(new URL(replay.offline,pathToFileURL(stream)).href)
  await ready(comparison.page)
  assert.match(await comparison.page.textContent("#fraction-note"),/density lines need WebGPU/)
  assert.ok(await comparison.page.locator("#fraction-live").isHidden())
  assert.ok(await comparison.page.locator("#fraction-example").isVisible())
  assert.equal(await comparison.page.getAttribute("#fraction-example","href"),"./viz-lang-Studio.html#std_brush_fraction")
  assert.ok(await comparison.page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  assert.equal(await comparison.page.evaluate(()=>window.readbacks),0)
  assert.deepEqual(comparison.errors,[])
  assert.deepEqual(comparison.network,[])
  await comparison.page.close()
  console.log("Stream CPU source replay passed for checked box and ellipse, keyboard, touch, offline, comparison fallback and zero GPU readback")
}finally{await browser.close()}
