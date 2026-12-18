// Rendering is a separate capability from checking or computing in Wasm.
// The same fail-closed policy applies to all hosts and offline exports.
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {mkdtempSync,rmSync} from "node:fs"
import {join,resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome} from "./chrome.mjs"

const root=resolve(process.env.VIZ_RENDER_BUNDLES??"target/viz")
const scratch=mkdtempSync("target/require-webgpu-")
const output=resolve(scratch,"plot.html")
const fixtures="bench/fixtures/standalone"
const demos=[
  ["Studio","#plot","#summary"],["Studio","#plot","#braid"],
  ["Stream","#stream-chart-host","?renderer=canvas&density=14,10&line=histogram&compareLine=column,14"],
  ["Atlas",".canvas-wrap"],["Instruments","#flightHost"],["Flow","#flowStage"],
  ["Volume","#volumeApp","#plume-surface"],["Plan","#graph"],
  ["Motion","#motionPlots"],["Buoys","#buoyPlot"],["Gauges","#gaugesPlots"],["Signal","#signalCurve"],["Architecture","#architecturePlot","#ir"],
  ["Export","#stage"],
]
const urlFor=name=>pathToFileURL(name==="Export"?output:join(root,"viz-lang-"+name+".html")).href
const ready={
  Studio:'#plot[data-renderer="WebGPU"]',Stream:'#stream-status[data-ready="true"]',
  Instruments:'.workspace[data-ready="true"]',Flow:'#flowStage[data-ready="true"]',
  Volume:'#volumeStage[data-ready="true"]',Plan:'#graph[data-renderer="WebGPU"]',
  Motion:'#motionStudy[data-ready="true"]',Buoys:'#buoyStudy[data-ready="true"]',Gauges:'#gaugesStudy[data-ready="true"]',Signal:'#signalStudy[data-ready="true"]',
  Architecture:'#architectureStudy[data-ready="true"]',Export:"#save:enabled",
}
const browser=await launchChrome()
const errors=[]
async function pageWith(failure){
  const page=await browser.newPage({viewport:{width:360,height:800},isMobile:true,hasTouch:true})
  page.setDefaultTimeout(30_000)
  page.on("pageerror",e=>errors.push([page.url().split("/").pop(),e.message]))
  await page.addInitScript(mode=>{
    if(mode==="lost"){
      const request=GPUAdapter.prototype.requestDevice
      GPUAdapter.prototype.requestDevice=async function(...args){
        const device=await request.apply(this,args)
        window.deviceForTest=device
        return device
      }
      return
    }
    if(mode==="surface"){
      const get=HTMLCanvasElement.prototype.getContext
      HTMLCanvasElement.prototype.getContext=function(type,...args){
        return type==="webgpu"?null:get.call(this,type,...args)
      }
      return
    }
    const gpu=mode==="missing"?undefined:{async requestAdapter(){
      if(mode==="adapter")return null
      return {async requestDevice(){throw Error("Device refused <b>no device</b>")}}
    }}
    Object.defineProperty(navigator,"gpu",{value:gpu})
  },failure)
  return page
}
async function warning(page,host,name){
  const plot=page.locator(host)
  const alert=plot.locator('[data-webgpu-error][role="alert"]').first()
  await alert.waitFor()
  assert.match(await alert.textContent(),/WebGPU required/,name)
  assert.equal(await alert.locator("b,img,svg,canvas").count(),0,name)
  assert.equal(await plot.locator("canvas,img,svg").count(),0,name)
  assert.ok(await alert.evaluate(e=>e.clientWidth>0&&e.scrollWidth<=e.clientWidth+1),name+" warning overflow")
  if(ready[name])assert.equal(await page.locator(ready[name]).count(),0,name+" remained ready")
  if(name==="Motion"){
    assert.equal(await plot.locator("[data-webgpu-error]").count(),2)
    assert.ok(await page.locator("#motionPlay").isDisabled())
    assert.equal(await page.getAttribute("#motionStudy","data-playing"),"false")
  }
  if(name==="Buoys"){
    assert.ok(await page.locator("#buoySnapshot").isDisabled())
    assert.ok(await page.locator("#buoyGallery").isVisible())
    assert.match(await page.textContent("#buoyCode"),/interact select by station/)
  }
  if(name==="Gauges"){
    await page.locator("#jettyPlot [data-webgpu-error]").waitFor()
    await page.locator("#lagoonPlot [data-webgpu-error]").waitFor()
    assert.ok(await page.locator("#gaugesGallery").isVisible())
    assert.ok(await page.locator("#gaugesAt").isDisabled())
    assert.equal(await page.getAttribute("#gaugesStudy","aria-busy"),"false")
  }
  if(name==="Signal"){
    assert.equal(await page.locator("#signalAligned [data-webgpu-error]").count(),1)
    assert.ok(await page.locator("#signalLag").isDisabled())
    assert.ok(await page.locator("#signalSourceFile").isEnabled())
  }
  if(name==="Plan")assert.ok(await page.locator("#resetCamera").isHidden())
  if(name==="Export"){
    assert.ok(await page.locator("#save").isDisabled())
    assert.match(await page.textContent("#source"),/chart profile/)
  }
}
try{
  execFileSync(process.env.VIZ_BIN??"target/debug/viz",["web",fixtures+".viz","profile",fixtures+".json",output],
    {env:{...process.env,VIZ_WASM:join(root,"viz.wasm")}})
  const missing=await pageWith("missing")
  for(const [name,host,suffix=""] of demos){
    await missing.goto(urlFor(name)+suffix)
    await warning(missing,host,name)
    assert.deepEqual(errors,[],name)
    console.log("No WebGPU · "+name+suffix)
  }
  await missing.close()
  const modes=process.argv.includes("--unavailable-only")?["adapter","device"]:["adapter","device","surface","lost"]
  const exhaustive=process.argv.includes("--exhaustive")
  for(const failure of modes){
    const page=await pageWith(failure)
    try{
      const targets=failure==="lost"||exhaustive?demos:
        demos.filter(([name,,suffix])=>name==="Studio"?suffix==="#summary":
          ["Buoys","Gauges","Architecture","Export"].includes(name))
      for(const [name,host,suffix=""] of targets){
        // A hash change reuses the failed Studio document. Start each loss
        // scenario with a new device and check same-document routing below.
        if(page.url()===urlFor(name)+suffix)await page.reload()
        else await page.goto(urlFor(name)+suffix)
        if(failure==="lost"){
          await page.locator(host+" canvas").first().waitFor()
          await page.waitForFunction(()=>!!window.deviceForTest)
          if(name==="Atlas")await page.waitForFunction(()=>window.vizAtlas?.runtime&&document.getElementById("loading").hidden)
          else await page.locator(ready[name]).waitFor()
          if(name==="Motion")await page.click("#motionPlay")
          await page.evaluate(()=>window.deviceForTest.destroy())
        }
        await warning(page,host,name)
        if(failure==="lost"&&name==="Studio"&&suffix==="#summary"){
          await page.goto(urlFor(name)+"#braid")
          await page.waitForFunction(()=>document.getElementById("statusText").textContent.startsWith("Source checked"))
          await warning(page,host,name)
        }
        assert.deepEqual(errors,[],name+" / "+failure)
        console.log(failure+" · "+name+suffix)
      }
    }finally{await page.close()}
  }
  console.log("WebGPU requirement passed for missing API and",modes.join(", "))
}finally{
  await browser.close()
  rmSync(scratch,{recursive:true,force:true})
}
