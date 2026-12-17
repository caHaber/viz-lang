import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {checkFlightScene,sampleFlight} from "./flight-oracle.mjs"
import {flightPose,flightCamera,flightModelCamera,flightFaceNormal} from "../web/instruments-scene.js"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"
import {createRuntime} from "../web/engine.js"

const html=new URL(process.env.VIZ_INSTRUMENTS_BUNDLE||"../../target/viz/viz-lang-Instruments.html",import.meta.url)
const url=process.env.VIZ_INSTRUMENTS_URL||html.href
const fixture=name=>JSON.parse(readFileSync(new URL("../examples/aircraft/"+name+".json",import.meta.url),"utf8"))
const coastalRaw=fixture("coastal"),basinRaw=fixture("basin")
const coastal=checkFlightScene(coastalRaw),basin=checkFlightScene(basinRaw)
assert.equal(coastal.duration,462)
assert.equal(basin.duration,420)
assert.deepEqual(basin.timeline[0].position,[-2600,-4200,820])
assert.deepEqual(sampleFlight(basin,17.5).position,[-1975,-3550,880])
assert.equal(sampleFlight(basin,157.5).wind_from,1.5)
assert.equal(sampleFlight(basin,157.5).vertical,-50/35)
assert.deepEqual(sampleFlight(basin,420).position,[-2600,-4200,850])
assert.throws(()=>checkFlightScene({...basinRaw,frame:{...basinRaw.frame,id:"WGS84"}}),/local ENU or NED/)
assert.throws(()=>checkFlightScene({...basinRaw,units:{...basinRaw.units,time:"ms"}}),/Supported units/)
assert.throws(()=>checkFlightScene({...basinRaw,rows:[basinRaw.rows[0],basinRaw.rows[0]]}),/Time must/)
assert.throws(()=>checkFlightScene({...basinRaw,angles:{...basinRaw.angles,heading:"magnetic"}}),/grid-north/)
assert.throws(()=>checkFlightScene({...basinRaw,lighting:{...basinRaw.lighting,key_enu:[0,0,0]}}),/light direction/)
const near=(a,b)=>assert.ok(a.every((n,i)=>Math.abs(n-b[i])<1e-12))
near(flightPose({heading:0,pitch:0,bank:0})[0],[0,1,0])
near(flightPose({heading:90,pitch:0,bank:0})[0],[1,0,0])
near(flightPose({heading:0,pitch:45,bank:0})[0],[0,Math.SQRT1_2,Math.SQRT1_2])
near(flightPose({heading:0,pitch:0,bank:45})[1],[-Math.SQRT1_2,0,Math.SQRT1_2])
near(flightFaceNormal([[0,0,0],[1,0,0],[0,1,0]]),[0,0,1])
near(flightModelCamera(flightPose({heading:90,pitch:0,bank:0}),flightCamera(0,0))[0],[1,0,0])
const rt=await createRuntime(readFileSync(new URL("../../target/viz/viz.wasm",import.meta.url)))
const mesh=await rt.decodeGltf(readFileSync(new URL("../examples/aircraft/research_aircraft.glb",import.meta.url)))
rt.destroy()
assert.equal(mesh.positions.length,198)
assert.equal(mesh.triangles.length,66)
const geometryKeys=new Set()
const groups=Array.from({length:6},()=>[])
for(const [i,triangle] of mesh.triangles.entries()){
  const points=triangle.map(index=>mesh.positions[index])
  const key=points.map(point=>point.join(",")).sort().join("|")
  assert.ok(!geometryKeys.has(key),"each geometric triangle appears once across all materials")
  geometryKeys.add(key)
  groups[mesh.colors[i]].push(points)
}
assert.deepEqual(groups.map(group=>group.length),[12,10,10,10,12,12])
assert.ok(groups[1].flat().some(point=>point[1]>3.4),"the lagoon material is on the broad main wing")
assert.ok(groups[4].flat().some(point=>point[2]>.47),"the canopy material is on top of the body")
assert.ok(groups[5].flat().every(point=>point[0]>2.3),"the sensor material is on the +X nose")
const browser=await launchChrome()
const errors=[]
async function open({mobile=false,hosted=false,hash=""}={}){
  const page=await browser.newPage({
    viewport:mobile?{width:390,height:844}:{width:1440,height:1000},
    hasTouch:mobile,isMobile:mobile,deviceScaleFactor:1,
  })
  page.on("pageerror",error=>errors.push(error.message))
  page.on("console",m=>{
    if(m.type()==="error"||/GPUValidationError/.test(m.text()))errors.push(m.text())
  })
  const address=hosted?"https://viz.test/repo/viz-lang-Instruments.html":url
  if(hosted)await page.route(address,route=>route.fulfill({contentType:"text/html",body:readFileSync(html)}))
  await page.goto(address+hash)
  try{await page.waitForFunction(()=>document.getElementById("renderer").textContent!=="INITIALIZING")}
  catch(error){if(errors.length)throw Error(errors.join("\n"),{cause:error});throw error}
  assert.equal(await page.textContent("#renderer"),"READY")
  assert.equal(await page.textContent("#backend"),"WebGPU")
  assert.equal(await page.title(),"VIZ-LANG / Flight dynamics lab")
  assert.equal(await page.locator(".instrument").count(),4)
  assert.match(await page.textContent(".status"),/Synthetic research flight/)
  assert.ok(await page.evaluate(()=>document.body.scrollWidth<=innerWidth))
  if(mobile)assert.ok(await page.evaluate(()=>{
    const panel=document.querySelector(".workspace").getBoundingClientRect()
    return [...document.querySelectorAll(".instrument")].every(el=>{
      const card=el.getBoundingClientRect()
      return card.left>=panel.left&&card.right<=panel.right
    })
  }))
  await page.waitForSelector(".workspace[data-ready=true]")
  return page
}
const paint=page=>page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
const shot=async page=>{
  await paint(page)
  return page.locator("#flight").screenshot()
}
const position=locator=>locator.evaluate(el=>[el.offsetLeft,el.offsetTop])
const order=page=>page.locator(".instrument").evaluateAll(elements=>elements.map(el=>el.classList[1]))

