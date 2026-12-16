import assert from "node:assert/strict"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"
import {tideFixtureId,tideIntervalFormat} from "../web/tide-interval.js"

const bundles=resolve(process.env.VIZ_TIDE_BUNDLES??"target/viz")
const base=pathToFileURL(resolve(bundles,"viz-lang-Studio.html")).href
const url=(interval,hash="tide_watch")=>base+"?"+new URLSearchParams({interval})+"#"+hash
const gaps=[[25_200,26_100],[55_800,57_600]]
const state=page=>JSON.parse(new URL(page.url()).searchParams.get("interval"))
const hasRoute=page=>new URL(page.url()).searchParams.has("interval")
const read=async page=>{
  await page.locator("#tideLinks").waitFor()
  await page.locator("#tideInterval").waitFor()
}
const assertPublic=(page,expected)=>{
  assert.deepEqual(state(page),{format:tideIntervalFormat,data:tideFixtureId,gaps,interval:expected})
  assert.equal(new URL(page.url()).hash,"#tide_watch")
}
const displayReady=page=>page.waitForFunction(()=>
  document.getElementById("statusText")?.textContent.startsWith("Checked tide_watch ·"))
const fit=async page=>assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1))
const browser=await launchChrome()
const errors=[],network=[]
const open=async mobile=>{
  const page=await browser.newPage({
    viewport:mobile?{width:390,height:844}:{width:1330,height:880},
    isMobile:mobile,hasTouch:mobile,
  })
  page.setDefaultTimeout(22000)
  page.on("pageerror",error=>errors.push(error.message))
  page.on("request",request=>{if(/^https?:/.test(request.url()))network.push(request.url())})
  await page.addInitScript(()=>{
    Object.defineProperty(navigator,"clipboard",{value:{writeText(){throw Error("No clipboard in test")}}})
  })
  return page
}
const morning=[25_199,26_101]
try{
  const desk=await open(false)
  await desk.goto(base+"#tide_watch")
  const adapter=await webGpuAdapter(desk)
  assert.ok(adapter,"The integrated Tide Watch interval test requires WebGPU")
  if(adapter.software)assert.equal(process.env.VIZ_ALLOW_SOFTWARE_GPU,"1")
  await displayReady(desk)
  await desk.locator("#tideMeasure").press("Enter")
  await read(desk)
  assertPublic(desk,morning)
  assert.equal(await desk.evaluate(()=>document.activeElement.id),"tideFrom")
  assert.match(await desk.textContent("#tideReport"),/3 observed samples · 900 missing samples · 1 s observed duration · 902 s elapsed/)
  assert.match(await desk.textContent("#tideFromDetails"),/06:59:59.*row 25,199.*m/)
  assert.match(await desk.textContent("#tideExtrema"),/Original water level .* m .*Original band .* m /)
  assert.match(await desk.textContent("#tideMembership"),/retained on plot.*omitted by sampling/)

  const start=desk.locator("#tideFrom")
  await start.press("ArrowUp")
  await start.press("Enter")
  assertPublic(desk,[25_200,26_101])
  assert.match(await desk.textContent("#tideFromDetails"),/07:00:00.*recording gap/)
  assert.ok(await desk.locator("#tideInspectFrom").isHidden())
  await desk.goBack()
  await read(desk)
  assertPublic(desk,morning)
  assert.equal(await start.inputValue(),"25199")
  await desk.goForward()
  await read(desk)
  assertPublic(desk,[25_200,26_101])

  const linkedBefore=desk.url()
  const report=await desk.textContent("#tideReport")
  const extrema=await desk.textContent("#tideExtrema")
  const original=await desk.locator("#editor").inputValue()
  await desk.locator("#editor").fill(original.replace("minmax(1024)","minmax(256)"))
  await desk.locator("#run").press("Enter")
  // The min/max budget is an upper bound. Coincident extrema use one slot.
  await desk.waitForFunction(()=>{
    const count=document.getElementById("statusText").textContent.match(/ · ([0-9,]+) retained/)
    return count&&Number(count[1].replaceAll(",",""))<=256
  })
  await read(desk)
  assertPublic(desk,[25_200,26_101])
  assert.equal(desk.url(),linkedBefore)
  assert.equal(await desk.textContent("#tideReport"),report)
  assert.equal(await desk.textContent("#tideExtrema"),extrema)

  await desk.locator("#tideCopy").press("Enter")
  const copied=await desk.locator("#tideAddress").inputValue()
  assert.equal(copied,desk.url())
  await desk.locator("#editor").fill(original+"\n// Private note")
  assert.ok(await desk.locator("#tideLinks").isHidden())
  assert.equal(hasRoute(desk),false)
  await desk.evaluate(address=>{
    history.pushState(null,"",address)
    dispatchEvent(new PopStateEvent("popstate"))
  },copied)
  await desk.waitForFunction(()=>!new URL(location.href).searchParams.has("interval"))
  assert.match(await desk.locator("#editor").inputValue(),/Private note/)
  assert.ok(await desk.locator("#tideLinks").isHidden())
  await desk.close()

  const phone=await open(true)
  await phone.goto(copied)
  await read(phone)
  assertPublic(phone,[25_200,26_101])
  await fit(phone)
  const end=phone.locator("#tideTo")
  const rect=await end.boundingBox()
  assert.ok(rect.height>=44)
  await end.tap()
  await end.fill("26099")
  await phone.locator("#tideExtrema").tap()
  assertPublic(phone,[25_200,26_099])
  assert.match(await phone.textContent("#tideReport"),/0 observed samples · 900 missing samples · 0 s observed duration/)
  assert.equal(await phone.textContent("#tideExtrema"),"No observed water levels in this interval.")
  await phone.reload()
  await read(phone)
  assertPublic(phone,[25_200,26_099])
  await phone.locator("#tideClear").tap()
  assert.equal(hasRoute(phone),false)
  assert.ok(await phone.locator("#tideInterval").isHidden())
  await phone.goBack()
  await read(phone)
  assertPublic(phone,[25_200,26_099])

  const payload={format:tideIntervalFormat,data:tideFixtureId,gaps,interval:morning}
  for(const invalid of [
    JSON.stringify({...payload,data:"0".repeat(64)}),
    JSON.stringify({...payload,interval:[morning[1],morning[0]]}),
    JSON.stringify({...payload,gaps:[[25_201,26_100],[55_800,57_600]]}),
    JSON.stringify({...payload,gaps:[[25_200,26_100],[25_300,57_600]]}),
    JSON.stringify({...payload,gaps:[]}),
    JSON.stringify({format:tideIntervalFormat,data:tideFixtureId,interval:morning}),
    JSON.stringify({...payload,private:"hidden draft"}),
  ]){
    await phone.goto(url(invalid))
    await phone.locator("#tideMeasure").waitFor()
    assert.equal(hasRoute(phone),false)
    assert.match(await phone.textContent("#routeNotice"),/tide interval|ordered original observation/i)
  }
  const duplicate=new URL(url(JSON.stringify(payload)))
  duplicate.searchParams.append("interval",JSON.stringify(payload))
  await phone.goto(duplicate.href)
  await phone.locator("#tideMeasure").waitFor()
  assert.equal(hasRoute(phone),false)
  assert.match(await phone.textContent("#routeNotice"),/Expected one tide interval/)
  await phone.goto(url(JSON.stringify(payload),"envelope"))
  await phone.waitForFunction(()=>document.getElementById("statusText")?.textContent.startsWith("Checked envelope ·"))
  assert.equal(hasRoute(phone),false)
  assert.ok(await phone.locator("#tideLinks").isHidden())
  assert.deepEqual(network,[])
  assert.deepEqual(errors,[])
  console.log("Tide Watch WebGPU Studio interval replay, missing endpoints, budget edits, keyboard, touch and privacy passed")
}finally{await browser.close()}
