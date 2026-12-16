// A pair of private Studio sessions starts from the same native snapshot.
// Only the explicit native apply call below has publication authority.
import {buildStandalone} from "./build.mjs"
import assert from "node:assert/strict"
import {execFileSync,spawnSync} from "node:child_process"
import {mkdtempSync,readFileSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {launchChrome} from "./chrome.mjs"

const root=new URL("../../",import.meta.url)
process.chdir(fileURLToPath(root))
if(!process.env.VIZ_BIN){
  execFileSync("cargo",["build","--locked","--bin","viz"],{stdio:"inherit"})
  buildStandalone()
}
const dir=mkdtempSync("target/paired-studio-")
const native=(args,patch,code)=>{
  const result=spawnSync(process.env.VIZ_BIN||"target/debug/viz",["--db",dir+"/project.sqlite",...args],
    {input:JSON.stringify(patch),encoding:"utf8"})
  if(code){
    assert.notEqual(result.status,0)
    assert.equal(JSON.parse(result.stderr).code,code,result.stderr)
    return
  }
  assert.equal(result.status,0,result.stderr)
  return JSON.parse(result.stdout)
}
native(["init","examples/statistics/multiview.viz"])
native(["apply","examples/statistics/multiview-requirements.json"])
const base=native(["compare-db","station_shift"])
const packet=value=>({name:"comparison.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(value))})
const browser=await launchChrome()
const errors=[]
const field=(p,chart,name)=>p.locator('#compareFields [data-chart="'+chart+'"] [data-field="'+name+'"]')
const title=(p,chart)=>field(p,chart,"presentation/title")
const preview=async p=>{
  await p.click("#comparePreview")
  assert.match(await p.textContent("#compareReview"),/Preview ready · 24 paired keys/)
}
const exportEdit=async p=>{
  const [download]=await Promise.all([p.waitForEvent("download"),p.click("#compareSavePatch")])
  return readFileSync(await download.path(),"utf8")
}
const load=async(width,hash="")=>{
  const p=await browser.newPage({viewport:{width,height:875},hasTouch:width<700})
  p.on("pageerror",e=>errors.push(e.message))
  await p.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  const pageFile=process.env.VIZ_COMPARISON_BUNDLE
  await p.goto(new URL((pageFile??"target/viz/viz-lang-Studio.html")+hash,root).href)
  await p.waitForFunction(()=>document.querySelector("#statusText")?.textContent.startsWith("Checked summary"))
  return p
}
try{
  const desktop=await load(1280,"#station_shift")
  await desktop.waitForFunction(()=>document.querySelector("#compareCounts")?.textContent.startsWith("24 matched keys"))
  assert.equal(await desktop.inputValue("#compareStudy"),"station_shift")
  assert.ok(await desktop.isDisabled("#compareSharedX"))
  await desktop.click("#compareEditSummary")
  const left=desktop.locator("#compareLeftPlot canvas[role=img]")
  await left.press("Home")
  await left.press("Enter")
  await title(desktop,"morning").fill("Early readings")
  await title(desktop,"afternoon").fill("Late readings")
  await preview(desktop)
  assert.equal(await desktop.textContent("#compareLeftTitle"),"Early readings")
  assert.equal(await desktop.textContent("#compareRightTitle"),"Late readings")
  assert.match(await desktop.textContent("#compareSelectionStatus"),/1 selected key/)
  assert.match(await exportEdit(desktop),/Early readings/)
  await desktop.selectOption("#compareStudy","compare")
  assert.equal(new URL(desktop.url()).hash,"#compare")
  assert.ok(await desktop.isHidden("#compareEditor"))
  assert.ok(await desktop.isEnabled("#compareSharedX"))
  await desktop.selectOption("#compareStudy","station_shift")
  await desktop.click("#compareEditSummary")
  assert.equal(await title(desktop,"afternoon").inputValue(),"Late readings")
  assert.ok(await desktop.isDisabled("#compareSavePatch"))
  await desktop.click("#compareResetFields")
  await desktop.setInputFiles("#compareFile",packet(base))
  await desktop.waitForFunction(()=>document.querySelector("#compareTitle").textContent.includes("revision 2"))
  assert.equal(new URL(desktop.url()).hash,"#compare")
  await desktop.click("#compareEditSummary")
  for(const chart of ["morning","afternoon"])await field(desktop,chart,"presentation/units").fill('"m", "C"')
  await desktop.click("#comparePreview")
  assert.match(await desktop.textContent("#compareReview"),/E_COMPARE_UNIT/)
  assert.ok(await desktop.isDisabled("#compareSavePatch"))
  await desktop.click("#compareResetFields")
  for(const chart of ["morning","afternoon"])await field(desktop,chart,"marks/0/when").fill("distance > 0.0")
  await desktop.click("#comparePreview")
  assert.match(await desktop.textContent("#compareReview"),/E_COMPARE_FIXTURE/)
  assert.ok(await desktop.isDisabled("#compareSavePatch"))
  assert.equal(await desktop.textContent("#compareLeftTitle"),"Morning stations")
  await desktop.click("#compareResetFields")

  const mobile=await load(390)
  await mobile.setInputFiles("#file",packet(base))
  await mobile.waitForFunction(()=>document.querySelector("#compareTitle").textContent.includes("revision 2"))
  await mobile.tap("#compareEditSummary")
  assert.ok(await mobile.locator("#compareDialog").evaluate(e=>e.scrollWidth<=e.clientWidth))
  const lane=async(p,chart,caption,rebase)=>{
    await title(p,chart).fill(caption)
    assert.ok(await p.isDisabled("#compareSavePatch"))
    if(rebase)await p.check("#comparePeer")
    await preview(p)
    const patch=JSON.parse(await exportEdit(p))
    assert.equal(patch.base,base.revision)
    assert.equal(patch.comparison.fixture,base.evidence.fixture)
    assert.deepEqual(patch.comparison.datasets,base.evidence.datasets)
    assert.deepEqual(patch.comparison.before,base.evidence.definitions)
    assert.equal(patch.comparison.allow_peer_rebase,rebase)
    assert.deepEqual(Object.keys(patch.fields),[chart])
    assert.ok(!JSON.stringify(patch).includes('"rows"'))
    return patch
  }
  const morning=await lane(desktop,"morning","Dawn stations",false)
  const conflicting=await lane(mobile,"morning","Other morning",true)
  await mobile.tap("#compareResetFields")
  const strict=await lane(mobile,"afternoon","Midday stations",false)
  const late=await lane(mobile,"afternoon","Midday stations",true)
  // Invalid files must leave the checked preview and input intact.
  for(const corrupt of [
    {...base,checker:"other"},
    {...base,source:base.source.replace("Morning stations","Changed title")},
    {...base,fields:{}},
    {...base,fixture_json:base.fixture_json.replace('"temperature":14','"temperature":12')},
    {...base,revision:0}
  ]){
    await desktop.setInputFiles("#compareFile",packet(corrupt))
    await desktop.locator("#compareError").waitFor()
    assert.equal(await desktop.textContent("#compareLeftTitle"),"Dawn stations")
    assert.ok(await desktop.isEnabled("#compareSavePatch"))
  }
  assert.equal(native(["history"]).length,2)
  const change=native(["preview","-"],morning)
  assert.deepEqual(change.comparison_transition.checked_after,morning.comparison.after)
  assert.equal(native(["apply","-"],morning).committed,3)
  native(["apply","-"],conflicting,"E_STALE")
  native(["apply","-"],strict,"E_STALE")
  assert.equal(native(["history"]).length,3)
  const saved=native(["apply","-"],late)
  assert.equal(saved.committed,4)
  assert.deepEqual(saved.comparison_transition.head_before,morning.comparison.after)
  const both=native(["compare-db","station_shift"])
  assert.deepEqual(both.evidence.definitions,[morning.comparison.after[0],late.comparison.after[1]])
  await desktop.setInputFiles("#compareFile",packet(both))
  await desktop.locator("#compareRevisionReview").waitFor()
  assert.ok(await desktop.isDisabled("#compareAcceptRevision"),"a published change to the edited field blocks transfer")
  await desktop.click("#compareOpenSeparate")
  await desktop.waitForFunction(()=>document.querySelector("#compareTitle").textContent.includes("revision 4"))
  await desktop.click("#compareEditSummary")
  for(const chart of ["morning","afternoon"])
    await field(desktop,chart,"marks/0/y").fill("temperature + 0.25")
  assert.ok(await desktop.isDisabled("#comparePeer"))
  await preview(desktop)
  const patch=JSON.parse(await exportEdit(desktop))
  const pair=native(["apply","-"],patch)
  assert.equal(pair.committed,5)
  assert.deepEqual(pair.comparison_transition.checked_after,patch.comparison.after)
  assert.deepEqual(errors,[])
  console.log("Studio paired preview, typed two-chart export, native rebase and stale rejection passed")
}finally{await browser.close()}