try{
  const desktop=await open()
  const adapter=await webGpuAdapter(desktop)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
  const aircraft=await shot(desktop)
  assert.ok(aircraft.length>6000,"WebGPU canvas should contain rendered mesh detail")
  await desktop.locator("#flight").press("ArrowRight")
  const rotated=await shot(desktop)
  assert.notDeepEqual(rotated,aircraft,"the flight canvas must respond to orbit keys")
  const flight=await desktop.locator("#flight").boundingBox()
  await desktop.mouse.move(flight.x+flight.width*.5,flight.y+flight.height*.3)
  await desktop.mouse.down()
  await desktop.mouse.move(flight.x+flight.width*.56,flight.y+flight.height*.32,{steps:6})
  await desktop.mouse.up()
  assert.notDeepEqual(await shot(desktop),rotated,"pointer drag must orbit the aircraft")
  const dial=desktop.locator(".attitude"),handle=dial.locator(".grab")
  const start=await position(dial)
  await handle.press("ArrowRight")
  assert.deepEqual(await position(dial),[start[0]+8,start[1]])
  await handle.dragTo(desktop.locator(".scene-label"))
  assert.notDeepEqual(await position(dial),start)
  const trace=await desktop.locator("#profileScrub").boundingBox()
  await desktop.mouse.click(trace.x+trace.width*.8,trace.y+trace.height*.4)
  const timeline=desktop.locator("#timeline")
  assert.ok(Math.abs(Number(await timeline.inputValue())-800)<=2)
  await timeline.fill("800")
  const height=sampleFlight(coastal,.8*coastal.duration).position[2]/.3048
  assert.equal(await desktop.textContent("#altValue"),Math.round(height).toLocaleString("en-US"))
  const cy=Number(await desktop.locator("#cursorDot").getAttribute("cy"))
  const max=Number((await desktop.textContent("#chartHigh")).replaceAll(",",""))
  const scrub=await desktop.locator("#profileScrub").evaluate(rect=>[rect.y.baseVal.value,rect.height.baseVal.value])
  assert.ok(Math.abs(cy-(scrub[0]+scrub[1]*(1-height/max)))<.001)
  assert.equal(await desktop.textContent("#elapsed"),"06:10")
  assert.equal(await desktop.textContent("#speedFoot"),(await desktop.textContent("#speedRead"))+" KT")
  await timeline.press("Home")
  assert.equal(await timeline.inputValue(),"0")
  assert.match(await timeline.getAttribute("aria-valuetext"),/^00:00 elapsed/)
  await desktop.click("#reset")
  assert.equal(await timeline.inputValue(),"430")
  assert.deepEqual(await position(dial),start)
  await desktop.selectOption("#flightScenario","basin")
  await desktop.waitForSelector('.workspace[data-scene="basin"][data-ready="true"]')
  assert.equal(new URL(desktop.url()).hash,"#basin")
  assert.match(await desktop.textContent("#frameDetails"),/Input N, E, Down in metres/)
  await desktop.locator("#timeline").press("Home")
  assert.equal(await desktop.textContent("#trackPosition"),"-2,600 m E · -4,200 m N")
  assert.equal(await desktop.textContent("#altValue"),"2,690")
  assert.equal(await desktop.textContent("#windFrom"),"320.0°")
  assert.notDeepEqual(await shot(desktop),aircraft)
  const bad={...basinRaw,units:{...basinRaw.units,time:"ms"}}
  const fileBytes=value=>Buffer.from(JSON.stringify(value,null,2)+"\n\n")
  async function upload(value){
    await desktop.locator("#flightFile").setInputFiles({
      name:"flight.json",mimeType:"application/json",buffer:fileBytes(value),
    })
  }
  await upload(bad)
  await desktop.waitForFunction(()=>document.getElementById("flightFileStatus").textContent.includes("Scene rejected"))
  assert.equal(await desktop.textContent("#flightTitle"),"Basin survey")
  const valid={...basinRaw,title:"Imported survey"}
  await upload(valid)
  await desktop.waitForSelector('.workspace[data-scene="local"][data-ready="true"]')
  assert.equal(await desktop.textContent("#flightTitle"),"Imported survey")
  const [download]=await Promise.all([desktop.waitForEvent("download"),desktop.click("#flightExport")])
  const exported=readFileSync(await download.path())
  assert.deepEqual(exported,fileBytes(valid),"preserve the original whitespace for exact replay")
  assert.equal(await desktop.locator("#flightPlanChart").inputValue(),"basin_path")
  await desktop.selectOption("#flightPlanChart","coastal_speed")
  await desktop.locator("#timeline").press("Home")
  await desktop.locator("#timeline").press("ArrowRight")
  const [request]=await Promise.all([desktop.waitForEvent("download"),desktop.locator("#flightPlan").press("Enter")])
  const spec=readFileSync(await request.path(),"utf8")
  const replay=await createRuntime(readFileSync(new URL("../../target/viz/viz.wasm",import.meta.url)))
  try{
    const plan=replay.flightPlan(exported.toString(),spec)
    assert.equal(plan.request.chart,"coastal_speed")
    assert.deepEqual(plan.request.expected_frame,valid.frame)
    assert.equal(plan.request.elapsed,basin.duration*.001)
    assert.equal(plan.request.expected_identity,plan.identity)
    assert.ok((await desktop.textContent("#flightFileStatus")).includes(plan.metadata.identity.raw_sha256))
    assert.throws(()=>replay.flightPlan(JSON.stringify(valid),spec),{code:"E_FLIGHT_STALE"})
    assert.equal(await desktop.locator("#flightStudy").getAttribute("href"),null)
    assert.ok(await desktop.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  }finally{replay.destroy()}
  await desktop.close()

  const missingGpu=await browser.newPage({
    viewport:{width:1440,height:1000},deviceScaleFactor:1,
  })
  missingGpu.on("pageerror",error=>errors.push(error.message))
  missingGpu.on("console",m=>{
    if(m.type()==="error"||/GPUValidationError/.test(m.text()))errors.push(m.text())
  })
  await missingGpu.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await missingGpu.goto(url)
  await missingGpu.waitForFunction(()=>document.getElementById("renderer").textContent!=="INITIALIZING")
  assert.equal(await missingGpu.textContent("#renderer"),"UNAVAILABLE")
  assert.equal(await missingGpu.locator(".workspace").getAttribute("data-ready"),"false")
  const gpuError=missingGpu.locator('[role="alert"][data-webgpu-error]')
  await gpuError.waitFor({state:"visible"})
  assert.ok((await gpuError.textContent()).trim().length>0)
  assert.equal(await missingGpu.locator("#flight").count(),0)
  assert.equal(await missingGpu.locator(".instrument:visible").count(),0)
  assert.equal(await missingGpu.locator("#profile:visible").count(),0)
  assert.ok(await missingGpu.locator("#timeline").isDisabled())
  await missingGpu.close()

  const mobileGpu=await open({mobile:true})
  const gpuStart=await shot(mobileGpu)
  await mobileGpu.getByRole("button",{name:"Zoom in",exact:true}).tap()
  assert.notDeepEqual(await shot(mobileGpu),gpuStart,"mobile WebGPU zoom must redraw")
  await mobileGpu.close()

  const mobile=await open({mobile:true,hosted:true,hash:"#basin"})
  assert.equal(await mobile.getByRole("link",{name:"Gallery"}).getAttribute("href"),"./examples.html")
  assert.equal(await mobile.locator("#placedMesh").getAttribute("href"),"./viz-lang-Atlas.html#placement")
  assert.equal(await mobile.textContent("#flightTitle"),"Basin survey")
  const mobileStart=await shot(mobile)
  assert.ok(mobileStart.length>3500,"WebGPU should show a mesh, not only a clear color")
  const session=await mobile.context().newCDPSession(mobile)
  const box=await mobile.locator("#flight").boundingBox()
  const x=box.x+box.width/2,y=box.y+box.height/2
  const pinch=(type,r)=>session.send("Input.dispatchTouchEvent",{type,touchPoints:r?
    [{x:x-r,y,id:1},{x:x+r,y,id:2}]:[]})
  await pinch("touchStart",28)
  await pinch("touchMove",50)
  await pinch("touchEnd",0)
  assert.notDeepEqual(await shot(mobile),mobileStart,"the WebGPU mesh must respond to a pinch")
  const mobileProfile=mobile.locator("#profile")
  await mobileProfile.scrollIntoViewIfNeeded()
  const graph=await mobile.locator("#profileScrub").boundingBox()
  await mobile.touchscreen.tap(graph.x+graph.width*.68,graph.y+graph.height*.5)
  assert.ok(Math.abs(Number(await mobile.locator("#timeline").inputValue())-680)<=2)
  const readable=await mobileProfile.evaluate(profile=>{
    const label=profile.querySelector("#chartHigh")
    const matrix=label.getScreenCTM()
    return {scaleX:matrix.a,scaleY:matrix.d,color:getComputedStyle(label).fill,
      controlHeight:document.getElementById("timeline").getBoundingClientRect().height}
  })
  assert.ok(Math.abs(readable.scaleX-1)<.01&&Math.abs(readable.scaleY-1)<.01)
  assert.equal(readable.color,"rgb(82, 103, 94)")
  assert.ok(readable.controlHeight>=44)
  if(process.env.VIZ_SCENE_SHOTS)await mobile.locator(".chart").screenshot({
    path:resolve(process.env.VIZ_SCENE_SHOTS,"instruments-phone-profile.png"),
  })
  const mobileHandle=mobile.getByRole("button",{name:"Move attitude instrument"})
  await mobileHandle.press("ArrowRight")
  assert.deepEqual(await order(mobile),["speed","attitude","vertical","wind"])
  await mobileHandle.scrollIntoViewIfNeeded()
  const from=await mobileHandle.boundingBox(),to=await mobile.locator(".speed").boundingBox()
  const touch=(type,point)=>session.send("Input.dispatchTouchEvent",{type,touchPoints:point?[{...point,id:3}]:[]})
  await touch("touchStart",{x:from.x+from.width/2,y:from.y+from.height/2})
  await touch("touchMove",{x:to.x+to.width/2,y:to.y+45})
  await touch("touchEnd")
  assert.deepEqual(await order(mobile),["attitude","speed","vertical","wind"])
  await session.detach()
  await mobile.close()
  assert.deepEqual(errors,[])
  console.log("Instruments WebGPU mesh, missing-WebGPU error, keyboard, pointer and touch controls passed")
}finally{await browser.close()}
