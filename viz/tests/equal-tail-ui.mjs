// Equal-tail rendering stays device-resident. Read the compact marker summary
// explicitly and compare its displayed bins with independently counted ranks.
import assert from "node:assert/strict"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const bundle=process.env.VIZ_EQUAL_TAIL_STUDIO||new URL("../../target/viz/viz-lang-Studio.html",import.meta.url).href
const browser=await launchChrome()
function markerBins(values){
  const count=values.reduce((a,b)=>a+b,0)
  return [10,50,90].map(percent=>{
    if(!count)return "—"
    const rank=Math.ceil(count*percent/100)
    let total=0
    return String(values.findIndex(n=>(total+=n)>=rank)+1)
  })
}
const settle=page=>page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
try{
  const desktop=await browser.newPage({viewport:{width:1280,height:900}})
  const errors=[]
  desktop.on("pageerror",error=>errors.push(error.message))
  await desktop.addInitScript(()=>{
    window.markerMaps=[]
    const original=GPUBuffer.prototype.mapAsync
    GPUBuffer.prototype.mapAsync=function(mode,offset=0,size){
      window.markerMaps.push(size??this.size-offset)
      return original.apply(this,arguments)
    }
  })
  await desktop.goto(bundle+"#spiral")
  await desktop.waitForFunction(()=>document.getElementById("statusText").textContent.startsWith("Checked spiral"))
  const adapter=await webGpuAdapter(desktop)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
  const toggle=desktop.locator("#equal-tail"),inspect=desktop.locator("#inspect-markers")
  const report=desktop.locator("#marker-report")
  const maps=()=>desktop.evaluate(()=>window.markerMaps.slice())
  const terms=group=>report.locator(`#marker-${group}-count, #marker-${group}-p10, #marker-${group}-p50, #marker-${group}-p90`).allTextContents()
  const previous=await maps()
  assert.equal(await inspect.isDisabled(),true)
  await toggle.press("Enter")
  await settle(desktop)
  assert.equal(await toggle.getAttribute("aria-pressed"),"true")
  assert.equal(await inspect.isEnabled(),true)
  assert.deepEqual(await maps(),previous)
  await inspect.press("Enter")
  await report.waitFor()
  assert.match(await desktop.textContent("#marker-status"),/32 bytes read/)
  assert.deepEqual((await maps()).slice(previous.length),[32])
  const all=await terms("all")
  assert.deepEqual(await terms("selected"),all)

  await desktop.locator("#inspectBins").press("Enter")
  await desktop.locator("#binDetails").waitFor()
  const binCounts=await desktop.locator("#binRows tr td:nth-child(2)").evaluateAll(cells=>
    cells.map(cell=>Number(cell.textContent.replaceAll(",",""))))
  assert.deepEqual(all.slice(1),markerBins(binCounts))
  assert.equal(Number(all[0].replaceAll(",","")),binCounts.reduce((sum,count)=>sum+count,0))
  await desktop.locator("#closeBins").press("Enter")
  const mapped=await maps()

  const plot=desktop.locator("#plot canvas[role=img]")
  await plot.press("p")
  await plot.press("ArrowRight")
  await report.waitFor({state:"hidden"})
  await settle(desktop)
  assert.deepEqual(await maps(),mapped)
  await inspect.press("Enter")
  await report.waitFor()
  assert.deepEqual((await maps()).slice(mapped.length),[32])
  const selection=await terms("selected")
  assert.ok(Number(selection[0].replaceAll(",",""))<Number(all[0].replaceAll(",","")))
  const finalMaps=await maps()
  await desktop.locator("#distributionMode").selectOption("cumulative")
  await settle(desktop)
  assert.equal(await toggle.getAttribute("aria-pressed"),"true")
  assert.deepEqual(await maps(),finalMaps)
  await toggle.press("Enter")
  assert.equal(await toggle.getAttribute("aria-pressed"),"false")
  assert.equal(await inspect.isDisabled(),true)
  assert.equal(await report.isVisible(),false)
  await desktop.locator('[data-sample="profile"]').press("Enter")
  assert.equal(await toggle.isVisible(),false)
  assert.deepEqual(errors,[])

  const mobile=await browser.newPage({viewport:{width:390,height:844},hasTouch:true,isMobile:true})
  await mobile.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await mobile.goto(bundle+"#spiral")
  await mobile.locator("#plot [data-webgpu-error]").waitFor()
  assert.equal(await mobile.locator("#equal-tail").isVisible(),false)
  assert.equal(await mobile.locator("#marker-report").isVisible(),false)
  console.log("Studio equal-tail markers: exact ranks, explicit 32-byte inspection, stale clearing and the missing-device warning passed")
}finally{await browser.close()}
