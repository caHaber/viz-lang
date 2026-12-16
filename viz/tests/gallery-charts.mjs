// Capture the checked plots after their live WebGPU draw has completed.
import assert from "node:assert/strict"
import {preview} from "./preview.mjs"
import {readFileSync} from "node:fs"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const root=new URL("../../",import.meta.url)
const gallery=readFileSync(new URL("viz/web/examples.html",root),"utf8")
const examples=Array.from(gallery.matchAll(/class="chart-link" href="\/studio#(\w+)"/g),m=>m[1])
assert.ok(examples.length)
const browser=await launchChrome()
try {
  const page=await browser.newPage({viewport:{width:1280,height:830}})
  page.setDefaultTimeout(120_000)
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.goto(new URL("target/viz/viz-lang-Studio.html",root).href)
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"),
    "Chart previews require WebGPU. Set VIZ_ALLOW_SOFTWARE_GPU=1 for an intentional software-adapter run.")
  await page.waitForFunction(()=>document.querySelector("#statusText").textContent.startsWith("Checked summary"))
  for(const name of examples){
    await page.click('[data-sample="'+name+'"]')
    await page.waitForFunction(n=>document.querySelector("#statusText").textContent.startsWith("Checked "+n+" ·")||
      document.querySelector("#runStatus").classList.contains("error"),name==="normalize"?"terrain":name==="fixture_station"?"station":name.replace(/^std_/,""))
    assert.ok(!(await page.locator("#runStatus").evaluate(el=>el.classList.contains("error"))),name+": "+await page.textContent("#statusText"))
    assert.equal(await page.locator("#plot").getAttribute("data-renderer"),"WebGPU")
    await page.mouse.move(0,0)
    // Some linked studies arrive with the source sample selected. Clear its
    // full-size tooltip so it does not obscure the trace in a small preview.
    await page.locator('#plot canvas[tabindex="0"]').evaluate(plot=>{
      plot.dispatchEvent(new KeyboardEvent("keydown",{key:"Escape",bubbles:true}))
    })
    const png=await page.locator("#plot").screenshot()
    await preview(page,"chart-"+name,png,{width:480,height:300,quality:.88})
  }
  assert.deepEqual(errors,[])
  console.log(examples.length+" checked WebGPU chart previews generated")
}finally{await browser.close()}
