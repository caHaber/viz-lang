// Run against an assembled browser bundle with a WebGPU adapter.
// VIZ_DENSITY_BUNDLES may point to a frozen bundle directory.
import assert from "node:assert/strict"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const root=resolve(process.env.VIZ_DENSITY_BUNDLES??"target/viz")
const mixed="?density=14,10&line=histogram&compareLine=column,14"
const browser=await launchChrome()
const errors=[]

async function open({phone=false,studio=false,query=mixed,cpu=false}={}){
  const page=await browser.newPage(phone?{viewport:{width:360,height:800},isMobile:true,hasTouch:true}:
    {viewport:{width:1330,height:990}})
  page.setDefaultTimeout(45_000)
  page.on("pageerror",error=>errors.push(error.message))
  await page.addInitScript(cpu=>{
    window.mapSizes=[]
    if(cpu){Object.defineProperty(navigator,"gpu",{value:undefined});return}
    const original=GPUBuffer.prototype.mapAsync
    GPUBuffer.prototype.mapAsync=function(mode,offset=0,size){
      window.mapSizes.push(size??this.size-offset)
      return original.apply(this,arguments)
    }
  },cpu)
  const url=pathToFileURL(resolve(root,studio?"viz-lang-Studio.html":"viz-lang-Stream.html"))
  url.search=query
  if(studio)url.hash="spiral"
  await page.goto(url.href)
  if(!cpu){
    const adapter=await webGpuAdapter(page)
    assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
  }
  return page
}
const maps=page=>page.evaluate(()=>window.mapSizes)
const peerReady=page=>page.waitForFunction(()=>{
  return !document.querySelector("#fraction-peer").hidden&&!document.querySelector("#fraction-peer-read").disabled
})
const report=async page=>JSON.parse(await page.textContent("#stream-report-json"))
const readReady=(page,id)=>page.waitForFunction(id=>document.getElementById(id).textContent.includes("32 B read"),id)

