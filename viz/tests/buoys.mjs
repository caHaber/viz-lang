import assert from "node:assert/strict"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const input=process.env.VIZ_BUOY_URL
const local=new URL("../../target/viz/viz-lang-Buoys.html",import.meta.url).href
const url=input?(/^(file|https?):/.test(input)?input:pathToFileURL(resolve(input)).href):local
const browser=await launchChrome()
const errors=[]
const ready=page=>page.locator('#buoyStudy[data-ready="true"]').waitFor()
const selected=page=>page.evaluate(()=>vizBuoys.selection)
const action=(page,id)=>page.locator("#buoy"+id)
const north=value=>({series:0,index:value.index,value:value.point,key:{column:"station",kind:"string",value:"N-04"}})

async function open(options={},unavailable=false){
  const page=await browser.newPage(options)
  page.setDefaultTimeout(60_000)
  page.on("pageerror",error=>errors.push(error.message))
  await page.addInitScript(unavailable=>{
    if(unavailable){Object.defineProperty(navigator,"gpu",{value:undefined});return}
    window.buoyMapCalls=0
    const map=GPUBuffer.prototype.mapAsync
    GPUBuffer.prototype.mapAsync=function(...args){buoyMapCalls++;return map.apply(this,args)}
    const request=GPUAdapter.prototype.requestDevice
    GPUAdapter.prototype.requestDevice=async function(...args){
      const device=await request.apply(this,args)
      window.buoyTestDevice=device
      return device
    }
  },unavailable)
  await page.goto(url)
  if(!unavailable){
    const adapter=await webGpuAdapter(page)
    assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
    await ready(page)
  }
  return page
}

