import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from "node:fs"
import {join,resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const binary=resolve(process.env.VIZ_BIN??"target/debug/viz")
const wasm=resolve(process.env.VIZ_WASM??"target/viz/viz.wasm")
const source=resolve(process.env.VIZ_TIMELINE_SOURCE??"viz/examples/flight-notes.viz")
const flight=JSON.parse(readFileSync("viz/examples/aircraft/coastal.json","utf8")).rows
const work=mkdtempSync(resolve("target/timeline-export-"))
const html=join(work,"coastal_height.html")
const data=join(work,"height.json")
writeFileSync(data,JSON.stringify(flight.map(row=>[row.t,row.position[2]])))
let browser
try{
  const report=JSON.parse(execFileSync(binary,["web",source,"coastal_height",data,html],{
    env:{PATH:"",HOME:work,VIZ_WASM:wasm},encoding:"utf8",cwd:work,
  }))
  assert.ok(report.id)
  const address=pathToFileURL(html).href
  browser=await launchChrome()
  const issues=[]
  for(const width of [1200,320]){
    const mobile=width<500
    const page=await browser.newPage({viewport:{width,height:800},isMobile:mobile,hasTouch:mobile})
    try{
      page.setDefaultTimeout(20_000)
      page.on("pageerror",error=>issues.push(error.message))
      const network=[]
      page.on("request",request=>{if(/^https?:/.test(request.url()))network.push(request.url())})
      await page.addInitScript(()=>{
        const requestDevice=GPUAdapter.prototype.requestDevice
        GPUAdapter.prototype.requestDevice=async function(...args){
          const device=await requestDevice.apply(this,args)
          window.timelineExportDevice=device
          return device
        }
      })
      await page.goto(address)
      const adapter=await webGpuAdapter(page)
      assert.ok(adapter,"Playback export requires WebGPU")
      if(adapter.software)assert.equal(process.env.VIZ_ALLOW_SOFTWARE_GPU,"1")
      const timeline=page.locator("#exportTimeline")
      const range=page.locator("#exportTimelineTime")
      const canvas=page.locator("#stage canvas[role=img]")
      const pin=page.getByRole("status",{name:"Pinned selection"})
      const action=id=>mobile?page.locator("#"+id).tap():page.locator("#"+id).press("Enter")
      const at=async index=>{
        assert.equal(await range.inputValue(),String(index))
        assert.match(await range.getAttribute("aria-valuetext"),new RegExp("Observation "+(index+1)+" of "+flight.length))
      }
      await timeline.waitFor()
      assert.equal(await page.textContent("#plot-error"),"")
      assert.equal(await range.getAttribute("max"),String(flight.length-1))
      await at(0)
      assert.match(await page.textContent("#exportTimelineStatus"),/Selection clear/)
      assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true)

      await action("exportTimelinePlay")
      await page.waitForFunction(()=>document.querySelector("#exportTimelineTime").valueAsNumber>=1)
      await action("exportTimelinePlay")
      assert.equal(await timeline.getAttribute("data-playing"),"false")
      await action("exportTimelineNext")
      await page.waitForFunction(()=>document.querySelector('#stage [aria-label="Pinned selection"]').textContent.includes("Pinned observation"))
      const start=Number(await range.inputValue())
      await action("exportTimelineReverse")
      await page.waitForFunction(start=>document.querySelector("#exportTimelineTime").valueAsNumber<start,start)
      await range.press("End")
      await at(flight.length-1)
      assert.equal(await timeline.getAttribute("data-playing"),"false")
      assert.ok(await page.locator("#exportTimelineNext").isDisabled())
      await range.press("Home")
      await at(0)

      await canvas.press("ArrowRight")
      await canvas.press("Enter")
      await pin.filter({hasText:"Pinned observation"}).waitFor()
      await action("exportTimelinePlay")
      await canvas.press("Escape")
      assert.match(await pin.textContent(),/cleared/)
      assert.equal(await timeline.getAttribute("data-playing"),"false")
      await range.press("ArrowRight")
      await pin.filter({hasText:"Pinned observation"}).waitFor()
      if(mobile){
        // The same controls must remain reachable using touch on a narrow file export.
        const box=await page.locator("#exportTimelineNext").boundingBox()
        assert.ok(box&&box.height>=44&&box.width>=44)
      }

      await range.press("Home")
      await action("exportTimelinePlay")
      await page.evaluate(()=>{
        Object.defineProperty(document,"hidden",{configurable:true,value:true})
        document.dispatchEvent(new Event("visibilitychange"))
      })
      assert.equal(await timeline.getAttribute("data-playing"),"false")
      assert.deepEqual(network,[])
      await page.evaluate(()=>{delete document.hidden})
      if(!mobile){
        await action("exportTimelinePlay")
        await page.evaluate(()=>window.timelineExportDevice.destroy())
        await page.locator("#stage [data-webgpu-error]").waitFor()
        assert.ok(await timeline.isHidden())
        assert.ok(await page.locator("#save").isDisabled())
      }else{
        await action("exportTimelinePlay")
        await page.evaluate(()=>window.dispatchEvent(new PageTransitionEvent("pagehide")))
        assert.equal(await timeline.getAttribute("data-playing"),"false")
        assert.equal(await page.locator("#stage canvas").count(),0)
      }
    }finally{await page.close()}
  }
  const missing=await browser.newPage()
  try{
    missing.on("pageerror",error=>issues.push(error.message))
    await missing.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
    await missing.goto(address)
    await missing.locator("#stage [data-webgpu-error]").waitFor()
    assert.ok(await missing.locator("#exportTimeline").isHidden())
    assert.ok(await missing.locator("#save").isDisabled())
    assert.equal(await missing.locator("#stage canvas").count(),0)
    assert.match(await missing.locator("#source").textContent(),/animate timeline by elapsed every 1000 ms/)
  }finally{await missing.close()}
  assert.deepEqual(issues,[])
  console.log("Offline checked timeline passed keyboard, phone, reverse, device loss and missing WebGPU")
}finally{
  await browser?.close()
  rmSync(work,{recursive:true,force:true})
}
