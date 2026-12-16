// Run against the Stream bundle containing the staged histogram swap.
import assert from "node:assert/strict"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"
const input=process.env.VIZ_STREAM_SWAP_URL
const local=pathToFileURL(resolve("target/viz/viz-lang-Stream.html")).href
const url=new URL(input?(/^(file|https?):/.test(input)?input:pathToFileURL(resolve(input)).href):local)
url.search="?density=14,10&line=histogram&compareLine=column,14"
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:390,height:844},hasTouch:true,isMobile:true})
  page.setDefaultTimeout(60_000)
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.addInitScript(()=>{
    window.swapTestMaps=0
    const map=GPUBuffer.prototype.mapAsync
    GPUBuffer.prototype.mapAsync=function(...args){swapTestMaps++;return map.apply(this,args)}
    const request=GPUAdapter.prototype.requestDevice
    GPUAdapter.prototype.requestDevice=async function(...args){
      const device=await request.apply(this,args)
      window.swapTestDevice=device
      return device
    }
  })
  await page.goto(url.href)
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
  const fraction=id=>page.locator("#fraction-"+id)
  const receipt=async()=>JSON.parse(await page.textContent("#stream-report-json"))
  const read=async(button,result,expected)=>{
    await fraction(button).tap()
    await page.waitForFunction(result=>document.getElementById("fraction-"+result).textContent.includes("32 B read"),result)
    assert.match(await fraction(result).textContent(),expected)
  }
  await page.locator('#stream-status[data-mode="gpu"][data-ready="true"]').waitFor()
  await fraction("peer-read").waitFor()
  await page.locator("#stream-residency-report").evaluate(details=>{details.open=true})
  await page.waitForFunction(()=>document.getElementById("stream-report-json").textContent.includes("histogramChart"))
  assert.equal(await page.evaluate(()=>swapTestMaps),0)
  await read("inspect","result",/Bin 10 · 99 of 179 selected/)
  await read("peer-read","peer-result",/Cell \(14, 10\) · 4 of 4 selected/)
  const before=await receipt()
  await fraction("swap").locator("summary").tap()
  await fraction("swap-stage").tap()
  await fraction("swap-preview").waitFor()
  assert.match(await fraction("swap-source").textContent(),/\(total - selected\) \/ total/)
  assert.match(await fraction("swap-revision").textContent(),/Histogram revision.*attachment/)
  assert.equal((await receipt()).histogramChart.plan.id,before.histogramChart.plan.id)
  assert.deepEqual((await receipt()).histogramChart.peer,before.histogramChart.peer)

  // Advance the actual brush/slice revision while a proposal is staged.
  await fraction("slice").tap()
  await page.waitForFunction(previous=>{
    const value=JSON.parse(document.getElementById("stream-report-json").textContent)
    return value.histogramChart?.activity.revision?.histogram>previous
  },before.histogramChart.activity.revision.histogram)
  const advanced=await receipt()
  await fraction("swap-apply").tap()
  await page.getByText("The histogram changed after staging.",{exact:false}).waitFor()
  const rejected=await receipt()
  assert.equal(rejected.histogramChart.replacement.status,"rejected")
  assert.equal(rejected.histogramChart.replacement.code,"E_STALE")
  assert.equal(rejected.histogramChart.plan.id,before.histogramChart.plan.id)
  assert.deepEqual(rejected.histogramChart.activity,advanced.histogramChart.activity)
  assert.deepEqual(rejected.histogramChart.peer,advanced.histogramChart.peer)
  assert.deepEqual(rejected.activity.view,advanced.activity.view)
  assert.equal(await fraction("chart").locator("canvas").count(),1)
  assert.equal(await page.evaluate(()=>swapTestMaps),2)

  await fraction("reset").tap()
  await read("peer-read","peer-result",/Cell \(14, 10\) · 4 of 4 selected/)
  const peer=await fraction("peer-result").textContent()
  await read("inspect","result",/Bin 10 · 99 of 179 selected/)
  const current=await receipt()
  await fraction("swap-stage").press("Enter")
  await fraction("swap-preview").waitFor()
  await fraction("swap-apply").press("Enter")
  await page.getByText("Unselected fraction is live.",{exact:false}).waitFor()
  const committed=await receipt()
  const replaced=committed.histogramChart
  assert.equal(replaced.replacement.status,"committed")
  assert.notEqual(replaced.plan.id,current.histogramChart.plan.id)
  assert.deepEqual(replaced.replacement.expected,current.histogramChart.activity.revision)
  const {attachment,...after}=replaced.activity.revision
  const {attachment:prior,...priorRevision}=current.histogramChart.activity.revision
  assert.ok(attachment>prior)
  assert.deepEqual(after,priorRevision)
  assert.deepEqual(replaced.replacement.work,{submissions:1,computePasses:3,draws:1,settingsUploadBytes:176,automaticReadbackBytes:0})
  assert.deepEqual(committed.activity.view,current.activity.view)
  assert.deepEqual(committed.activity.selection,current.activity.selection)
  assert.deepEqual(replaced.peer,current.histogramChart.peer)
  assert.equal(committed.storage.liveLogicalBytes,current.storage.liveLogicalBytes)
  assert.equal(await fraction("peer-result").textContent(),peer)
  assert.equal(await fraction("result").textContent(),"")
  assert.equal(await fraction("chart").locator("canvas").count(),1)
  assert.equal(await page.evaluate(()=>swapTestMaps),4)
  await read("inspect","result",/Bin 10 · 80 of 179 unselected/)
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  await fraction("swap-stage").press("Enter")
  await fraction("swap-preview").waitFor()
  await fraction("swap-apply").press("Enter")
  await page.getByText("Selected fraction is live.",{exact:false}).waitFor()
  assert.equal((await receipt()).histogramChart.plan.id,before.histogramChart.plan.id)

  await fraction("swap-stage").tap()
  await fraction("swap-preview").waitFor()
  await page.evaluate(()=>{
    const wait=GPUQueue.prototype.onSubmittedWorkDone
    const gate=new Promise(resolve=>{window.releaseSwapTest=resolve})
    GPUQueue.prototype.onSubmittedWorkDone=function(...args){
      GPUQueue.prototype.onSubmittedWorkDone=wait
      window.heldSwapCanvas=document.querySelector(".fraction-swap-candidate")
      return Promise.all([wait.apply(this,args),gate]).then(()=>undefined)
    }
  })
  await fraction("swap-apply").tap()
  await page.waitForFunction(()=>!!window.heldSwapCanvas?.getContext("webgpu").getConfiguration())
  const mapsBeforeClose=await page.evaluate(()=>swapTestMaps)
  try{
    await fraction("close").tap()
    assert.equal(await page.evaluate(()=>!!heldSwapCanvas.getContext("webgpu").getConfiguration()),false)
    assert.equal(await fraction("chart").locator("canvas").count(),0)
    assert.equal(await page.evaluate(()=>swapTestMaps),mapsBeforeClose)
    // Reopen with queue completion still withheld from the rejected attempt.
    await fraction("toggle").tap()
    await fraction("inspect").waitFor()
    await page.waitForFunction(()=>{
      const report=JSON.parse(document.getElementById("stream-report-json").textContent)
      return !!report.histogramChart?.activity.revision
    })
  }finally{await page.evaluate(()=>releaseSwapTest())}

  assert.equal(await fraction("swap").evaluate(details=>details.open),false)
  await fraction("swap").locator("summary").tap()
  await fraction("swap-stage").tap()
  await fraction("swap-preview").waitFor()
  await page.evaluate(()=>swapTestDevice.destroy())
  await page.locator("#stream-chart-host [data-webgpu-error], #chart-host [data-webgpu-error]").waitFor()
  assert.ok(await fraction("panel").isHidden())
  assert.equal(await fraction("chart").locator("canvas").count(),0)
  assert.deepEqual(errors,[])
  await page.close()
  console.log("Stream guarded histogram swap preserved mixed state, rejected stale staging and exercised keyboard, touch and device loss.")
}finally{await browser.close()}
