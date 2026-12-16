import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {fileURLToPath, pathToFileURL} from "node:url"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const root = new URL("../../",import.meta.url)
const directory = process.env.VIZ_STUDY_BUNDLES ?
  pathToFileURL(resolve(process.env.VIZ_STUDY_BUNDLES)+"/") : new URL("target/viz/",root)
const bundle = study => new URL("viz-lang-"+study+".html",directory)
const hosted = study => "https://viz.test/project/viz-lang-"+study+".html"
const request = (address,state,hash="") => address+"?"+new URLSearchParams({view:JSON.stringify(state)})+hash
const duplicated = (address,key,value) => {
  const url=new URL(address)
  const existing=url.searchParams.get("view")
  url.searchParams.set("view","{"+JSON.stringify(key)+":"+JSON.stringify(value)+","+existing.slice(1))
  return url.href
}
const linkedState = address => JSON.parse(new URL(address,"https://viz.test/project/").searchParams.get("view"))
const desktopGPU = process.env.VIZ_STUDY_GPU==="1"
const browser = await launchChrome()
const errors = []

async function pageFor(mobile=false) {
  const page = await browser.newPage({viewport:mobile?{width:390,height:844}:{width:1280,height:900},
    hasTouch:mobile,isMobile:mobile,acceptDownloads:true})
  page.setDefaultTimeout(20_000)
  page.on("pageerror",error=>errors.push(error.message))
  if (mobile||!desktopGPU) await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await page.route("https://viz.test/project/**",route=>{
    const name=/\/viz-lang-(Flow|Volume)\.html$/.exec(new URL(route.request().url()).pathname)?.[1]
    return name?route.fulfill({contentType:"text/html",path:fileURLToPath(bundle(name))}):route.abort()
  })
  return page
}
const find=(page,id)=>page.locator("#"+id)
const volume=(page,backend)=>find(page,"volumeStage").and(page.locator(`[data-ready="true"][data-backend="${backend}"]`)).waitFor()
const flow=(page,backend)=>find(page,"flowStage").and(page.locator(`[data-ready="true"][data-backend="${backend}"]`)).waitFor()
const volumeReport=page=>page.evaluate(()=>vizVolume.receipt())
const flowReport=page=>page.evaluate(()=>vizFlow.receipt())
const fit=async page=>assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
const setting=async(page,id,value)=>find(page,id).evaluate((input,value)=>{
  input.value=String(value)
  input.dispatchEvent(new Event("input",{bubbles:true}))
  input.dispatchEvent(new Event("change",{bubbles:true}))
},value)
const desktopVolume=desktopGPU?"webgpu":"canvas"
const desktopFlow=desktopGPU?"webgpu":"canvas2d"

