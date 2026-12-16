import assert from "node:assert/strict"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const override=process.env.VIZ_STREAM_PORTS_URL??"target/viz/viz-lang-Stream.html"
const url=new URL(URL.canParse(override)?override:pathToFileURL(resolve(override)).href)
url.search="?density=14,10&line=histogram&compareLine=column,14"
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:320,height:850},hasTouch:true,isMobile:true})
  page.setDefaultTimeout(60_000)
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.addInitScript(()=>{
    window.portTestMaps=0
    const map=GPUBuffer.prototype.mapAsync
    GPUBuffer.prototype.mapAsync=function(...args){portTestMaps++;return map.apply(this,args)}
    const request=GPUAdapter.prototype.requestDevice
    GPUAdapter.prototype.requestDevice=async function(...args){
      const device=await request.apply(this,args)
      window.portTestDevice=device
      return device
    }
  })
  await page.goto(url.href)
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
  const fraction=id=>page.locator("#fraction-"+id)
  const ready=async()=>{
    await page.locator('#stream-status[data-mode="gpu"][data-ready="true"]').waitFor()
    await fraction("peer-read").waitFor()
  }
  const receipt=async()=>JSON.parse(await page.textContent("#stream-report-json"))
  const result=async(id,pattern)=>{
    await page.waitForFunction(({id,pattern})=>new RegExp(pattern).test(
      document.getElementById("fraction-"+id).textContent),{id,pattern:pattern.source})
  }
  const stage=async id=>{
    await fraction(id).press("Enter")
    await fraction("swap-preview").waitFor()
  }
  await ready()
  const initialURL=page.url()
  await page.locator("#stream-residency-report").evaluate(details=>{details.open=true})
  await page.waitForFunction(()=>document.getElementById("stream-report-json").textContent.includes("histogramChart"))
  assert.equal(await fraction("bin").inputValue(),"10")
  assert.equal(await fraction("peer-line").inputValue(),"14")
  assert.equal(await fraction("peer-bin").inputValue(),"10")
  assert.equal(await page.evaluate(()=>portTestMaps),0)
  await fraction("peer-read").tap()
  await result("peer-result",/Cell \(14, 10\) · 4 of 4 selected/)
  const peer=await fraction("peer-result").textContent()

  // Keep the original same-port workflow and explicitly select the
  // unselected share before changing which resident port feeds it.
  await fraction("swap-summary").tap()
  await stage("swap-stage")
  await fraction("swap-apply").tap()
  await result("swap-status",/Unselected fraction is live/)
  const histogram=await receipt()
  assert.equal(histogram.histogramChart.replacement.work.settingsUploadBytes,176)
  assert.equal(await page.evaluate(()=>portTestMaps),1)

  await fraction("swap-orientation").selectOption("row")
  await fraction("swap-index").fill("10")
  await stage("swap-port-stage")
  await result("swap-status",/Density row 10 · unselected fraction staged/)
  await fraction("swap-index").fill("11")
  assert.ok(await fraction("swap-apply").isDisabled())
  await result("swap-status",/selector changed/)
  await fraction("swap-index").fill("10")
  await stage("swap-port-stage")
  assert.match(await fraction("swap-source").textContent(),/\(total - selected\) \/ total/)
  assert.deepEqual((await receipt()).histogramChart.peer,histogram.histogramChart.peer)
  await fraction("swap-apply").tap()
  await result("swap-status",/Density row 10 · unselected fraction is live/)
  const density=await receipt()
  const cross=density.histogramChart.replacement
  assert.equal(cross.fromPort,"histogram")
  assert.equal(cross.toPort,"density-line")
  assert.equal(cross.work.selectorUploadBytes,4)
  assert.equal(cross.work.completedSubmissions,1)
  assert.deepEqual(density.histogramChart.activity.densityLine,{row:10})
  assert.deepEqual(density.histogramChart.peer,histogram.histogramChart.peer)
  assert.deepEqual(density.activity.selection,histogram.activity.selection)
  assert.equal(await fraction("peer-result").textContent(),peer)
  assert.equal(await fraction("peer-bin").inputValue(),"10")
  assert.equal(await fraction("bin").inputValue(),"14")
  assert.match(await fraction("title").textContent(),/Unselected share/)
  assert.notEqual(await fraction("axis").textContent(),await fraction("peer-axis").textContent())
  assert.match(await fraction("swap-cost").textContent(),/4 B selector upload.*0 B automatic readback/)
  assert.equal(await page.evaluate(()=>portTestMaps),1)
  assert.equal(page.url(),initialURL)
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1))

  await fraction("inspect").tap()
  await result("result",/Cell \(14, 10\) · 0 of 4 unselected/)
  await fraction("line").press("ArrowRight")
  await page.waitForFunction(()=>JSON.parse(document.getElementById("stream-report-json").textContent)
    .histogramChart.activity.densityLine.row===11)
  assert.equal(await fraction("peer-bin").inputValue(),"10")
  assert.equal(await fraction("peer-result").textContent(),peer)

  await stage("swap-port-stage")
  await fraction("swap-apply").press("Enter")
  await result("swap-status",/Histogram · unselected fraction is live/)
  const returned=await receipt()
  assert.equal(returned.histogramChart.replacement.fromPort,"density-line")
  assert.equal(returned.histogramChart.replacement.toPort,"histogram")
  assert.equal(returned.histogramChart.replacement.work.selectorUploadBytes,0)
  assert.deepEqual(returned.histogramChart.peer,histogram.histogramChart.peer)
  assert.equal(await fraction("bin").inputValue(),"10")
  assert.equal(await page.evaluate(()=>portTestMaps),2)
  await fraction("inspect").tap()
  await result("result",/Bin 10 · 80 of 179 unselected/)

  await page.reload()
  await ready()
  assert.equal(page.url(),initialURL)
  assert.equal(await fraction("bin").inputValue(),"10")
  await fraction("inspect").tap()
  await result("result",/Bin 10 · 99 of 179 selected/)
  await fraction("swap-summary").tap()
  await stage("swap-port-stage")
  await page.evaluate(()=>portTestDevice.destroy())
  await page.locator("[data-webgpu-error]").waitFor()
  assert.ok(await fraction("swap").isHidden())
  assert.equal(await fraction("chart").locator("canvas").count(),0)
  assert.deepEqual(errors,[])
  console.log("Stream cross-port controls preserved the peer, formula, URL replay and explicit inspections")
}finally{
  await browser.close()
}
