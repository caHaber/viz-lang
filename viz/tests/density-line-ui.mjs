// The two controls share a brush and one projection cell. Moving a line
// must never rebuild the density planes or submit a new parent draw.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const root=resolve(process.env.VIZ_DENSITY_BUNDLES??"target/viz")
const manifest=JSON.parse(readFileSync(resolve(root,"gallery.json")))
const browser=await launchChrome()
const errors=[]
const settle=page=>page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
const read=async(page)=>{
  await page.locator("#fraction-inspect").click()
  await page.waitForFunction(()=>document.getElementById("fraction-result").textContent.includes("B read"))
  return page.textContent("#fraction-result")
}
async function open(id,phone=false){
  const record=manifest.examples.find(e=>e.id===id).density_line
  const page=await browser.newPage(phone?{viewport:{width:360,height:800},isMobile:true,hasTouch:true}:
    {viewport:{width:1330,height:990}})
  page.on("pageerror",error=>{errors.push(error.message);console.error(error.message)})
  await page.addInitScript(()=>{
    const map=GPUBuffer.prototype.mapAsync
    window.mapSizes=[]
    GPUBuffer.prototype.mapAsync=function(mode,offset=0,size){
      window.mapSizes.push(size??this.size-offset)
      return map.apply(this,arguments)
    }
  })
  await page.goto(new URL(record.offline,pathToFileURL(resolve(root,"gallery.json"))).href)
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
  const panel=page.locator("#fraction-panel")
  try{
    await panel.waitFor()
    await page.waitForFunction(()=>!document.querySelector("#fraction-inspect").disabled||
      !document.querySelector("#fraction-panel").hidden&&document.querySelector("#fraction-live").hidden)
    await settle(page)
    assert.ok(await page.locator("#fraction-line-controls").isVisible(),await panel.textContent())
    assert.equal(await page.inputValue("#fraction-direction"),record.direction)
    assert.equal(await page.inputValue("#fraction-bin"),String(record.bin))
    assert.ok(await panel.evaluate(el=>el.scrollWidth<=el.clientWidth))
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
    assert.deepEqual(await page.evaluate(()=>window.mapSizes),[])
    if(process.env.VIZ_DENSITY_CAPTURE){
      await panel.screenshot({path:"target/density-line-"+id+".png"})
      await page.locator("#density-panel").screenshot({path:"target/density-panel-"+id+".png"})
    }
  }catch(error){
    console.error(id,(await panel.textContent()).slice(0,360))
    throw error
  }
  return {page,record}
}
try{
  const {page:phone,record}=await open("stream",true)
  await phone.locator("#stream-residency-report").evaluate(el=>{el.open=true})
  await phone.waitForFunction(()=>document.getElementById("stream-report-json").textContent.includes("histogramChart"))
  const report=async()=>JSON.parse(await phone.textContent("#stream-report-json"))
  const before=await report()
  assert.equal(before.histogramChart.plan.id,record.id)
  assert.equal(before.histogramChart.activity.storageBytes,1056)
  assert.equal(before.histogramChart.activity.selectorBytes,4)
  assert.equal(before.histogramChart.activity.selectorUploadBytes,4)
  assert.equal(before.histogramChart.activity.sharedDensityBytes,8216)
  assert.equal(before.activity.readback.automaticBytes,0)
  assert.equal(before.activity.readback.mapsRequested,0)
  assert.deepEqual(before.histogramChart.activity.densityLine,{row:10})
  await phone.locator("#fraction-inspect").tap()
  await phone.waitForFunction(()=>document.getElementById("fraction-result").textContent.includes("32 B read"))
  assert.match(await phone.textContent("#fraction-result"),/Cell \(14, 10\) · 4 of 4 selected · 100.0%/)
  assert.equal((await report()).histogramChart.inspection.total,4)
  const slider=phone.locator("#fraction-line")
  const box=await slider.boundingBox()
  await slider.tap({position:{x:box.width*.67,y:box.height/2}})
  await phone.waitForFunction(()=>!document.getElementById("fraction-inspect").disabled)
  await settle(phone)
  const moved=await report()
  assert.notEqual(await slider.inputValue(),"10")
  assert.equal(await slider.inputValue(),await phone.inputValue("#density-row"))
  assert.equal(await phone.textContent("#fraction-result"),"")
  assert.equal(moved.histogramChart.inspection,null)
  assert.equal(moved.activity.view.renderSubmissions,before.activity.view.renderSubmissions)
  assert.equal(moved.activity.view.densityDispatches,before.activity.view.densityDispatches)
  assert.equal(moved.activity.densityLine.selectorUploadBytes,8)
  assert.equal(moved.activity.densityLine.additionalSubmissions,1)
  assert.equal(moved.histogramChart.activity.dispatches,before.histogramChart.activity.dispatches+3)
  assert.deepEqual(await phone.evaluate(()=>window.mapSizes),[32])
  const plot=phone.locator("#fraction-chart")
  const rect=await plot.boundingBox()
  await plot.tap({position:{x:72+(rect.width-90)*.8,y:90}})
  assert.equal(await phone.inputValue("#density-column"),"25")
  assert.equal((await report()).histogramChart.activity.updates,moved.histogramChart.activity.updates)
  assert.match(await read(phone),/Cell \(25, \d+\) · 0 of /)
  await phone.locator("#fraction-slice").tap()
  assert.match(await read(phone),/100.0%/)
  await phone.locator("#density-column").fill("32")
  assert.ok(await phone.locator("#fraction-inspect").isDisabled())
  await phone.locator("#density-column").fill("21")
  assert.equal(await phone.inputValue("#fraction-bin"),"21")
  await phone.locator("#projection-density").tap()
  assert.ok(await phone.locator("#fraction-panel").isHidden())
  const closed=await report()
  assert.equal(closed.histogramChart,null)
  assert.equal(moved.storage.liveLogicalBytes-closed.storage.liveLogicalBytes,1056+176+4)
  assert.equal(closed.activity.readback.explicitInspectionBytes,96)
  assert.deepEqual(await phone.evaluate(()=>window.mapSizes),[32,32,32])
  await phone.close()

  const {page}=await open("studio-spiral")
  assert.equal(await page.inputValue("#fraction-direction"),"column")
  await page.locator("#fraction-line").press("End")
  await page.waitForFunction(()=>!document.getElementById("fraction-inspect").disabled)
  assert.equal(await page.inputValue("#density-column"),"31")
  assert.match(await page.textContent("#fraction-note"),/\[0.96875, 1\]/)
  await page.locator("#fraction-bin").press("ArrowRight")
  assert.equal(await page.inputValue("#density-row"),"17")
  await page.locator("#fraction-direction").selectOption("row")
  assert.equal(await page.inputValue("#fraction-line"),"17")
  assert.equal(await page.inputValue("#fraction-bin"),"31")
  await page.locator("#density-pick").press("Enter")
  await page.keyboard.press("ArrowDown")
  assert.equal(await page.inputValue("#fraction-line"),"16")
  await page.keyboard.press("Escape")
  assert.deepEqual(await page.evaluate(()=>window.mapSizes),[])
  await page.locator("#fraction-close").press("Enter")
  await page.locator("#fraction-toggle").press("Enter")
  await page.locator("#fraction-live").waitFor()
  await page.waitForFunction(()=>!document.getElementById("fraction-inspect").disabled)
  assert.ok(await page.locator("#fraction-line-controls").isHidden())
  await page.locator("#density-plot").press("Enter")
  await page.locator("#fraction-line-controls").waitFor()
  await page.waitForFunction(()=>!document.getElementById("fraction-inspect").disabled)
  await page.locator('[data-sample="summary"]').click()
  await page.locator("#projection-density").waitFor({state:"hidden"})
  assert.equal(new URL(page.url()).searchParams.get("line"),null)
  assert.ok(await page.locator("#fraction-panel").isHidden())
  await page.close()
  assert.deepEqual(errors,[])
  console.log("Density line gallery replay, child-only selection, exact counts, linked picking and keyboard/touch passed")
}finally{await browser.close()}
