// Exercise the checked texture lease and the shader using an independent,
// odd-sized X-fastest field. No test data are taken from the shader output.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"
import {checkVolume,sampleVoxel} from "../web/volume-data.js"

const wasm=resolve(process.env.VIZ_WASM??"target/viz/viz.wasm")
const web=new URL("../web/",import.meta.url)
const browser=await launchChrome()
try{
  const page=await browser.newPage()
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.route("https://column.test/**",route=>{
    const path=new URL(route.request().url()).pathname.slice(1)
    if(!path)return route.fulfill({contentType:"text/html",body:"<!doctype html><canvas width=320 height=180></canvas>"})
    if(path==="viz.wasm")return route.fulfill({contentType:"application/wasm",path:wasm})
    if(["engine.js","volume-column.js","stream.js"].includes(path))
      return route.fulfill({contentType:"text/javascript",body:readFileSync(new URL(path,web))})
    return route.abort()
  })
  await page.goto("https://column.test/")
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter)
  if(adapter.software)assert.equal(process.env.VIZ_ALLOW_SOFTWARE_GPU,"1")
  const report=await page.evaluate(async()=>{
    const {createRuntime}=await import("/engine.js")
    const {createVolumeColumnGpu}=await import("/volume-column.js")
    const runtime=await createRuntime()
    const dimensions=[7,5,3],origin=[1e12,-2,3],spacing=[.00015,.00025,.0005]
    const metadata={format:"viz-volume@1",title:"Odd local grid",provenance:"Synthetic index-coded samples",
      data_kind:"synthetic",frame:"local-cartesian-z-up",order:"x-fastest",sample_type:"float32-le",
      spatial_units:"km",value_units:"K anomaly",dimensions,origin,spacing,
      extent:dimensions.map((n,i)=>[origin[i],origin[i]+(n-1)*spacing[i]])}
    const values=Float32Array.from({length:105},(_,i)=>i===0?-0:i%7+100*Math.floor(i/7)%700+10000*Math.floor(i/35))
    const owner=await runtime.volumeGrid(metadata,values)
    const forged=values.slice()
    forged[4]++
    const reject=async(fn,check)=>{
      try{await fn()}catch(e){if(check.test(e.message))return;throw e}
      throw Error("Expected rejection")
    }
    await reject(()=>runtime.admitVolumeTexture(owner,forged),/differ/)
    const lease=await runtime.admitVolumeTexture(owner,values)
    const other=await runtime.volumeGrid(metadata,forged)
    const otherRecipe=other.column()
    await reject(()=>createVolumeColumnGpu(document.querySelector("canvas"),lease,otherRecipe),/Incompatible/)
    other.destroy()
    const recipe=owner.column()
    await reject(()=>owner.column({source:recipe.source.replace('"km"','"m"'),name:"voxel_profile"}),/exact units/)
    const counters={writes:0,groups:0,submits:0,maps:0,copies:0}
    for(const [proto,name,onCall] of [
      [GPUQueue.prototype,"writeBuffer",(_,offset,data)=>counters.writes+=data.byteLength],
      [GPUQueue.prototype,"submit",()=>counters.submits++],
      [GPUComputePassEncoder.prototype,"dispatchWorkgroups",()=>counters.groups++],
      [GPUBuffer.prototype,"mapAsync",()=>counters.maps++],
      [GPUCommandEncoder.prototype,"copyBufferToBuffer",(_,a,b,c,bytes)=>counters.copies+=bytes],
    ]){
      const original=proto[name]
      proto[name]=function(...args){onCall(...args);return original.apply(this,args)}
    }
    const column=await createVolumeColumnGpu(document.querySelector("canvas"),lease,recipe)
    const from={...counters}
    const first=column.select({axis:0,voxel:[0,0,0]})
    await lease.device.queue.onSubmittedWorkDone()
    const captured={...counters}
    const cursor=column.select({axis:0,voxel:[3,0,0],expected_identity:first.selection.id})
    const afterCursor={...counters}
    await reject(()=>column.select({axis:0,voxel:[3,1,0],expected_identity:first.selection.id}),/identity changed/)
    const initial=await column.inspect({index:0,expected:cursor.revision})
    const pending=column.inspect()
    const orthogonal=column.select({axis:1,voxel:[2,3,0]})
    const stale=await pending
    const across=await column.inspect({expected:orthogonal.revision})
    const expected=Array.from({length:5},(_,i)=>new Uint32Array(values.buffer)[2+7*i])
    const state=column.state()
    owner.destroy()
    await reject(()=>column.select({axis:2,voxel:[0,0,0]}),/released/)
    column.destroy()
    runtime.destroy()
    return {plan:recipe.plan,first,cursor,captured,afterCursor,from,initial,stale,across,expected,state}
  })
  assert.equal(report.plan.automatic_readback_bytes,0)
  assert.equal(report.plan.axis_bytes,60)
  assert.equal(report.initial.words[0],0x80000000)
  assert.equal(report.initial.readback_bytes,8)
  assert.deepEqual(report.across.words,report.expected)
  assert.equal(report.across.readback_bytes,24)
  assert.deepEqual(report.afterCursor,report.captured)
  assert.equal(report.cursor.selection.coordinates[0],1e12+3*.00015)
  assert.equal(report.cursor.selection.id,report.first.selection.id)
  assert.equal(report.captured.groups-report.from.groups,1)
  assert.equal(report.captured.submits-report.from.submits,1)
  assert.equal(report.captured.copies,0)
  assert.equal(report.captured.maps,0)
  assert.equal(report.stale,null)
  assert.equal(report.state.cursor_updates,1)
  assert.equal(report.state.selector_upload_bytes,32)
  const scene=process.env.VIZ_VOLUME_COLUMN_URL??new URL("../../target/viz/viz-lang-Volume.html",import.meta.url).href
  const strata=checkVolume(JSON.parse(readFileSync(new URL("../examples/volume/strata.json",import.meta.url),"utf8")))
  for(const mobile of [true,false]){
    const app=await browser.newPage({viewport:mobile?{width:390,height:844}:{width:1280,height:900},
      deviceScaleFactor:1,isMobile:mobile,hasTouch:mobile})
    app.on("pageerror",error=>errors.push(error.message))
    if(mobile)await app.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
    await app.goto(scene+"#strata")
    await app.locator('#volumeStage[data-ready="true"][data-backend="'+(mobile?"canvas":"webgpu")+'"]').waitFor()
    const toggle=app.getByRole("checkbox",{name:"Profile through this voxel"})
    if(mobile)await toggle.tap()
    else await toggle.check()
    const backend=mobile?"cpu":"webgpu"
    const profile=app.locator('#volumeColumn[data-ready="true"][data-backend="'+backend+'"]')
    await profile.waitFor()
    const current=()=>app.evaluate(()=>vizVolume.receipt())
    const before=await current()
    assert.equal(before.column.renderer,backend)
    assert.match(await profile.textContent(),mobile?/CPU reference/:/original scalar texture/)
    const slider=app.getByRole("slider",{name:"Sample along column"})
    await slider.press("Home")
    await app.waitForFunction(()=>vizVolume.receipt()?.column?.selection.selected_row===0)
    const moved=await current()
    assert.equal(moved.column.selection.id,before.column.selection.id)
    assert.equal(moved.column.selection.axis,2)
    if(!mobile){
      assert.equal(moved.column.observed.passes,before.column.observed.passes)
      assert.equal(moved.observed.webgpu.session.submits,before.observed.webgpu.session.submits)
      assert.equal(moved.column.observed.automatic_readback_bytes,0)
      await app.getByRole("button",{name:"Inspect GPU sample · 8 B"}).click()
      await app.waitForFunction(()=>vizVolume.receipt()?.column?.inspection?.readback_bytes===8)
      const receipt=(await current()).column
      const expected=sampleVoxel(strata,...receipt.selection.voxel)
      assert.deepEqual(receipt.inspection.words,Array.from(new Uint32Array(Float32Array.of(expected).buffer)))
    }else{
      assert.equal(moved.column.observed,null)
      assert.equal(await profile.locator("canvas:visible").count(),1)
      assert.ok(await app.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
    }
    await app.locator("#volumeAxis").selectOption("1")
    await app.waitForFunction(()=>vizVolume.receipt()?.column?.selection.axis===1)
    const changed=await current()
    assert.notEqual(changed.column.selection.id,moved.column.selection.id)
    assert.equal(changed.column.selection.samples,strata.dimensions[1])
    assert.equal(changed.column.selection.spatial_extent[0],strata.origin[1])
    await app.close()
  }
  assert.deepEqual(errors,[])
  console.log("Checked volume column identity, original sample bits and child-only updates passed")
}finally{await browser.close()}
