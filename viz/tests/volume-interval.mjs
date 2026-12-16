import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {describeVolumeInterval,parseVolumeView,volumeViewHref} from "../web/studio-volume.js"

const dimensions=[16,12,8]
const grid="d".repeat(64)
const point={format:"viz-volume-view@1",scene:"plume",grid,camera:[.5,.28,1.85],
  threshold:160,opacity:80,clip:false,voxel:[1,2,3],axis:0}
const interval={axis:2,from:[1,2,1],to:[1,2,6]}
const guarded={...point,interval}
const parse=value=>parseVolumeView(JSON.stringify(value),"plume",grid,dimensions)
assert.deepEqual(parse(point),point)
assert.deepEqual(parse(guarded),guarded)
assert.deepEqual(parse({...guarded,style:"surface",contour:.125}).interval,interval)
assert.deepEqual(parse({...guarded,axis:1,voxel:[10,0,2]}).interval,interval)
assert.deepEqual(parse({...guarded,interval:{...interval,to:interval.from}}).interval.to,interval.from)
for(const bad of [
  {...guarded,grid:"a".repeat(64)},{...guarded,scene:"strata"},{...guarded,scene:"local"},
  {...guarded,interval:null},{...guarded,interval:{axis:2,from:interval.from}},
  {...guarded,interval:{...interval,from:interval.to,to:interval.from}},
  {...guarded,interval:{...interval,to:[1,3,6]}},
  {...guarded,interval:{...interval,to:[1,2,8]}},
  {...guarded,interval:{...interval,to:[1,2,3.5]}},
  {...guarded,interval:{...interval,extra:"file path"}},
]) assert.throws(()=>parse(bad),/different checked volume|ordered voxel endpoints/)
const details=describeVolumeInterval(interval,{origin:[-5,1,-10],spacing:[1,2,.5],
  spatial_units:"m",value_units:"K anomaly"},.25,-.25)
assert.equal(details,"Z -9.5 to -7 m · fixed X -4, Y 5 m · 6 samples · 2.5 m apart · 0.25 to -0.25 K anomaly · Δ value -0.5 K anomaly")

