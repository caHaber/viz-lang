// The published standalone lesson uses a real, reproducible Studio snapshot.
import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {mkdtempSync,readFileSync,rmSync} from "node:fs"
import {resolve} from "node:path"
import {fileURLToPath,pathToFileURL} from "node:url"
import {launchChrome} from "./chrome.mjs"

const root=new URL("../../",import.meta.url)
process.chdir(fileURLToPath(root))
const bundle=process.env.VIZ_FIXTURE_LESSON_BUNDLE?
  pathToFileURL(resolve(process.env.VIZ_FIXTURE_LESSON_BUNDLE)+"/"):new URL("target/viz/",root)
const fixture=JSON.parse(readFileSync(new URL("examples/statistics/visual_fixture.json",root)))
const browser=await launchChrome()
const directory=mkdtempSync("target/station-lesson-test-")
try{
  const native=(args,input)=>{
    const result=spawnSync(process.env.VIZ_BIN||"target/debug/viz",
      ["--db",directory+"/lesson.sqlite",...args],{input,encoding:"utf8"})
    assert.equal(result.status,0,result.stderr||String(result.error))
    return JSON.parse(result.stdout)
  }
  const page=await browser.newPage({viewport:{width:390,height:844}})
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await page.goto(new URL("viz-lang-Studio.html#fixture_station",bundle).href)
  const lesson=page.locator("#stationFixtureLesson")
  await lesson.waitFor()
  const row=page.locator('[data-fixture="'+fixture.rule_name+'"]')
  const status=(side,value)=>row.locator(".fixture-"+side+'[data-status="'+value+'"]').waitFor()
  await status("before","passed")
  const details=row.getByText("Expected values",{exact:true})
  await details.click()
  assert.match(await row.textContent(),/"selections"/)
  assert.match(await row.textContent(),/"layout".*"viewport".*960.*560.*"axis_ranges".*"hit_extent".*"css_pixels"/s)
  const nativeOnly=await row.getByText(/Native only/).textContent()
  assert.doesNotMatch(nativeOnly,/axis_ranges/)
  assert.doesNotMatch(nativeOnly,/hit_extent/)
  const button=name=>page.getByRole("button",{name})
  await button("Try a passing title edit").click()
  await button("Preview changes").click()
  await status("after","passed")
  const [download]=await Promise.all([page.waitForEvent("download"),button(/Export patch/).click()])
  const proposal=readFileSync(await download.path(),"utf8")
  const patch=JSON.parse(proposal)
  assert.equal(patch.base,2)
  native(["init","-"],fixture.source)
  native(["apply","-"],JSON.stringify({base:1,mode:"requirements",reason:"Reproduce the fixture lesson",
    visual_rules:{[fixture.rule_name]:fixture.rule}}))
  const checked=native(["preview","-"],proposal)
  assert.equal(checked.committed,null)
  assert.equal(checked.visual_evidence[fixture.rule_name].scope,"finite_fixture")
  await button("Discard").click()

  await button("Try a failing axis range edit").click()
  await button("Preview changes").click()
  await status("after","failed")
  assert.match(await row.textContent(),/E_VISUAL.*axis_range/s)
  assert.ok(await button(/Export patch/).isDisabled())
  await button("Discard").click()

  await button("Try a failing selection edit").click()
  await button("Preview changes").click()
  await status("after","failed")
  assert.match(await row.textContent(),/E_VISUAL.*selection_slots/s)
  assert.ok(await button(/Export patch/).isDisabled())
  assert.equal(native(["history"]).length,2)

  await page.selectOption("#mobileMenu","summary")
  await page.waitForFunction(()=>location.hash==="#summary")
  await page.goBack()
  await lesson.waitFor()
  assert.ok(page.url().endsWith("#fixture_station"))
  assert.match(await page.locator('[data-field="marks/0/y"]').inputValue(),/if sample/)
  await status("after","pending")
  await page.reload()
  await lesson.waitFor()
  assert.equal(await page.locator('[data-field="marks/0/y"]').inputValue(),"mv")
  assert.deepEqual(errors,[])
  console.log("Station fixture lesson route, positive native replay and rejected private selection passed")
}finally{
  await browser.close()
  rmSync(directory,{recursive:true,force:true})
}