try{
  const desktop=await open({viewport:{width:1280,height:880}})
  assert.deepEqual(await selected(desktop),north({index:1,point:[14.6,8.1,0]}))
  assert.match(await action(desktop,"Reading").textContent(),/14.6 °C · 8.1 mg\/L/)
  assert.equal(await action(desktop,"Back").isDisabled(),true)
  const stable=await desktop.evaluate(()=>vizBuoys.point("N-04"))
  await action(desktop,"Next").press("Enter")
  await ready(desktop)
  assert.deepEqual(await selected(desktop),north({index:4,point:[14.6,8.1,0]}))
  assert.deepEqual(await desktop.evaluate(()=>vizBuoys.point("N-04")),stable)
  assert.match(await action(desktop,"Transition").textContent(),/row 2 to 5 with the same reading/)
  assert.equal(await desktop.locator('#buoyRows button[aria-pressed=true]').getAttribute("data-station"),"N-04")
  assert.match(await action(desktop,"Changes").textContent(),/5 stations changed position/)
  await desktop.waitForFunction(()=>!vizBuoys.animating)
  const movement=await desktop.evaluate(()=>{
    const previous=vizBuoys.motionPoint("N-04").target
    document.querySelector("#buoyNext").click()
    return {motion:vizBuoys.motion,selection:vizBuoys.selection,previous,north:vizBuoys.motionPoint("N-04")}
  })
  assert.equal(movement.motion.updating,true)
  assert.deepEqual(movement.north.origin,movement.previous)
  assert.notDeepEqual(movement.north.origin,movement.north.target)
  assert.deepEqual(movement.selection,north({index:4,point:[17.1,8.7,0]}))
  await ready(desktop)
  assert.ok(await desktop.locator('#buoyRows button[data-station="H-06"]').isDisabled())
  assert.equal(await desktop.evaluate(()=>vizBuoys.motionPoint("H-06")),null)
  assert.match(await action(desktop,"Changes").textContent(),/Missing reading: Harbor Outer/)
  await desktop.emulateMedia({reducedMotion:"reduce"})
  await desktop.waitForFunction(()=>vizBuoys.animating===false&&document.querySelector("#buoyMotion").disabled)
  assert.deepEqual(await selected(desktop),movement.selection)
  const snapped=await desktop.evaluate(()=>vizBuoys.motionPoint("N-04"))
  assert.deepEqual(snapped.position,snapped.target)

  // Start a new transition, then interrupt it from a displayed in-between
  // point. The returning station with a missing intermediate reading must
  // appear at its measured position rather than travel from its old sample.
  await action(desktop,"Back").press("Enter")
  await ready(desktop)
  assert.deepEqual(await desktop.evaluate(()=>({updating:vizBuoys.motion.updating,pinning:vizBuoys.motion.pinning})),
    {updating:false,pinning:false})
  await desktop.emulateMedia({reducedMotion:"no-preference"})
  await desktop.locator("#buoyMotion:enabled").waitFor()
  const interrupted=await desktop.evaluate(async()=>{
    const next=document.querySelector("#buoyNext")
    next.click()
    const started=vizBuoys.motion.updating
    const first=vizBuoys.motionPoint("B-12")
    let progress=0
    for(let i=0;i<30;i++){
      await new Promise(resolve=>requestAnimationFrame(resolve))
      progress=vizBuoys.motion.progress
      if(progress>.04)break
    }
    const before=vizBuoys.motionPoint("B-12")
    next.click()
    return {started,progress,first,before,after:vizBuoys.motion,continuing:vizBuoys.motionPoint("B-12"),
      entering:vizBuoys.motionPoint("H-06"),absent:vizBuoys.motionPoint("N-04"),selected:vizBuoys.selection}
  })
  assert.equal(interrupted.started,true)
  assert.ok(interrupted.progress>.04&&interrupted.progress<1)
  assert.notDeepEqual(interrupted.before.position,interrupted.first.origin)
  assert.notDeepEqual(interrupted.before.position,interrupted.first.target)
  assert.equal(interrupted.after.updating,true)
  assert.equal(interrupted.after.pinning,false)
  assert.ok(interrupted.continuing.origin.every((value,i)=>Math.abs(value-interrupted.before.position[i])<.01))
  assert.deepEqual(interrupted.entering.origin,interrupted.entering.target)
  assert.equal(interrupted.absent,null)
  assert.equal(interrupted.selected,null)
  await ready(desktop)
  assert.match(await action(desktop,"Changes").textContent(),/New reading: Harbor Outer · Absent: North Jetty/)
  assert.match(await action(desktop,"Transition").textContent(),/North Jetty is absent.*Pin cleared/)
  assert.equal(await action(desktop,"Next").isDisabled(),true)
  await action(desktop,"Back").press("Enter")
  await ready(desktop)
  assert.equal(await selected(desktop),null)

  const plot=action(desktop,"Plot").locator("canvas[tabindex]")
  await plot.press("ArrowRight")
  await plot.press("Enter")
  assert.ok((await selected(desktop))?.key.value)
  await plot.press("Escape")
  assert.equal(await selected(desktop),null)
  await desktop.locator('#buoyRows button[data-station="N-04"]').press("Enter")
  assert.equal((await selected(desktop)).key.value,"N-04")
  const motionToggle=await desktop.evaluate(()=>{
    document.querySelector("#buoyBack").click()
    const active=vizBuoys.motion
    document.querySelector("#buoyMotion").click()
    return {active,finished:vizBuoys.motion}
  })
  assert.equal(motionToggle.active.updating,true)
  assert.equal(motionToggle.finished.updating,false)
  assert.equal(motionToggle.finished.pinning,false)
  assert.equal(await action(desktop,"Motion").getAttribute("aria-pressed"),"false")
  await action(desktop,"Next").press("Enter")
  await ready(desktop)
  assert.equal(await desktop.evaluate(()=>vizBuoys.animating),false)
  assert.equal(await desktop.evaluate(()=>buoyMapCalls),0)
  await desktop.evaluate(()=>buoyTestDevice.destroy())
  await action(desktop,"Plot").locator("[data-webgpu-error]").waitFor()
  assert.equal(await action(desktop,"Study").getAttribute("data-ready"),"false")
  assert.equal(await action(desktop,"Plot").locator("canvas").count(),0)
  assert.ok(await action(desktop,"Next").isDisabled())
  assert.equal(await selected(desktop),null)
  await desktop.close()

  const phone=await open({viewport:{width:390,height:840},isMobile:true,hasTouch:true})
  assert.ok(await phone.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  const phonePlot=action(phone,"Plot")
  await phonePlot.scrollIntoViewIfNeeded()
  await phone.touchscreen.tap(...await phone.evaluate(()=>vizBuoys.point("P-03")))
  assert.equal((await selected(phone)).key.value,"P-03")
  const scrub=action(phone,"Snapshot")
  await scrub.press("End")
  await ready(phone)
  assert.equal((await selected(phone)).key.value,"P-03")
  await phone.locator('#buoyRows button[data-station="H-06"]').tap()
  assert.equal((await selected(phone)).key.value,"H-06")
  await action(phone,"Back").tap()
  await ready(phone)
  assert.equal(await selected(phone),null)
  assert.match(await action(phone,"Transition").textContent(),/Harbor Outer has a missing measurement/)
  assert.match(await action(phone,"Changes").textContent(),/Missing reading: Harbor Outer/)
  assert.equal(await phone.evaluate(()=>buoyMapCalls),0)
  await phone.close()

  const unavailable=await open({},true)
  const error=action(unavailable,"Plot").locator("[data-webgpu-error]")
  await error.waitFor()
  assert.match(await error.textContent(),/WebGPU required/)
  assert.equal(await action(unavailable,"Study").getAttribute("data-ready"),"false")
  assert.equal(await action(unavailable,"Plot").locator("canvas").count(),0)
  assert.ok(await action(unavailable,"Gallery").isVisible())
  assert.match(await action(unavailable,"Code").textContent(),/interact select by station/)
  assert.match(await action(unavailable,"Code").textContent(),/animate update 700 ms smoothstep/)
  await unavailable.close()

  assert.deepEqual(errors,[])
  console.log("Buoy Watch preserved exact keys through reordered and changed observations, and exercised keyboard, touch, motion and device-unavailable states.")
}finally{await browser.close()}