if(!process.argv.includes("--unit")){
  const {launchChrome,webGpuAdapter}=await import("./chrome.mjs")
  const {createRuntime}=await import("../web/engine.js")
  const directory=pathToFileURL(resolve(process.env.VIZ_VOLUME_INTERVAL_BUNDLES??
    process.env.VIZ_VOLUME_LINKS_BUNDLES??"target/viz")+"/")
  const local=name=>new URL("viz-lang-"+name+".html",directory).href
  const viewOf=href=>JSON.parse(new URL(href).searchParams.get("view"))
  const link=(page,id)=>page.locator(id).evaluate(a=>a.href)
  const studio=page=>page.locator("#volumeLinks").waitFor()
  const volume=page=>page.locator('#volumeStage[data-ready="true"][data-backend="webgpu"]').waitFor()
  const fit=async page=>assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  const runtime=await createRuntime(readFileSync(new URL("viz.wasm",directory)),{compute:"wasm"})
  const browser=await launchChrome()
  const errors=[],network=[]
  try{
    const desktop=await browser.newPage({viewport:{width:1280,height:900}})
    const phone=await browser.newPage({viewport:{width:390,height:844},isMobile:true,hasTouch:true})
    for(const page of [desktop,phone]){
      page.setDefaultTimeout(18000)
      page.on("pageerror",error=>errors.push(error.message))
      await page.route(/^https?:/,route=>{network.push(route.request().url());return route.abort()})
    }
    await desktop.goto(local("Studio")+"#shelf_profile")
    await studio(desktop)
    assert.ok(!Object.hasOwn(viewOf(await link(desktop,"#toVolume")),"interval"))
    await desktop.locator("#volumeMeasure").press("Enter")
    await desktop.locator("#volumeFrom").press("ArrowRight")
    await desktop.locator("#volumeTo").press("ArrowLeft")
    const checked=viewOf(await link(desktop,"#toVolume"))
    const measured=checked.interval
    const profile=runtime.volumeProfile("strata",measured.axis,measured.from,checked.grid)
    assert.equal(measured.from[measured.axis],1)
    assert.equal(measured.to[measured.axis],profile.rows.length-2)
    assert.deepEqual(measured.from.filter((_,i)=>i!==measured.axis),measured.to.filter((_,i)=>i!==measured.axis))
    const a=profile.rows[1][1],b=profile.rows.at(-2)[1]
    const expected=describeVolumeInterval(measured,profile.metadata,a,b)
    assert.match(expected,/°C/)
    assert.equal(await desktop.textContent("#volumeIntervalReport"),expected)
    assert.deepEqual(viewOf(desktop.url()).interval,measured)
    await desktop.locator("#toVolume").press("Enter")
    await volume(desktop)
    const adapter=await webGpuAdapter(desktop)
    assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
    assert.equal(await desktop.textContent("#volumeIntervalCaption"),expected)
    const alternate=(measured.axis+1)%3
    await desktop.locator("#volumeAxis").selectOption(String(alternate))
    const switched=viewOf(await link(desktop,"#volumeStudioProfile"))
    assert.equal(switched.axis,alternate)
    assert.deepEqual(switched.interval,measured)
    assert.deepEqual(viewOf(desktop.url()).interval,measured)
    await desktop.locator("#volumeStudioProfile").press("Enter")
    await studio(desktop)
    assert.equal(await desktop.locator("#volumeIntervalBounds").isVisible(),false)
    assert.equal(await desktop.textContent("#volumeIntervalReport"),expected)
    await desktop.goBack()
    await volume(desktop)
    assert.deepEqual(viewOf(await link(desktop,"#volumeStudioProfile")).interval,measured)
    await desktop.goForward()
    await studio(desktop)
    await desktop.locator("#volumeIntervalRestore").press("Enter")
    await studio(desktop)
    assert.equal(await desktop.locator("#volumeFrom").inputValue(),"1")
    assert.deepEqual(viewOf(await link(desktop,"#toVolume")).interval,measured)
    await desktop.locator("#volumeFrom").press("End")
    const collapsed=viewOf(await link(desktop,"#toVolume")).interval
    assert.deepEqual(collapsed.from,collapsed.to)

    await phone.goto(local("Studio")+"#plume_profile")
    await studio(phone)
    await phone.locator("#volumeMeasure").tap()
    const slider=phone.locator("#volumeFrom")
    const box=await slider.boundingBox()
    assert.ok(box.height>=44)
    await slider.tap({position:{x:box.width*.25,y:box.height*.5}})
    const mobileState=viewOf(await link(phone,"#toVolume"))
    assert.ok(mobileState.interval.from[mobileState.axis]>0)
    await fit(phone)
    await phone.locator("#toVolume").tap()
    await volume(phone)
    assert.match(await phone.textContent("#volumeIntervalCaption"),/K anomaly/)
    await fit(phone)
    await phone.locator("#volumeStudioProfile").tap()
    await studio(phone)
    assert.deepEqual(viewOf(await link(phone,"#toVolume")).interval,mobileState.interval)
    const source=await phone.locator("#editor").inputValue()
    await phone.locator("#editor").fill(source+"\n// Private local draft")
    assert.equal(await phone.locator("#volumeLinks").isVisible(),false)
    assert.equal(await phone.locator("#toVolume").getAttribute("href"),null)
    assert.equal(new URL(phone.url()).searchParams.has("view"),false)

    const missing={axis:measured.axis,from:measured.from}
    const reversed={...measured,from:measured.to,to:measured.from}
    for(const bad of [{...checked,grid:"0".repeat(64)},{...checked,interval:missing},{...checked,interval:reversed}]){
      await phone.goto(volumeViewHref(local("Studio"),bad,"shelf_profile"))
      await studio(phone)
      assert.match(await phone.textContent("#routeNotice"),/default checked profile/)
      assert.ok(!Object.hasOwn(viewOf(await link(phone,"#toVolume")),"interval"))
      await phone.goto(volumeViewHref(local("Volume"),bad,"strata"))
      await volume(phone)
      assert.equal(await phone.locator("#volumeInterval").isVisible(),false)
      assert.ok(!Object.hasOwn(viewOf(await link(phone,"#volumeStudioProfile")),"interval"))
    }
    await phone.goto(volumeViewHref(local("Volume"),mobileState,"plume"))
    await volume(phone)
    await phone.locator("#volumeIntervalClear").tap()
    assert.ok(!Object.hasOwn(viewOf(await link(phone,"#volumeStudioProfile")),"interval"))
    assert.equal(await phone.locator("#volumeInterval").isVisible(),false)
    await phone.goto(volumeViewHref(local("Volume"),mobileState,"plume"))
    await volume(phone)
    const localInput=readFileSync(resolve(process.env.VIZ_VOLUME_LOCAL_FIXTURE??"viz/examples/volume/strata.json"))
    await phone.locator("#volumeFile").setInputFiles({name:"local-field.json",mimeType:"application/json",buffer:localInput})
    await phone.waitForFunction(()=>location.hash==="#local")
    assert.equal(await phone.locator("#volumeInterval").isVisible(),false)
    assert.equal(await phone.locator("#volumeStudioProfile").getAttribute("href"),null)
    assert.equal(new URL(phone.url()).searchParams.has("view"),false)
    assert.deepEqual(errors,[])
    assert.deepEqual(network,[])
    console.log("Volume interval keyboard, touch, axis and history replay passed")
  }finally{
    runtime.destroy()
    await browser.close()
  }
}
