import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"

import {launchChrome,webGpuAdapter} from "./chrome.mjs"
const input=process.env.VIZ_POLICY_URL
const local=pathToFileURL(resolve("target/viz/viz-lang-Architecture.html")).href
const address=input?(/^(file|https?):/.test(input)?input:pathToFileURL(resolve(input)).href):local
const study=new URL(address)
study.hash="compiler"
const browser=await launchChrome()
const errors=[]
const presets=[
  ["plain",0,"E_CHART",["0 · other","false","false","false","false"]],
  ["interaction",1,"E_GPU_PRECISION",["2 · chart","true","false","false","true"]],
  ["reference",2,"E_GPU_PRECISION",["2 · chart","false","false","false","false"]],
  ["integers",3,"map · i32",["1 · kernel","false","false","false","true"]],
  ["floats",4,"map · f32",["1 · kernel","false","false","false","false"]],
  ["exact",5,"project · i32",["2 · chart","false","false","false","true"]],
  ["approx",6,"project · f32",["2 · chart","false","false","true","false"]],
  ["reduced",7,"reduce · f32",["2 · chart","false","true","true","false"]],
  ["mixed",6,"E_GPU_SUBSET",["2 · chart","false","false","true","false"]],
]
const policy=(page,suffix="")=>page.locator("#architecturePolicy"+suffix)
async function open(options={},unavailable=false){
  const page=await browser.newPage({...options,acceptDownloads:true})
  page.setDefaultTimeout(60_000)
  page.on("pageerror",error=>errors.push(error.message))
  await page.addInitScript(unavailable=>{
    if(unavailable){Object.defineProperty(navigator,"gpu",{value:undefined});return}
    window.policyTraffic={compute:0,maps:0}
    const dispatch=GPUComputePassEncoder.prototype.dispatchWorkgroups
    GPUComputePassEncoder.prototype.dispatchWorkgroups=function(...args){
      policyTraffic.compute++
      return dispatch.apply(this,args)
    }
    const map=GPUBuffer.prototype.mapAsync
    GPUBuffer.prototype.mapAsync=function(...args){
      policyTraffic.maps++
      return map.apply(this,args)
    }
  },unavailable)
  await page.goto(study.href)
  if(!unavailable){
    const adapter=await webGpuAdapter(page)
    assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
    await page.locator('#architectureStudy[data-ready="true"][data-study="architecture"]').waitFor()
    await policy(page).waitFor()
  }
  return page
}
async function download(page,locator){
  const [save]=await Promise.all([page.waitForEvent("download"),locator.click()])
  return {name:save.suggestedFilename(),text:readFileSync(await save.path(),"utf8")}
}

try{
  const wide=await open({viewport:{width:1250,height:920}})
  assert.equal(await policy(wide).getAttribute("open"),null)
  await policy(wide).locator(":scope > summary").press("Enter")
  await policy(wide,"Result").waitFor()
  const traffic=await wide.evaluate(()=>({...policyTraffic}))
  for(const [name,route,eligibility,inputs] of presets){
    await policy(wide,"Preset").selectOption(name)
    assert.equal(await policy(wide,"Route").getAttribute("data-code"),String(route))
    assert.equal(await policy(wide,"Parity").textContent(),"Checked interpreter "+route+" · scalar Wasm "+route)
    assert.ok((await policy(wide,"Eligibility").textContent()).includes(eligibility))
    assert.deepEqual(await policy(wide,"Inputs").locator("dd").allTextContents(),inputs)
    assert.ok(await policy(wide,"Error").isHidden())
    if(name==="integers")assert.match(await policy(wide,"Proof").textContent(),/requires proof for integers/)
  }
  assert.deepEqual(await wide.evaluate(()=>({...policyTraffic})),traffic)
  assert.match(await policy(wide,"Result").textContent(),/No device workload submitted/)
  await policy(wide).locator(".policy-evidence summary").press("Enter")
  assert.match(await policy(wide,"Symbol").textContent(),/^std::compiler::gpu_lowering$/)
  assert.match(await policy(wide,"Id").textContent(),/^[a-f0-9]{64}$/)
  const checked=await download(wide,policy(wide,"Download"))
  assert.equal(checked.name,"gpu_lowering.viz")
  assert.equal(checked.text,await policy(wide,"Source").textContent())
  assert.match(checked.text,/ensures 0 <= result && result <= 7/)
  const sample=await download(wide,policy(wide,"DownloadExample"))
  assert.equal(sample.name,"mixed.viz")
  assert.equal(sample.text.trim(),(await policy(wide,"Example").textContent()).trim())
  await wide.locator('[data-arch="architecture-review"]').press("Enter")
  await policy(wide).waitFor({state:"hidden"})
  await wide.locator('[data-arch="architecture"]').press("Enter")
  await policy(wide).waitFor()
  assert.equal(await policy(wide,"Preset").inputValue(),"mixed")
  await wide.close()

  const phone=await open({viewport:{width:320,height:780},hasTouch:true,isMobile:true})
  await policy(phone).locator(":scope > summary").tap()
  await policy(phone,"Result").waitFor()
  assert.ok(await policy(phone).evaluate(panel=>panel.scrollWidth<=panel.clientWidth+1&&panel.getBoundingClientRect().right<=innerWidth))
  assert.equal(await policy(phone,"Route").getAttribute("data-code"),"7")
  await policy(phone,"Preset").selectOption("interaction")
  assert.equal(await policy(phone,"Route").getAttribute("data-code"),"1")
  await phone.close()

  const unavailable=await open({},true)
  await unavailable.locator("#architecturePlot [data-webgpu-error]").waitFor()
  assert.ok(await policy(unavailable).isHidden())
  assert.equal(await unavailable.locator("#architecturePlot canvas, #architecturePlot svg").count(),0)
  await unavailable.close()
  assert.deepEqual(errors,[])
  console.log("Checked GPU routing, eligibility, interpreter/Wasm parity, download, and phone access passed.")
}finally{await browser.close()}
