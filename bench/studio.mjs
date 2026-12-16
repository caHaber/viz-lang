// Alternate fresh top-level pages in one browser. The local HTML file bundles
// the compiler. These measurements include reading, parsing and loading it.
// Disable WebGPU to isolate the checked summary chart and Canvas 2D path.
import {readFileSync} from "node:fs"
import {createHash} from "node:crypto"
import {pathToFileURL} from "node:url"
import {launchChrome} from "../viz/tests/chrome.mjs"
import assert from "node:assert/strict"

const paths=process.argv.slice(2)
if(!paths.length)paths.push("target/viz/viz-lang-Studio.html")
const samples=Number(process.env.VIZ_STUDIO_RUNS||11)
assert.ok(Number.isInteger(samples)&&samples>=3)
const lanes=paths.map(file=>{
  const bytes=readFileSync(file)
  return {bytes:bytes.length,sha256:createHash("sha256").update(bytes).digest("hex"),timings:[]}
})
const browser=await launchChrome()
const viewport={width:1280,height:860}
try{
  for(let i=-1;i<samples;i++){
    for(let n=0;n<lanes.length;n++){
      const lane=(n+i+1)%lanes.length
      const page=await browser.newPage({viewport,deviceScaleFactor:1})
      const errors=[]
      page.on("pageerror",e=>errors.push(e.message))
      await page.addInitScript(()=>{
        Object.defineProperty(navigator,"gpu",{value:undefined})
        const observe=new MutationObserver(()=>{
          const state=document.getElementById("statusText")?.textContent
          if(!state?.startsWith("Checked summary"))return
          observe.disconnect()
          const checked=performance.now()
          requestAnimationFrame(()=>requestAnimationFrame(()=>window.studioTiming={
            checked_ms:checked,frame_ms:performance.now(),state,
            observed_js_heap:performance.memory?.usedJSHeapSize,
            renderer:document.getElementById("backend").textContent,
            counts:document.getElementById("counts").textContent
          }))
        })
        observe.observe(document,{subtree:true,childList:true,characterData:true})
      })
      await page.goto(pathToFileURL(paths[lane]).href+"#summary")
      await page.waitForFunction(()=>window.studioTiming)
      const timing=await page.evaluate(()=>window.studioTiming)
      assert.deepEqual(errors,[])
      assert.match(timing.state,/150 input rows/)
      assert.match(timing.renderer,/Canvas/)
      assert.match(timing.counts,/3 marks/)
      if(i>=0)lanes[lane].timings.push(timing)
      await page.close()
    }
  }
  function metric(samples){
    const raw=samples.map(x=>+x.toFixed(3))
    const sorted=raw.toSorted((a,b)=>a-b)
    return {p50:sorted[Math.ceil(samples.length*.5)-1],p95:sorted[Math.ceil(samples.length*.95)-1],raw}
  }
  console.log(JSON.stringify({profile:"local-studio-checked-summary-canvas@1",version:browser.version(),viewport,samples,warmup:1,
    note:"Navigation time origin through two requestAnimationFrame callbacks after Checked summary, excluding browser launch. No display scanout measurement.",
    lanes:lanes.map(({bytes,sha256,timings})=>({bytes,sha256,
      checked_ms:metric(timings.map(t=>t.checked_ms)),frame_ms:metric(timings.map(t=>t.frame_ms)),
      heap_estimate_bytes:timings.every(t=>t.observed_js_heap)?metric(timings.map(t=>t.observed_js_heap)):null
    }))},null,2))
}finally{await browser.close()}
