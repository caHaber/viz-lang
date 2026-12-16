// Build Atlas first. Optionally set VIZ_ATLAS_BASELINE_URL to an older
// self-contained Atlas file. Timings include two animation-frame callbacks,
// the map overlay and submitted GPU queue work.
import assert from "node:assert/strict"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const current=process.env.VIZ_ATLAS_URL||new URL("../../target/viz/viz-lang-Atlas.html",import.meta.url).href
const baseline=process.env.VIZ_ATLAS_BASELINE_URL||current
const browser=await launchChrome()

async function measure(url,local){
  const page=await browser.newPage({viewport:{width:1280,height:900},deviceScaleFactor:1})
  try{
    await page.goto(url)
    await page.waitForFunction(()=>window.vizAtlas?.runtime&&document.getElementById("loading").hidden)
    const adapter=await webGpuAdapter(page)
    assert.ok(adapter,"The Atlas benchmark requires a browser WebGPU adapter")
    assert.ok(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1",
      "Set VIZ_ALLOW_SOFTWARE_GPU=1 to measure a software adapter")
    if(local){
      await page.click('[data-body="local"]')
      await page.click("#scene-sample")
      await page.waitForFunction(()=>vizAtlas.scene?.collection.features.length)
    }
    const result=await page.evaluate(async()=>{
      const {runtime,renderer}=vizAtlas
      if(renderer.backend!=="WebGPU")throw Error("Atlas is using "+renderer.backend+" instead of WebGPU")
      const device=await runtime.device()
      const ready=()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))
      const box=document.querySelector("#globe").getBoundingClientRect()
      const camera={center:vizAtlas.map.position(),zoom:vizAtlas.map.zoom,flat:vizAtlas.map.flat}
      const samples=[]
      for(let i=0;i<23;i++){
        const start=performance.now()
        document.getElementById(i%2?"zoom-out":"zoom-in").click()
        await ready()
        await device.queue.onSubmittedWorkDone()
        if(i>=3)samples.push(performance.now()-start)
      }
      const sorted=[...samples].sort((a,b)=>a-b)
      return {dataset:vizAtlas.state.body,indexed_points:Number(document.getElementById("feature-count").textContent),
        markers_at_final_frame:vizAtlas.markers.length,camera_at_start:camera,canvas_css_px:[box.width,box.height],samples_ms:samples,p50_ms:sorted[9],p95_ms:sorted[18]}
    })
    return {adapter,...result}
  }finally{await page.close()}
}

try{
  console.log(JSON.stringify({
    browser:browser.version(),
    architecture:process.arch,
    earth:await measure(baseline,false),
    local:await measure(current,true),
  },null,2))
}finally{await browser.close()}
