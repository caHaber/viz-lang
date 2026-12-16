import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {fileURLToPath,pathToFileURL} from "node:url"
import {createRuntime} from "../web/engine.js"
import {flowProfileRequest,flowTrackHref,parseFlowReplay} from "../web/studio-flow.js"
import {launchChrome} from "./chrome.mjs"

const directory=process.env.VIZ_FLOW_LINKS_BUNDLES?
  pathToFileURL(resolve(process.env.VIZ_FLOW_LINKS_BUNDLES)+"/"):new URL("../../target/viz/",import.meta.url)
const file=name=>new URL("viz-lang-"+name+".html",directory)
const site="https://viz.test/project/"
const hosted=name=>site+"viz-lang-"+name+".html"
const runtime=await createRuntime(readFileSync(new URL("viz.wasm",directory)),{compute:"wasm"})
const browser=await launchChrome()
const errors=[]
const flow=page=>page.locator('#flowStage[data-ready="true"][data-backend="canvas2d"]').waitFor()
const studio=async page=>{
  await page.waitForFunction(()=>document.getElementById("statusText").textContent.startsWith("Checked flow_speed · "))
  await page.locator("#flowLinks").waitFor()
}
const snapshot=page=>page.evaluate(()=>vizFlow.snapshot)
const show=(value)=>value.toLocaleString("en-US",{maximumSignificantDigits:6})
const setValue=(locator,value,type="input")=>locator.evaluate((el,[value,type])=>{
  el.value=String(value)
  el.dispatchEvent(new Event(type,{bubbles:true}))
},[value,type])
const packet=(address,param)=>JSON.parse(new URL(address).searchParams.get(param))
const link=(page,selector)=>page.locator(selector).evaluate(element=>element.href)
const fit=async page=>assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))

async function open(mobile=false){
  const page=await browser.newPage({
    viewport:mobile?{width:390,height:844}:{width:1280,height:900},
    isMobile:mobile,hasTouch:mobile,
  })
  page.setDefaultTimeout(25_000)
  page.on("pageerror",error=>errors.push(error.message))
  await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await page.route(site+"viz-lang-*.html*",route=>{
    const pathname=new URL(route.request().url()).pathname
    const page=/viz-lang-(Flow|Studio)\.html$/.exec(pathname)?.[1]
    return page?route.fulfill({contentType:"text/html",path:fileURLToPath(file(page))}):route.abort()
  })
  return page
}

async function rows(page){
  await page.locator("#dataTab").press("Enter")
  const data=JSON.parse(await page.locator("#editor").inputValue())
  await page.locator("#sourceTab").press("Enter")
  return Array.isArray(data)?data:data.rows
}