try{
  const phone=await open({phone:true})
  await peerReady(phone)
  await phone.locator("#stream-residency-report").evaluate(el=>{el.open=true})
  await phone.waitForFunction(()=>document.querySelector("#stream-report-json").textContent.includes("histogramChart"))
  assert.ok(await phone.locator("#fraction-line-controls").isHidden())
  assert.ok(await phone.locator("#fraction-peer-bin").isVisible())
  assert.equal(await phone.inputValue("#fraction-bin"),"10")
  assert.equal(await phone.inputValue("#fraction-peer-bin"),"10")
  assert.equal(await phone.inputValue("#fraction-peer-direction"),"column")
  assert.equal(await phone.inputValue("#fraction-peer-line"),"14")
  assert.ok(await phone.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))

  const initial=(await report(phone)).histogramChart
  assert.equal(initial.plan.bins,28)
  assert.equal(initial.peer.plan.port,"density-line")
  assert.equal(initial.peer.activity.revision.producer,initial.activity.revision.producer)
  assert.notEqual(initial.peer.activity.revision.attachment,initial.activity.revision.attachment)
  assert.deepEqual(await maps(phone),[])

  // The public ridge's bin 10 contains 179 observations over its full
  // elevation range. Of those, 99 lie at x <= 0 (the left-half brush).
  await phone.locator("#fraction-inspect").tap()
  await readReady(phone,"fraction-result")
  assert.match(await phone.textContent("#fraction-result"),/Bin 10 · 99 of 179 selected/)
  await phone.locator("#fraction-peer-read").tap()
  await readReady(phone,"fraction-peer-result")
  assert.match(await phone.textContent("#fraction-peer-result"),/Cell \(14, 10\) · 4 of 4 selected/)
  const inspected=(await report(phone)).histogramChart
  assert.equal(inspected.inspection.total,179)
  assert.equal(inspected.peer.inspection.total,4)

  await phone.locator("#fraction-bin").press("ArrowRight")
  assert.equal(await phone.textContent("#fraction-result"),"")
  assert.match(await phone.textContent("#fraction-peer-result"),/Cell \(14, 10\)/)
  assert.equal(await phone.inputValue("#fraction-peer-bin"),"10")
  await phone.locator("#fraction-bin").press("ArrowLeft")
  await phone.locator("#fraction-inspect").tap()
  await readReady(phone,"fraction-result")
  const thumb=phone.locator("#fraction-peer-bin")
  const rect=await thumb.boundingBox()
  await thumb.tap({position:{x:rect.width*.85,y:rect.height/2}})
  assert.notEqual(await thumb.inputValue(),"10")
  assert.equal(await phone.textContent("#fraction-peer-result"),"")
  assert.match(await phone.textContent("#fraction-result"),/Bin 10 · 99 of 179/)
  await phone.locator("#fraction-peer-line").press("End")
  await peerReady(phone)
  assert.equal(await phone.inputValue("#fraction-peer-line"),"31")
  assert.match(await phone.textContent("#fraction-result"),/Bin 10 · 99 of 179/)
  assert.deepEqual(await maps(phone),[32,32,32])

  await phone.locator("#stream-reset-view").tap()
  assert.equal(await phone.textContent("#fraction-result"),"")
  assert.equal(await phone.textContent("#fraction-peer-result"),"")
  await phone.locator("#fraction-inspect").tap()
  await readReady(phone,"fraction-result")
  assert.match(await phone.textContent("#fraction-result"),/Bin 10 · 179 of 179 selected/)
  assert.equal((await report(phone)).activity.readback.automaticBytes,0)
  await phone.locator("#projection-density").tap()
  assert.ok(await phone.locator("#fraction-peer").isHidden())
  assert.ok(await phone.locator("#fraction-chart").isVisible())
  assert.deepEqual(await maps(phone),[32,32,32,32])
  await phone.close()

  const desktop=await open({studio:true,query:""})
  const pressWhenReady=async selector=>{
    const trigger=desktop.locator(selector+":enabled")
    await trigger.waitFor()
    await trigger.press("Enter")
  }
  await pressWhenReady("#fraction-toggle")
  await pressWhenReady("#fraction-add-line")
  await peerReady(desktop)
  assert.ok(await desktop.locator("#density-panel").isVisible())
  assert.ok(await desktop.locator("#fraction-pin").isHidden())
  assert.equal(await desktop.locator("#fraction-peer-line").evaluate(el=>document.activeElement===el),true)
  await desktop.locator("#fraction-peer-bin").press("End")
  assert.equal(await desktop.inputValue("#fraction-peer-bin"),"31")
  assert.notEqual(await desktop.inputValue("#fraction-bin"),"31")
  assert.deepEqual(await maps(desktop),[])
  await desktop.locator("#fraction-peer-close").press("Enter")
  assert.ok(await desktop.locator("#fraction-peer").isHidden())
  assert.equal(await desktop.locator("#fraction-add-line").evaluate(el=>document.activeElement===el),true)
  await pressWhenReady("#fraction-add-line")
  await peerReady(desktop)
  assert.deepEqual(await maps(desktop),[],"reattachment must not inspect either consumer")
  // This navigation tears down both resident attachments. The destination
  // explicitly requests GPU mean and SD reduction for three groups.
  await desktop.locator('[data-sample="summary"]').click()
  await desktop.waitForFunction(()=>document.getElementById("statusText").textContent.startsWith("Checked summary"))
  await desktop.locator("#fraction-panel").waitFor({state:"hidden"})
  assert.ok(await desktop.locator("#fraction-add-line").isHidden())
  assert.deepEqual(await maps(desktop),[96],"only the new chart reads its 3 × 32-byte reduction")
  await desktop.close()

  // Going Back can change only the query for the same checked chart. The
  // replacement producer must reattach the two public consumers.
  const historyPage=await open({studio:true})
  await peerReady(historyPage)
  await historyPage.evaluate(()=>{
    const next=new URL(location.href)
    next.search="?density=5,6&line=histogram&compareLine=row,6"
    history.pushState(null,"",next)
    dispatchEvent(new PopStateEvent("popstate"))
  })
  const restored=async (direction,bin)=>{
    await historyPage.waitForFunction(([direction,bin])=>
      !document.querySelector("#fraction-peer").hidden&&!document.querySelector("#fraction-peer-read").disabled&&
      document.querySelector("#fraction-peer-direction").value===direction&&
      document.querySelector("#fraction-bin").value===bin,[direction,bin])
    assert.deepEqual(await maps(historyPage),[])
  }
  await restored("row","5")
  await historyPage.goBack()
  await restored("column","10")
  await historyPage.goForward()
  await restored("row","5")
  await historyPage.close()

  const duplicate=await open({query:mixed+"&compareLine=row,10"})
  await duplicate.locator('#stream-status[data-ready="true"]').waitFor()
  assert.ok(await duplicate.locator("#fraction-panel").isHidden())
  assert.deepEqual(await maps(duplicate),[])
  await duplicate.close()

  const cpu=await open({phone:true,cpu:true})
  await cpu.locator("[data-webgpu-error]").first().waitFor()
  assert.ok(await cpu.locator("#fraction-panel").isHidden())
  assert.equal(await cpu.locator("#fraction-panel canvas").count(),0)
  assert.deepEqual(await maps(cpu),[])
  await cpu.close()

  assert.deepEqual(errors,[])
  console.log("Mixed histogram and density line replay, independent inspection, keyboard, touch and missing WebGPU warning passed")
}finally{await browser.close()}
