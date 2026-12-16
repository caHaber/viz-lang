// Extra cross-target test. Build viz and the Wasm host from the same checkout.
// Requires working native and browser WebGPU. The browser PNG is a deliberate
// export from the canvas. It does not run during ordinary interaction.
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {createHash} from "node:crypto"
import {mkdtempSync,readFileSync,writeFileSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {resolve} from "node:path"
import {createRuntime} from "../web/engine.js"
import {decodeVolume} from "../web/volume-data.js"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const root=new URL("../../",import.meta.url)
const path=name=>fileURLToPath(new URL(name,root))
const viz=resolve(process.env.VIZ_BIN??path("target/debug/viz"))
const dir=mkdtempSync(path("target/volume-parity-"))
const run=(args,request)=>JSON.parse(execFileSync(viz,args,{cwd:root,encoding:"utf8",input:JSON.stringify(request)}))
const wasm=await WebAssembly.compile(readFileSync(path("target/viz/viz.wasm")))
const rt=await createRuntime(wasm)
const shelf="viz/examples/volume/strata.json"
const decoded=decodeVolume(JSON.parse(readFileSync(path(shelf),"utf8")))
const recipes=[]
const baseView={yaw:.55,pitch:.3,zoom:1.85,opacity:.8,threshold:12,clip:null}
try{
  const original=await rt.volumeGrid(decoded.metadata,decoded.values)
  recipes.push(original)
  const a=original.frame([275,129],baseView)
  decoded.values[0]=12
  original.values[0]=1
  assert.throws(()=>original.metadata.spacing[0]=1,TypeError)
  assert.equal(original.values[0],7)
  assert.deepEqual(original.frame([275,129],baseView),a)
  assert.equal(original.takeValues()[0],7)
  assert.equal(original.takeValues(),null)
  assert.deepEqual(original.frame([275,129],baseView),a)
  const changed=await rt.volumeGrid(decoded.metadata,decoded.values)
  assert.notEqual(changed.plan.grid,original.plan.grid)
  changed.destroy();changed.destroy()
  assert.throws(()=>changed.frame([275,129],baseView),{code:"E_VOLUME_HANDLE"})
  for(let i=0;i<31;i++)recipes.push(await rt.volumeGrid(decoded.metadata,decoded.values))
  await assert.rejects(rt.volumeGrid(decoded.metadata,decoded.values),{code:"E_VOLUME_LIMIT"})
  original.destroy()
  const reopened=await rt.volumeGrid(decoded.metadata,decoded.values)
  assert.deepEqual(reopened.plan,changed.plan)
  recipes.push(reopened)
}finally{rt.destroy()}
for(const recipe of recipes)assert.throws(()=>recipe.frame([10,10],baseView),{code:"E_VOLUME_HANDLE"})
assert.throws(()=>rt.thermalVolume(),{code:"E_VOLUME_HANDLE"})

const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:1170,height:860},deviceScaleFactor:1})
  const errors=[]
  page.on("pageerror",e=>errors.push(e.message))
  await page.goto(new URL("target/viz/viz-lang-Volume.html",root).href)
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter,"Browser WebGPU is required for cross-target rendering")
  if(adapter.software)assert.equal(process.env.VIZ_ALLOW_SOFTWARE_GPU,"1")
  const results=[]
  const ready=()=>page.waitForSelector('#volumeStage[data-backend="webgpu"][data-ready="true"]')
  for(const [route,data] of [["plume","plume"],["strata",shelf],["plume-surface","plume"],["strata-surface",shelf]]){
    const surface=route.endsWith("-surface")
    if(surface){
      await page.goto("about:blank")
      await page.goto(new URL("target/viz/viz-lang-Volume.html#"+route,root).href)
    }else if(route==="strata"){
      await page.selectOption("#volumeDataset",route)
      await page.waitForFunction(()=>document.querySelector("#volumeTitle").textContent==="Shelf thermocline")
    }
    await ready()
    for(const clip of [false,true]){
      await page.setChecked("#volumeClip",clip)
      await ready()
      if(surface){
        await page.locator("#volumeInspectSurface").press("Enter")
        await page.waitForFunction(()=>window.vizVolume.receipt()?.observed.surface_inspection)
        await ready()
      }
      const [download]=await Promise.all([page.waitForEvent("download"),page.click("#volumeExport")])
      const receipt=JSON.parse(readFileSync(await download.path(),"utf8"))
      const {request,plan}=receipt
      assert.equal(Boolean(request.view.clip),clip)
      assert.equal(receipt.observed.automatic_readback_bytes,0)
      const name=route+(clip?"-clipped":"")
      const native=dir+"/"+name+".png"
      const web=dir+"/"+name+"-browser.png"
      const canvas=await page.locator("#volumeCanvas").evaluate(el=>el.toDataURL("image/png"))
      assert.ok(canvas.startsWith("data:image/png;base64,"))
      writeFileSync(web,Buffer.from(canvas.split(",")[1],"base64"))
      const report=run(["volume",data,"-",native],surface?{...request,inspect_surface:true}:request)
      if(surface){
        assert.equal(request.style,"surface")
        assert.equal(report.surface_inspection.quad_count,receipt.observed.surface_inspection.quads)
        assert.equal(report.transfers.surface_inspection,4)
        assert.equal(receipt.observed.webgpu.session.surface_extractions,1)
      }
      assert.deepEqual(report.plan,plan)
      assert.equal(report.identity,request.expected_identity)
      assert.equal(report.checker,receipt.checker)
      assert.equal(report.field_id,receipt.field_id)
      assert.equal(report.voxel.device_checked,true)
      assert.equal(report.transfers.automatic_readback,0)
      const [w,h]=plan.size
      const profile=surface?"volume-surface-rgba8-v1":"volume-rgba8-v1"
      // The two implementations can differ in trig, texture boundary ties,
      // triangle coverage, rounding, and early termination. Allow 0.5% outliers above 3 levels.
      const comparison=run(["compare-png",native,web,"-"],{
        baseline_sha256:createHash("sha256").update(readFileSync(native)).digest("hex"),
        baseline_profile:profile,candidate_profile:profile,
        channel_tolerance:3,max_different_pixels:Math.floor(w*h*.005)
      })
      const result={name,adapter:report.adapter.name,dimensions:comparison.dimensions,
        different_pixels:comparison.different_pixels,max_channel_delta:comparison.max_channel_delta,
        passed:comparison.passed}
      results.push(result)
      console.log(JSON.stringify(result))
      assert.deepEqual(comparison.dimensions,plan.size)
      assert.ok(comparison.passed,"Inspect both captured frames under "+dir)
    }
  }
  assert.deepEqual(errors,[])
  writeFileSync(dir+"/result.json",JSON.stringify({adapter,results},null,2)+"\n")
  console.log("Native/browser volume exports passed with "+(adapter.architecture||adapter.vendor))
}finally{await browser.close()}