try{
  const desktop=await open()
  await desktop.goto(hosted("Flow")+"#cell")
  await flow(desktop)
  await setValue(desktop.locator("#flowPhase"),1.75,"change")
  await flow(desktop)
  await desktop.locator("#flowX").fill(".75")
  await desktop.locator("#flowY").fill(".25")
  await desktop.locator("#flowRelease").press("Enter")
  await desktop.waitForFunction(()=>vizFlow.snapshot.tick===0&&vizFlow.snapshot.target?.[0]===.75)
  await flow(desktop)
  await setValue(desktop.locator("#flowSeed"),109)
  assert.match(await desktop.textContent("#flowSeedAnnouncement"),/^Seed 109\. Position .* metres\. Speed .* metres per second\.$/)
  assert.match(await desktop.textContent("#flowSeedContext"),/outside the 96 rendered seeds/)

  await desktop.locator("#flowStep").press("Enter")
  await desktop.waitForFunction(()=>vizFlow.snapshot.tick===1)
  await flow(desktop)
  const stepped=await desktop.textContent("#flowSeedAnnouncement")
  const position=await desktop.textContent("#flowPosition")
  assert.ok(stepped.includes(position))
  await desktop.locator("#flowPlay").press("Enter")
  await desktop.waitForFunction(()=>vizFlow.snapshot.playing&&vizFlow.snapshot.tick>=7)
  assert.equal(await desktop.textContent("#flowSeedAnnouncement"),stepped)
  assert.ok(await desktop.locator("#flowTrack").isDisabled())
  await desktop.locator("#flowPlay").press("Enter")
  await flow(desktop)
  const paused=await snapshot(desktop)
  assert.equal(paused.playing,false)
  await desktop.waitForFunction(()=>document.getElementById("flowSeedAnnouncement").textContent
    .includes(document.getElementById("flowPosition").textContent))
  assert.ok(await desktop.locator("#flowTrack").isEnabled())
  const replay=await desktop.evaluate(()=>vizFlow.receipt().replay)
  await desktop.locator("#flowTrack").press("Enter")
  await studio(desktop)
  assert.equal(new URL(desktop.url()).hash,"#flow_speed")
  const {profile:identity,...forward}=packet(desktop.url(),"track")
  assert.deepEqual(forward,replay)
  assert.match(identity,/^[0-9a-f]{64}$/)
  const profile=runtime.flowProfile(flowProfileRequest(forward,identity))
  assert.equal(profile.identity,identity)
  assert.deepEqual(profile.columns,["elapsed","speed"])
  assert.deepEqual(profile.units,["s","m/s"])
  assert.deepEqual(await rows(desktop),profile.rows)
  assert.equal(await desktop.locator("#flowProfileStep").inputValue(),String(profile.steps))
  assert.match(await desktop.textContent("#flowProfileSeed"),/^Seed 109/)
  await fit(desktop)

  const step=Math.floor(profile.steps/2)
  await setValue(desktop.locator("#flowProfileStep"),step)
  const [elapsed,speed]=profile.rows[step]
  const [x,y]=profile.positions[step]
  assert.equal(await desktop.textContent("#flowProfilePosition"),
    "Elapsed "+show(elapsed)+" s · Position "+show(x)+", "+show(y)+" m · Speed "+show(speed)+" m/s")
  assert.match(await desktop.locator("#flowProfileStep").getAttribute("aria-valuetext"),new RegExp("^Step "+step+" of "))
  const back=await link(desktop,"#toFlow")
  assert.equal(new URL(back).hash,"#cell")
  assert.deepEqual(parseFlowReplay(new URL(back).searchParams.get("view"),"cell",replay.id),{...replay,steps:step})
  await desktop.locator("#toFlow").press("Enter")
  await flow(desktop)
  const restored=await snapshot(desktop)
  assert.equal(restored.tick,step)
  assert.equal(restored.playing,false)
  assert.equal(restored.field,"cell")
  assert.equal(restored.selected,108)
  assert.deepEqual(restored.target,[.75,.25])
  assert.match(await desktop.textContent("#flowStatus"),/Paused replay restored/)
  for(const [i,value] of restored.reference.point.entries())assert.ok(Math.abs(value-profile.positions[step][i])<1e-12)
  await desktop.close()

  const mobile=await open(true)
  const original=flowTrackHref(hosted("Studio"),replay,identity)
  const stale=[
    flowTrackHref(hosted("Studio"),replay,"0".repeat(64)),
    flowTrackHref(hosted("Studio"),{...replay,seed_sha256:"0".repeat(64)},identity),
    original.replace("#flow_speed","&track=extra#flow_speed"),
  ]
  const defaultProfile=runtime.flowProfile({field:"gyre",phase:0,steps:400,seed:{kind:"halton",count:1152},selected_seed:36})
  for(const url of stale){
    await mobile.goto(url)
    await studio(mobile)
    assert.match(await mobile.textContent("#routeNotice"),/default checked profile/)
    assert.equal(new URL(mobile.url()).searchParams.has("track"),false)
    assert.deepEqual(await rows(mobile),defaultProfile.rows)
    assert.match(await mobile.textContent("#flowProfileSeed"),/^Seed 37/)
  }

  await mobile.goto(original)
  await studio(mobile)
  const source=await mobile.locator("#editor").inputValue()
  await mobile.locator("#editor").fill(source+"\n// private speed profile draft")
  assert.ok(await mobile.locator("#flowLinks").isHidden())
  assert.equal(await mobile.locator("#toFlow").getAttribute("href"),null)
  await mobile.evaluate(url=>{
    history.pushState(null,"",url)
    window.dispatchEvent(new PopStateEvent("popstate"))
  },original)
  await mobile.waitForFunction(()=>!new URL(location.href).searchParams.has("track"))
  assert.match(await mobile.locator("#editor").inputValue(),/private speed profile draft/)
  assert.ok(await mobile.locator("#flowLinks").isHidden())

  const network=[]
  mobile.on("request",request=>{if(/^https?:/.test(request.url()))network.push(request.url())})
  await mobile.goto(flowReplayHrefForFile(replay))
  await flow(mobile)
  await mobile.locator("#flowTrack").tap()
  await studio(mobile)
  assert.equal(new URL(mobile.url()).protocol,"file:")
  await mobile.locator("#toFlow").tap()
  await flow(mobile)
  assert.equal((await snapshot(mobile)).tick,replay.steps)
  assert.equal((await snapshot(mobile)).playing,false)
  assert.deepEqual(network,[])
  await fit(mobile)
  assert.deepEqual(errors,[])
  console.log("Flow checked speed profile, exact reverse replay, stale tracks, private drafts and mobile offline passed")
}finally{
  runtime.destroy()
  await browser.close()
}

function flowReplayHrefForFile(replay){
  return file("Flow").href+"?"+new URLSearchParams({view:JSON.stringify(replay)})+"#cell"
}
