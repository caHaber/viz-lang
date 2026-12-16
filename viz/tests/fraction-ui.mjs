// Public replay opens an actual second checked chart. Pointer, key and range
// changes must never map a buffer until the visitor asks to inspect a bin.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {fractionSlice} from "../web/fraction.js"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const root=resolve(process.env.VIZ_FRACTION_BUNDLES??"target/viz")
const gallery=JSON.parse(readFileSync(resolve(root,"gallery.json")))
const link=id=>new URL(gallery.examples.find(item=>item.id===id).histogram_chart.offline,
  pathToFileURL(resolve(root,"gallery.json"))).href

// Check the two adjacent representable floats on each shared boundary.
const bits=new Uint32Array(1),value=new Float32Array(bits.buffer)
for(let bins=4;bins<=128;bins++){
  const slot=x=>Math.min(bins-1,Math.floor(Math.fround(x*bins)))
  for(let i=0;i<bins;i++){
    const [start,end]=fractionSlice(i,bins)
    assert.equal(slot(start),i)
    assert.equal(slot(end),i)
    value[0]=end
    bits[0]++
    if(i+1<bins)assert.equal(value[0],fractionSlice(i+1,bins)[0])
    else assert.equal(end,1)
  }
}

const browser=await launchChrome()
const errors=[]
async function session(id,cpu=false){
  const phone=id==="stream"
  const page=await browser.newPage(phone?{viewport:{width:360,height:800},isMobile:true,hasTouch:true}:
    {viewport:{width:1330,height:990}})
  page.on("pageerror",e=>errors.push(e.message))
  await page.addInitScript(cpu=>{
    window.mapped=[]
    if(cpu){Object.defineProperty(navigator,"gpu",{value:undefined});return}
    const map=GPUBuffer.prototype.mapAsync
    GPUBuffer.prototype.mapAsync=function(mode,offset=0,size){
      window.mapped.push(size??this.size-offset)
      return map.apply(this,arguments)
    }
  },cpu)
  await page.goto(link(id))
  const panel=page.locator("#fraction-panel")
  await panel.waitFor()
  if(!cpu){
    const adapter=await webGpuAdapter(page)
    assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
    await page.waitForFunction(()=>!document.querySelector("#fraction-inspect").disabled||
      !document.querySelector("#fraction-panel").hidden&&document.querySelector("#fraction-live").hidden)
    assert.ok(await page.locator("#fraction-live").isVisible(),await panel.textContent())
    assert.deepEqual(await page.evaluate(()=>window.mapped),[])
    assert.ok(await panel.evaluate(el=>el.scrollWidth<=el.clientWidth))
    if(process.env.VIZ_FRACTION_CAPTURE)await panel.screenshot({path:"target/fraction-"+id+".png"})
  }
  return page
}
try{
  const phone=await session("stream")
  const read=async()=>{
    await phone.locator("#fraction-inspect").tap()
    await phone.waitForFunction(()=>document.querySelector("#fraction-result").textContent.includes("B read"))
    return phone.textContent("#fraction-result")
  }
  await phone.locator("#stream-residency-report").evaluate(el=>{el.open=true})
  await phone.waitForFunction(()=>document.getElementById("stream-report-json").textContent.includes("histogramChart"))
  const report=async()=>JSON.parse(await phone.textContent("#stream-report-json"))
  const initial=await report()
  assert.equal(initial.histogramChart.plan.id,gallery.examples.find(e=>e.id==="stream").histogram_chart.id)
  assert.equal(initial.histogramChart.activity.storageBytes,928)
  assert.equal(initial.histogramChart.activity.uniformUploadBytes,176)
  assert.equal(initial.activity.readback.automaticBytes,0)
  assert.equal(initial.histogramChart.inspection,null)
  assert.match(await read(),/Bin 8 · 142 of 246 selected · 57.7% · 32 B read/)
  const inspected=await report()
  assert.equal(inspected.histogramChart.inspection.selected,142)
  assert.equal(inspected.activity.readback.explicitInspectionBytes,32)
  assert.equal(inspected.activity.readback.mapsCompleted,1)
  await phone.locator("#fraction-slice").tap()
  assert.equal(await phone.textContent("#fraction-result"),"")
  assert.equal((await report()).histogramChart.inspection,null)
  const mid=await phone.locator("#fraction-chart").boundingBox()
  await phone.locator("#fraction-chart").tap({position:{x:72+(mid.width-90)*.6,y:90}})
  assert.equal(await phone.inputValue("#fraction-bin"),"16")
  assert.match(await read(),/Bin 16 · 0 of /)
  await phone.locator("#fraction-reset").tap()
  await phone.locator("#stream-min").evaluate(el=>{
    el.value="0.60"
    el.dispatchEvent(new Event("input",{bubbles:true}))
  })
  await phone.locator('#stream-status[data-ready="true"]').waitFor()
  const moved=await report()
  assert.ok(moved.histogramChart.activity.revision.range>initial.histogramChart.activity.revision.range)
  assert.equal(moved.histogramChart.inspection,null)
  assert.deepEqual(await phone.evaluate(()=>window.mapped),[32,32])
  await phone.locator("#fraction-close").tap()
  assert.ok(await phone.locator("#fraction-panel").isHidden())
  const removed=await report()
  assert.equal(removed.histogramChart,null)
  assert.equal(moved.storage.liveLogicalBytes-removed.storage.liveLogicalBytes,928+176)
  await phone.close()

  const desktop=await session("studio-spiral")
  const slider=desktop.locator("#fraction-bin")
  assert.equal(await slider.inputValue(),"32")
  await slider.press("ArrowLeft")
  assert.equal(await slider.inputValue(),"31")
  await desktop.locator("#fraction-inspect").press("Enter")
  await desktop.waitForFunction(()=>document.querySelector("#fraction-result").textContent.includes("32 B read"))
  await desktop.locator("#clearBrush").press("Enter")
  assert.equal(await desktop.textContent("#fraction-result"),"")
  await desktop.locator("#fraction-toggle").press("Enter")
  assert.ok(await desktop.locator("#fraction-panel").isHidden())
  await desktop.locator("#fraction-toggle").press("Enter")
  await desktop.locator("#fraction-live").waitFor()
  await desktop.locator('[data-sample="summary"]').click()
  await desktop.locator("#fraction-toggle").waitFor({state:"hidden"})
  assert.ok(await desktop.locator("#fraction-panel").isHidden())
  assert.equal(new URL(desktop.url()).searchParams.get("fraction"),null)
  await desktop.close()

  const cpu=await session("stream",true)
  assert.match(await cpu.textContent("#fraction-note"),/WebGPU.*Canvas/)
  assert.ok(await cpu.locator("#fraction-live").isHidden())
  await cpu.locator("#fraction-example").tap()
  await cpu.waitForFunction(()=>document.getElementById("statusText").textContent.startsWith("Checked brush_fraction"))
  assert.match(await cpu.textContent("#backend"),/Canvas/)
  assert.match(await cpu.textContent("#counts"),/28 marks/)
  assert.equal(await cpu.locator(".fraction-link").evaluate(a=>a.href),link("stream"))
  await cpu.close()
  assert.deepEqual(errors,[])
  console.log("Histogram replay, Float32 slice edges, mobile selection, GPU reports, keyboard controls and Canvas reference passed")
}finally{await browser.close()}
