// A gallery deep link moves only the highlight. Count inspections are opt-in,
// brush and range changes invalidate them, and changing charts clears state.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const root=resolve(process.env.VIZ_DENSITY_BUNDLES??"target/viz")
const gallery=JSON.parse(readFileSync(resolve(root,"gallery.json")))
const browser=await launchChrome()
const errors=[]
const settle=page=>page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
async function session(id,phone=false){
  const example=gallery.examples.find(item=>item.id===id)
  const {offline,cell}=example.projection_density
  const page=await browser.newPage(phone?{viewport:{width:365,height:790},isMobile:true,hasTouch:true}:{viewport:{width:1410,height:990}})
  page.on("pageerror",error=>errors.push(error.message))
  await page.addInitScript(()=>{
    window.mapped=[]
    const map=GPUBuffer.prototype.mapAsync
    GPUBuffer.prototype.mapAsync=function(mode,offset=0,size){
      window.mapped.push(size??this.size-offset)
      return map.apply(this,arguments)
    }
  })
  const url=new URL(offline,pathToFileURL(resolve(root,"gallery.json")))
  await page.goto(url.href)
  if(id==="stream")await page.locator('#stream-status[data-mode="gpu"][data-ready="true"]').waitFor()
  else await page.waitForFunction(name=>document.getElementById("statusText").textContent.startsWith("Checked "+name),example.input.generator)
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
  await page.locator("#density-panel").waitFor()
  assert.equal(await page.getAttribute("#projection-density","aria-pressed"),"true")
  const position=()=>page.evaluate(()=>["column","row"].map(key=>document.getElementById("density-"+key).valueAsNumber))
  assert.deepEqual(await position(),cell)
  const mapped=()=>page.evaluate(()=>window.mapped.slice())
  const read=async()=>{
    const start=(await mapped()).length
    const inspect=page.locator("#density-inspect")
    if(phone)await inspect.tap()
    else await inspect.press("Enter")
    await page.waitForFunction(()=>document.getElementById("density-result").textContent.includes("12 B read"))
    const result=await page.textContent("#density-result")
    assert.deepEqual((await mapped()).slice(start),[12])
    return result
  }
  const invalidated=()=>page.waitForFunction(()=>!document.getElementById("density-result").textContent)
  assert.equal(await page.textContent("#density-result"),"")
  assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1),true,"Page fits the viewport")
  return {page,cell,position,mapped,read,invalidated}
}
try{
  const {page,position,cell,mapped,read,invalidated}=await session("studio-spiral")
  const before=await mapped()
  assert.ok(!before.includes(12),"The URL did not inspect a cell")
  const plot=page.locator("#plot canvas[role=img]")
  await page.locator("#density-pick").press("Enter")
  assert.ok(await plot.evaluate(el=>document.activeElement===el))
  await page.keyboard.press("ArrowUp")
  assert.deepEqual(await position(),[cell[0],cell[1]+1])
  await page.keyboard.press("ArrowDown")
  await page.keyboard.press("Escape")
  assert.equal(await page.getAttribute("#density-pick","aria-pressed"),"false")
  assert.equal(await page.evaluate(()=>document.activeElement.id),"density-pick")
  assert.deepEqual(await mapped(),before)
  const summary=await read()
  const [,selected,total]=summary.replaceAll(",","").match(/(\d+) brushed of (\d+) points/)
  assert.ok(Number(total)>0)
  assert.equal(selected,total)
  assert.match(summary,/normalized x \[0\.5, 0\.53125\)/)
  await page.locator("#density-brush").press("Enter")
  await invalidated()
  await page.locator("#measureBrush").press("Enter")
  await page.waitForFunction(n=>document.getElementById("selection").textContent.replaceAll(",","").includes(n),total)
  await page.locator("#density-column").fill("32")
  assert.ok(await page.locator("#density-inspect").isDisabled())
  assert.ok(await page.locator("#density-brush").isDisabled())
  await page.locator("#density-column").fill(String(cell[0]+1))
  assert.match(await read(),/0 brushed of /)
  await page.locator("#clearBrush").press("Enter")
  await invalidated()
  await page.locator("#projection-density").press("Enter")
  assert.ok(await page.locator("#density-panel").isHidden())
  await page.locator('[data-sample="summary"]').click()
  await page.locator("#projection-density").waitFor({state:"hidden"})
  assert.equal(new URL(page.url()).searchParams.get("density"),null)
  await page.close()

  const mobile=await session("stream",true)
  const phone=mobile.page
  const report=async()=>JSON.parse(await phone.textContent("#stream-report-json"))
  await phone.locator("#stream-residency-report").evaluate(el=>{el.open=true})
  await phone.waitForFunction(()=>document.getElementById("stream-report-json").textContent.includes("stream-lab-residency"))
  const initial=await report()
  assert.equal(initial.activity.view.densityBytes,8216)
  assert.equal(initial.activity.view.projection,"density")
  assert.equal(initial.activity.readback.automaticBytes,0)
  assert.equal(initial.activity.view.densityInspectionBytes,0)
  assert.equal(initial.densityInspection,null)
  assert.match(await mobile.read(),/4 brushed of 4 points/)
  const inspected=await report()
  assert.equal(inspected.densityInspection.all,4)
  assert.equal(inspected.activity.view.densityInspectionBytes,12)
  assert.equal(inspected.activity.readback.explicitInspectionBytes,12)
  await phone.locator("#density-brush").tap()
  await mobile.invalidated()
  await settle(phone)
  assert.equal((await report()).activity.view.densityBrushDispatches,1)
  assert.equal((await report()).densityInspection,null)
  await phone.locator("#stream-equal-tail").tap()
  await phone.locator("#stream-cumulative").tap()
  await phone.locator("#density-pick").tap()
  const canvas=phone.locator("#stream-plot canvas[role=img]")
  const old=await mobile.position()
  await canvas.tap({position:await canvas.evaluate(el=>({x:el.clientWidth*.18,y:el.clientHeight*.87}))})
  assert.notDeepEqual(await mobile.position(),old)
  await phone.locator("#density-pick").tap()
  await mobile.read()
  await phone.locator("#stream-min").evaluate(el=>{
    el.value="0.60"
    el.dispatchEvent(new Event("input",{bubbles:true}))
  })
  await mobile.invalidated()
  await phone.locator('#stream-status[data-ready="true"]').waitFor()
  const fresh=await report()
  assert.ok(fresh.revisions.range>initial.revisions.range)
  assert.equal(fresh.activity.view.currentRange.densityInspectionBytes,0)
  assert.equal(fresh.activity.view.equalTail,true)
  assert.equal(fresh.activity.view.distribution,"cumulative")
  assert.equal(fresh.activity.view.projection,"density")
  assert.equal(fresh.activity.readback.automaticBytes,0)
  assert.equal(fresh.activity.view.densityInspectionBytes,24)
  assert.equal(fresh.densityInspection,null)
  await phone.locator("#projection-density").tap()
  assert.ok(await phone.locator("#density-panel").isHidden())
  assert.equal((await report()).activity.view.densityBytes,8216,"The reusable buffer stays accounted for")
  await phone.close()
  assert.deepEqual(errors,[])
  console.log("Linked projection density URLs, exact brushing, inspection, revision invalidation, keyboard and touch passed")
}finally{await browser.close()}