try{
  const desktop=await pageFor()
  await desktop.goto(hosted("Volume")+"#strata")
  await volume(desktop,desktopVolume)
  if(desktopGPU){
    const adapter=await webGpuAdapter(desktop)
    assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
    console.log("Study desktop WebGPU adapter",adapter)
    await find(desktop,"volumeCanvas").press("ArrowRight")
    await find(desktop,"volumeZoomIn").press("Enter")
  }
  await find(desktop,"volumeAxis").selectOption("0")
  await setting(desktop,"volumeSlice",3)
  await setting(desktop,"volumeThreshold",575)
  await setting(desktop,"volumeOpacity",35)
  await find(desktop,desktopGPU?"volumeSliceCanvas":"volumeFallback").press("ArrowRight")
  if(desktopGPU)await find(desktop,"volumeClip").check()
  await volume(desktop,desktopVolume)
  const initialVolume=await volumeReport(desktop)
  await find(desktop,"volumeShare").press("Enter")
  const volumeLink=await find(desktop,"volumeViewAddress").inputValue()
  const view=linkedState(volumeLink)
  assert.deepEqual(view.voxel,initialVolume.request.inspect)
  assert.equal(view.axis,0)
  assert.equal(view.threshold,575)
  assert.equal(view.opacity,35)
  assert.equal(view.clip,desktopGPU)
  await desktop.goto(volumeLink)
  await volume(desktop,desktopVolume)
  assert.deepEqual((await volumeReport(desktop)).request,initialVolume.request)
  assert.equal((await volumeReport(desktop)).observed.automatic_readback_bytes,0)
  await fit(desktop)

  await desktop.goto(hosted("Flow")+"#cell")
  await flow(desktop,desktopFlow)
  await setting(desktop,"flowPhase",1.75)
  await find(desktop,"flowOverlay").press("ArrowRight")
  await find(desktop,"flowOverlay").press("Enter")
  await desktop.waitForFunction(()=>vizFlow.snapshot.phase===1.75&&vizFlow.snapshot.tick===0&&!!vizFlow.snapshot.target)
  await find(desktop,"flowStep").press("Enter")
  await desktop.waitForFunction(()=>vizFlow.snapshot.tick===1&&!!vizFlow.receipt())
  await setting(desktop,"flowSeed",177)
  const firstFlow=await flowReport(desktop)
  assert.equal(firstFlow.replay.seed,176)
  assert.equal(firstFlow.replay.steps,1)
  assert.match(firstFlow.replay.seed_sha256,/^[a-f0-9]{64}$/)
  assert.equal(firstFlow.request.expected_seed_sha256,firstFlow.replay.seed_sha256)
  assert.deepEqual(firstFlow.request.seed,{kind:"cluster",count:1152,center:firstFlow.replay.release})
  assert.equal(firstFlow.request.selected_seed,176)
  if(process.env.VIZ_STUDY_CLI){
    const cli=process.env.VIZ_STUDY_CLI
    const command=["flow-plan",fileURLToPath(new URL("viz/examples/flow.viz",root)),...firstFlow.components,"-"]
    const {stdout,stderr,status}=spawnSync(cli,command,{input:JSON.stringify(firstFlow.request),encoding:"utf8"})
    assert.equal(status,0,stderr)
    const plan=JSON.parse(stdout)
    assert.equal(plan.field.id,firstFlow.replay.id)
    assert.equal(plan.seed.sha256,firstFlow.replay.seed_sha256)
    assert.deepEqual(plan.selected.seed,firstFlow.reference.seed)
    assert.ok(plan.selected.reference.position.every((value,i)=>Math.abs(value-firstFlow.reference.point[i])<2e-12))
    const bad=spawnSync(cli,command,{input:JSON.stringify({...firstFlow.request,expected_seed_sha256:"0".repeat(64)}),encoding:"utf8"})
    assert.notEqual(bad.status,0)
    assert.equal(JSON.parse(bad.stderr).code,"E_FLOW_SEED_STALE")
  }
  assert.deepEqual(firstFlow.replay.release,[.47500000000000003,.55])
  const download=desktop.waitForEvent("download")
  await find(desktop,"flowExport").press("Enter")
  assert.deepEqual(JSON.parse(readFileSync(await (await download).path(),"utf8")),firstFlow)
  await find(desktop,"flowShare").press("Enter")
  const flowLink=await find(desktop,"flowReplayAddress").inputValue()
  assert.deepEqual(linkedState(flowLink),firstFlow.replay)
  await desktop.goto(flowLink)
  await flow(desktop,desktopFlow)
  const secondFlow=await flowReport(desktop)
  assert.deepEqual(secondFlow.replay,firstFlow.replay)
  assert.deepEqual(secondFlow.reference,firstFlow.reference)
  assert.equal(secondFlow.observed.automatic_readback_bytes,0)
  assert.equal(await desktop.evaluate(()=>vizFlow.snapshot.playing),false)
  await desktop.close()

  const phone=await pageFor(true)
  await phone.goto(volumeLink)
  await volume(phone,"canvas")
  assert.deepEqual((await volumeReport(phone)).request.inspect,view.voxel)
  assert.ok(await find(phone,"volumeClip").isHidden())
  await find(phone,"volumeShare").tap()
  assert.deepEqual(linkedState(await find(phone,"volumeViewAddress").inputValue()),view)
  await fit(phone)
  const badViews=[
    request(hosted("Volume"),{...view,grid:"changed"},"#strata"),
    request(hosted("Volume"),{...view,voxel:[999,0,0]},"#strata"),
    volumeLink.replace("#strata","&view=duplicate#strata"),
    duplicated(volumeLink,"axis",9),
  ]
  for(const address of badViews){
    await phone.goto(address)
    await volume(phone,"canvas")
    assert.equal(new URL(phone.url()).searchParams.has("view"),false)
    assert.match(await phone.textContent("#volumeStatus"),/invalid|single view/)
    assert.equal(await find(phone,"volumeThreshold").inputValue(),"300")
  }
  const local=JSON.parse(readFileSync(new URL("viz/examples/volume/strata.json",root),"utf8"))
  local.title="Private shelf"
  await phone.goto(volumeLink)
  await volume(phone,"canvas")
  await find(phone,"volumeFile").setInputFiles({
    name:"private-shelf.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(local)),
  })
  await phone.waitForFunction(()=>location.hash==="#local"&&document.getElementById("volumeTitle").textContent==="Private shelf")
  await volume(phone,"canvas")
  assert.equal(new URL(phone.url()).search,"")
  assert.equal(await find(phone,"volumeShare").isDisabled(),true)
  assert.equal(await find(phone,"volumeViewAddress").inputValue(),"")
  await phone.goto(request(hosted("Volume"),view,"#local"))
  await find(phone,"volumeApp").and(phone.locator('[data-needs-file="true"]')).waitFor()
  assert.equal(new URL(phone.url()).search,"")
  assert.equal(await find(phone,"volumeShare").isDisabled(),true)

  await phone.goto(flowLink)
  await flow(phone,"canvas2d")
  assert.deepEqual((await flowReport(phone)).reference,firstFlow.reference)
  assert.match(await phone.textContent("#flowSeedContext"),/outside the 96 rendered seeds/)
  await find(phone,"flowShare").tap()
  assert.deepEqual(linkedState(await find(phone,"flowReplayAddress").inputValue()),firstFlow.replay)
  await fit(phone)
  for(const address of [
    request(hosted("Flow"),{...firstFlow.replay,id:"changed"},"#cell"),
    request(hosted("Flow"),{...firstFlow.replay,release:[-1,0]},"#cell"),
    request(hosted("Flow"),{...firstFlow.replay,seed_sha256:"0".repeat(64)},"#cell"),
    flowLink.replace("#cell","&view=duplicate#cell"),
    duplicated(flowLink,"phase",99),
  ]){
    await phone.goto(address)
    await flow(phone,"canvas2d")
    assert.equal(new URL(phone.url()).searchParams.has("view"),false)
    assert.match(await phone.textContent("#flowStatus"),/invalid|single view|seed fingerprint differs/)
    assert.equal((await flowReport(phone)).replay.phase,0)
  }
  const networks=[]
  phone.on("request",r=>{if(/^https?:/.test(r.url()))networks.push(r.url())})
  await phone.goto(request(bundle("Flow").href,firstFlow.replay,"#cell"))
  await flow(phone,"canvas2d")
  await find(phone,"flowShare").tap()
  assert.match(await find(phone,"flowReplayAddress").inputValue(),/^\.\/viz-lang-Flow\.html\?/)
  await phone.goto(request(bundle("Volume").href,view,"#strata"))
  await volume(phone,"canvas")
  await find(phone,"volumeShare").tap()
  assert.match(await find(phone,"volumeViewAddress").inputValue(),/^\.\/viz-lang-Volume\.html\?/)
  assert.deepEqual(networks,[])
  assert.deepEqual(errors,[])
  console.log("Flow and Volume replay passed on desktop, touch and offline")
}finally{await browser.close()}
