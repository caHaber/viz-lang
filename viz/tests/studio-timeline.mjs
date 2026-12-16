import assert from "node:assert/strict"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const override=process.env.VIZ_STUDIO_TIMELINE_URL??"target/viz/viz-lang-Studio.html"
const bundle=URL.canParse(override)?override:pathToFileURL(resolve(override)).href
const source=`pub chart tide_log(elapsed: f64, reading: f64) {
    missing gap;
    title "Private chronology";
    axes "Elapsed", "Reading";
    units "s", "m";
    interact select;
    animate timeline by elapsed every 900 ms;
    line(elapsed, reading) as "Observations" when reading >= 0.0;
}
`
const first=[[0,2],[3,-1],[9,4],[18,3],[21,2]]
const second=[[10,8],[12,4],[30,-1],[90,2]]
const packet=(name,content)=>({name,mimeType:"text/plain",buffer:Buffer.from(content)})
const browser=await launchChrome()
const issues=[]
try{
  for(const width of [1280,320]){
    const mobile=width<500
    const page=await browser.newPage({viewport:{width,height:800},isMobile:mobile,hasTouch:mobile})
    try{
      page.setDefaultTimeout(20_000)
      page.on("pageerror",error=>issues.push(error.message))
      await page.addInitScript(()=>{
        const requestDevice=GPUAdapter.prototype.requestDevice
        GPUAdapter.prototype.requestDevice=async function(...args){
          const device=await requestDevice.apply(this,args)
          window.studioTimelineDevice=device
          return device
        }
      })
      await page.goto(new URL("#quartiles",bundle).href)
      const adapter=await webGpuAdapter(page)
      assert.ok(adapter,"Studio timeline tests require WebGPU")
      if(adapter.software)assert.equal(process.env.VIZ_ALLOW_SOFTWARE_GPU,"1")
      await page.locator("#plot[data-renderer]").waitFor()

      const timeline=page.locator("#studioTimeline")
      const range=page.locator("#studioTimelineTime")
      const report=page.locator("#studioTimelineStatus")
      const pin=page.getByRole("status",{name:"Pinned selection"})
      const canvas=page.locator("#plot canvas[role=img]")
      const button=key=>page.locator("#studioTimeline"+key)
      const action=key=>mobile?button(key).tap():button(key).press("Enter")
      const at=async(index,time)=>{
        assert.equal(await timeline.getAttribute("data-frame"),String(index))
        assert.equal(await range.inputValue(),String(index))
        assert.match(await report.textContent(),new RegExp("Elapsed \\(s\\) "+time+"(?: |$)"))
      }
      const openFiles=rows=>page.locator("#file").setInputFiles([
        packet("private-log.viz",source),packet("private-log.json",JSON.stringify(rows)),
      ])
      const checked=async rows=>{
        await openFiles(rows)
        await page.waitForFunction(count=>document.querySelector("#statusText").textContent
          .startsWith("Checked tide_log · "+count+" input rows"),rows.length)
        await timeline.waitFor()
      }
      assert.ok(await timeline.isHidden())
      const url=page.url()
      await checked(first)
      assert.equal(await timeline.getAttribute("data-playing"),"false")
      await at(0,0)
      assert.match(await report.textContent(),/Selection clear/)
      assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true)
      assert.equal(await timeline.evaluate(el=>el.scrollWidth<=el.clientWidth),true)
      assert.match(await page.textContent("#studioTimelineClock"),/900 ms per observation/)
      assert.ok(await button("Previous").isDisabled())

      await action("Next")
      await at(1,3)
      assert.match(await report.textContent(),/Missing observation/)
      assert.doesNotMatch(await pin.textContent(),/Pinned observation/)
      await action("Next")
      await at(2,9)
      assert.match(await pin.textContent(),/Pinned observation/)
      await action("Reverse")
      await page.waitForFunction(()=>document.querySelector("#studioTimeline").dataset.frame==="1")
      await action("Reverse")
      await at(1,3)
      assert.equal(await timeline.getAttribute("data-playing"),"false")
      await range.press("End")
      await at(4,21)
      assert.ok(await button("Next").isDisabled())
      await range.press("Home")
      await at(0,0)
      await action("Play")
      await canvas.press("ArrowRight")
      await canvas.press("Enter")
      assert.equal(await timeline.getAttribute("data-playing"),"false")
      assert.match(await pin.textContent(),/Pinned observation/)
      await canvas.press("Escape")
      assert.match(await report.textContent(),/Selection clear/)
      await range.press("ArrowRight")
      await at(1,3)

      await action("Play")
      await page.evaluate(()=>{
        Object.defineProperty(document,"hidden",{configurable:true,value:true})
        document.dispatchEvent(new Event("visibilitychange"))
      })
      assert.equal(await timeline.getAttribute("data-playing"),"false")
      await page.evaluate(()=>{delete document.hidden})
      await action("Play")
      await checked(second)
      await at(0,10)
      assert.equal(await timeline.getAttribute("data-playing"),"false")
      assert.equal(page.url(),url,"private playback must not change the URL")
      await range.press("End")
      await at(3,90)
      await range.press("ArrowLeft")
      await at(2,30)
      assert.match(await report.textContent(),/Missing observation/)

      if(!mobile){
        await openFiles([[0,2],[0,1],[2,5]])
        await page.waitForFunction(()=>document.querySelector("#runStatus").classList.contains("error"))
        assert.match(await page.textContent("#statusText"),/strict|timeline/i)
        assert.ok(await timeline.isHidden())
        await checked(first)
        await action("Play")
        await page.evaluate(()=>window.studioTimelineDevice.destroy())
        await page.locator("#plot [data-webgpu-error]").waitFor()
        assert.ok(await timeline.isHidden())
      }else{
        const touch=await button("Next").boundingBox()
        assert.ok(touch&&touch.height>=44&&touch.width>=44)
        // Navigate to a built-in chart with no timeline while a private timer is active.
        await action("Play")
        await page.locator("#mobileMenu").selectOption("tide_watch")
        await page.waitForFunction(()=>document.querySelector("#statusText").textContent.startsWith("Checked tide_watch ·"))
        assert.ok(await timeline.isHidden())
        assert.equal(await timeline.getAttribute("data-playing"),"false")
      }
    }finally{await page.close()}
  }
  assert.deepEqual(issues,[])
  console.log("Studio checked timelines passed local inputs, gaps, stale chronologies, keyboard and phone")
}finally{await browser.close()}
