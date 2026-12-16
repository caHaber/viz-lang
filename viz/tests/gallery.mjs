import {preview,volumeSurfacePreviews} from "./preview.mjs"
import {readFileSync,writeFileSync} from "node:fs"
import {launchChrome} from "./chrome.mjs"
import assert from "node:assert/strict"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
const browser=await launchChrome()
try{
 const p=await browser.newPage({viewport:{width:1320,height:880}})
 p.setDefaultTimeout(120_000)
 const root=new URL("../../",import.meta.url)
 const path=file=>pathToFileURL(resolve("docs/viz-lang-"+file+".html")).href
 // Keep the full-size figures used by standalone fallbacks and documentation.
 const figures=new Set(["attractor","ridge","spiral","interference","interval","atlas","orbit","moon","launch","flight"])
 const capture=async(name,selector)=>{
   const png=await p.locator(selector).screenshot()
   if(figures.has(name))writeFileSync(resolve("docs/preview/"+name+".png"),png)
   if(name!=="interval")await preview(p,name,png)
   console.log("Captured "+name)
 }
 for(const name of ["linked","latency"]){
   const png=readFileSync(resolve("docs/preview/"+name+".png"))
   await preview(p,name,png,name==="linked"?{width:1120,quality:.94}:{})
 }
 for(const hash of ["","review","population","dependencies","trace","targets","ir"]){
   await p.goto(path("Architecture")+(hash?"#"+hash:""))
   const id="architecture"+(hash?"-"+hash:"")
   await p.waitForSelector('#architectureStudy[data-ready="true"][data-study="'+id+'"]')
   await capture(id,"#architecturePlot")
 }
 await p.goto(path("Motion"))
 await p.waitForSelector('#motionStudy[data-ready="true"]')
 await capture("motion","#motionPlots")
 await p.goto(path("Signal"))
 await p.waitForSelector('#signalStudy[data-ready="true"]')
 await p.waitForSelector("#signalAligned canvas[role=img]")
 await capture("signal","#signalAligned")
 await p.goto(path("Studio")+"#scatter")
 for(const [name,sample] of [["attractor","scatter"],["interval","summary"],["ridge","surface"],["spiral","spiral"],["interference","interference"]]){
   if(sample!=="scatter")await p.click('[data-sample="'+sample+'"]')
   await p.waitForFunction(n=>document.querySelector("#statusText").textContent.startsWith("Checked "+n+" ·"),sample)
   await p.mouse.move(0,0)
   await capture(name,"#plot")
 }
 await p.click("#compare")
 await p.waitForFunction(()=>document.querySelector("#compareCounts").textContent.includes("150 matched keys"))
 const left=p.locator("#compareLeftPlot canvas[role=img]")
 await left.press("Home")
 await left.press("Enter")
 await left.press("ArrowRight")
 await left.press("Space")
 await p.locator("#compareExport").focus()
 await p.mouse.move(0,0)
 await p.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
 await capture("paired","#compareDialog .compare-plots")
 await p.selectOption("#compareStudy","station_shift")
 await p.waitForFunction(()=>document.querySelector("#compareCounts").textContent.includes("24 matched keys"))
 await left.press("Home")
 await left.press("Enter")
 await left.press("ArrowRight")
 await left.press("Space")
 await p.locator("#compareExport").focus()
 await p.mouse.move(0,0)
 await p.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
 await capture("stations","#compareDialog .compare-plots")
 await p.goto(path("Atlas"));await p.waitForFunction(()=>window.vizAtlas?.runtime)
 for(const name of ["atlas","orbit","launch","moon"]){
   if(name!=="atlas")await p.click('[data-body="'+name+'"]')
   await p.mouse.move(0,0)
   await p.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
   await capture(name,".canvas-wrap")
 }
 await p.click('[data-body="local"]')
 await p.click("#scene-sample")
 await p.waitForFunction(()=>window.vizAtlas?.scene?.collection.features.length)
 await p.mouse.move(0,0)
 await p.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
 await capture("pacific",".canvas-wrap")
 await p.goto(path("Atlas")+"#match")
 await p.waitForSelector('#match-panel[data-ready="true"]')
 await p.mouse.move(0,0)
 await p.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
 await capture("dateline",".canvas-wrap")
 await p.goto(path("Atlas")+"#placement")
 await p.waitForFunction(()=>window.vizAtlas?.placement?.drawn>0,null,{timeout:90_000})
 await p.mouse.move(0,0)
 await capture("placement",".canvas-wrap")
 for(const [name,hash] of [["plume",""],["strata","#strata"]]){
   await p.goto("about:blank")
   await p.goto(path("Volume")+hash)
   await p.waitForSelector('#volumeStage[data-backend="webgpu"][data-ready="true"]',{timeout:90_000})
   await p.mouse.move(0,0)
   await capture(name,"#volumeCanvas")
 }
 await volumeSurfacePreviews(p,path("Volume"))
 for(const [name,hash] of [["gyre",""],["cell","#cell"]]){
   await p.goto("about:blank")
   await p.goto(path("Flow")+hash)
   await p.waitForSelector('#flowStage[data-backend="webgpu"][data-ready="true"]',{timeout:90_000})
   await p.waitForFunction(which=>document.querySelector("#flowField").value===which,name)
   await p.mouse.move(0,0)
   await capture(name,"#flowStage")
 }
 await p.goto(path("Stream"))
 await p.waitForSelector('#stream-status[data-mode="gpu"][data-ready="true"]',{timeout:90_000})
 await p.click("#stream-inspect")
 await capture("stream","#stream-plot")
 await p.goto(path("Instruments"));await p.waitForFunction(()=>document.querySelector("#renderer").textContent==="READY")
 await capture("flight","#flight")
 await p.goto("about:blank")
 await p.goto(path("Instruments")+"#basin")
 await p.waitForSelector('.workspace[data-scene="basin"][data-ready="true"]')
 await p.waitForFunction(()=>document.getElementById("backend")?.textContent.includes("WebGPU"))
 await capture("basin",".workspace")
 const address=process.env.VIZ_SERVER
 if(address){
   await p.goto(address+"/examples#compiler")
   await p.waitForFunction(()=>document.getElementById("status").textContent.includes("0.375"))
   await p.evaluate(()=>{for(const img of document.images)img.loading="eager"})
   await p.waitForFunction(()=>[...document.images].every(img=>img.complete))
   assert.ok(await p.evaluate(()=>[...document.images].every(img=>img.naturalWidth>0)))
   assert.ok((await p.textContent("#shader")).includes("@compute"))
   await p.fill("#source","chart wrong(){missing reject;}")
   await p.click("#compile")
   assert.match(await p.textContent("#status"),/E_/)
   assert.ok(await p.isDisabled("#save"))
   await p.setViewportSize({width:390,height:844})
   assert.equal(await p.evaluate(()=>document.body.scrollWidth<=innerWidth),true)
 }
 console.log("Gallery images and available compiler checks passed")
}finally{await browser.close()}
