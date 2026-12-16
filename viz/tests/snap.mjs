import assert from "node:assert/strict"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"
import {pathToFileURL,fileURLToPath} from "node:url"
import {resolve,dirname} from "node:path"

const [page="Plan",w="1440",h="970",mode=""]=process.argv.slice(2)
const repo=resolve(dirname(fileURLToPath(import.meta.url)),"../..")
const browser=await launchChrome()
try{
  const tab=await browser.newPage({viewport:{width:Number(w),height:Number(h)}})
  const errors=[]
  tab.on("pageerror",e=>errors.push(e.message))
  await tab.goto(pathToFileURL(resolve(repo,"target/viz/viz-lang-"+page+".html")).href)
  const adapter=await webGpuAdapter(tab)
  assert.ok(adapter,"A WebGPU adapter is required for this screenshot")
  assert.ok(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1",
    "Set VIZ_ALLOW_SOFTWARE_GPU=1 to capture a software adapter")
  if(["Plan","Studio","Volume"].includes(page)){
    const state=await tab.waitForFunction(()=>{
      const error=document.querySelector("[data-webgpu-error]")
      if(error)return {error:error.textContent}
      const chart=document.querySelector('[data-renderer="WebGPU"],[data-backend="webgpu"][data-ready="true"]')
      return chart?{renderer:"WebGPU"}:false
    },null,{timeout:15_000})
    assert.deepEqual(await state.jsonValue(),{renderer:"WebGPU"})
  }
  await tab.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
  assert.equal(await tab.locator("[data-webgpu-error]").count(),0)
  assert.deepEqual(errors,[])
  console.log(await tab.evaluate(()=>[document.body.scrollWidth,document.body.scrollHeight]),adapter)
  await tab.screenshot({path:resolve("/tmp/viz-lang-"+page+w+".png"),fullPage:mode==="full"})
}finally{await browser.close()}
