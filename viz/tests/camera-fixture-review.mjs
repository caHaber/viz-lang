// Native camera fixture → shared Wasm guard → private Studio preview.
import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {mkdtempSync,readFileSync,rmSync} from "node:fs"
import {resolve} from "node:path"
import {fileURLToPath,pathToFileURL} from "node:url"
import {createRuntime} from "../web/engine.js"
import {launchChrome} from "./chrome.mjs"

const root=new URL("../../",import.meta.url)
process.chdir(fileURLToPath(root))
const bundle=process.env.VIZ_CAMERA_REVIEW_BUNDLE?
  pathToFileURL(resolve(process.env.VIZ_CAMERA_REVIEW_BUNDLE)+"/"):new URL("target/viz/",root)
const fixture=JSON.parse(readFileSync(new URL("examples/statistics/camera_fixture.json",root)))
const chart=fixture.rule.chart,name=fixture.rule_name
const directory=mkdtempSync("target/studio-camera-fixture-")
const native=(args,input,error)=>{
  const result=spawnSync(process.env.VIZ_BIN||"target/debug/viz",
    ["--db",directory+"/camera.sqlite",...args],{input,encoding:"utf8"})
  if(error){
    assert.notEqual(result.status,0)
    const diagnostic=JSON.parse(result.stderr)
    assert.equal(diagnostic.code,error,result.stderr)
    return diagnostic
  }
  assert.equal(result.status,0,result.stderr||String(result.error))
  return JSON.parse(result.stdout)
}
let runtime,browser
try{
  native(["init","-"],fixture.source)
  native(["apply","-"],JSON.stringify({base:1,mode:"requirements",reason:"Guard named synthetic camera",
    visual_rules:{[name]:fixture.rule}}))
  const packet=native(["studio-db",chart,"-"],JSON.stringify(fixture.rule.rows))
  const reviewRecord=JSON.parse(packet.fixture_review_json)
  assert.equal(reviewRecord.layout_model,"viz-lang:reference-layout-fixture@2")
  assert.deepEqual(reviewRecord.fixtures[0].expected.provenance,fixture.rule.provenance)
  assert.deepEqual(reviewRecord.fixtures[0].expected.layout.camera_hit_extent,fixture.rule.camera_hit_extent)

  runtime=await createRuntime(readFileSync(new URL("viz.wasm",bundle)),{compute:"wasm"})
  const compiler=runtime.compiler
  const review=(source=packet.source,rows=packet.json,expected=packet.fixture_review_json)=>
    compiler.reviewFixtures(source,chart,rows,expected)
  assert.equal(review().fixtures[0].status,"passed")
  const descriptor=compiler.fields(packet.source,chart).find(field=>field.id==="marks/0/x")
  const change="if x == 0.0 { 0.5 } else { x }"
  const fields=[{id:descriptor.id,hash:descriptor.hash,value:change}]
  const candidate=compiler.preview(packet.source,chart,fields)
  const expected=native(["preview","-"],JSON.stringify({base:2,fields:{[chart]:fields}}),"E_VISUAL")
  assert.equal(expected.details.name,"camera_hit_extent")
  assert.deepEqual(review(candidate.source).fixtures[0].diagnostic,expected)
  const changedInput=packet.json.replace("[0,0,0]","[0.25,0.25,0]")
  assert.notEqual(changedInput,packet.json)
  assert.throws(()=>review(packet.source,changedInput),{code:"E_FIXTURE_REVIEW"})
  const wrongFrame=structuredClone(reviewRecord)
  wrongFrame.fixtures[0].expected.layout.camera_hit_extent.frame="css_pixels"
  assert.throws(()=>review(packet.source,packet.json,JSON.stringify(wrongFrame)),{code:"E_FIXTURE_REVIEW"})

  browser=await launchChrome()
  const page=await browser.newPage({viewport:{width:390,height:844}})
  const errors=[]
  page.on("pageerror",e=>errors.push(e.message))
  await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await page.goto(new URL("viz-lang-Studio.html",bundle).href)
  const checked=chart=>page.waitForFunction(chart=>
    document.querySelector("#statusText").textContent.startsWith("Checked "+chart+" ·"),chart)
  await checked("summary")
  await page.setInputFiles("#file",{name:"camera-snapshot.json",mimeType:"application/json",
    buffer:Buffer.from(JSON.stringify(packet))})
  await checked(chart)
  await page.click("#editTab")
  const row=page.locator('[data-fixture="'+name+'"]')
  await row.locator('.fixture-before[data-status="passed"]').waitFor()
  await row.getByText("Expected values",{exact:true}).click()
  assert.match(await row.textContent(),/independently of the live camera.*fixture author’s declaration/s)
  assert.match(await row.textContent(),/synthetic.diagonal.v1.*webgpu_ndc|webgpu_ndc.*synthetic.diagonal.v1/s)
  assert.doesNotMatch(await row.textContent(),/Native only.*(?:camera_hit_extent|provenance)/)
  const preview=page.getByRole("button",{name:"Preview changes"})
  const save=page.getByRole("button",{name:/Export patch/})
  await page.getByLabel("Chart title").fill("Reviewed camera")
  await preview.click()
  await row.locator('.fixture-after[data-status="passed"]').waitFor()
  const [download]=await Promise.all([page.waitForEvent("download"),save.click()])
  const patch=readFileSync(await download.path(),"utf8")
  assert.equal(native(["preview","-"],patch).committed,null)
  await page.getByRole("button",{name:"Discard"}).click()
  await row.locator('.fixture-after[data-status="pending"]').waitFor()
  await page.locator('[data-field="marks/0/x"]').fill(change)
  await preview.click()
  await row.locator('.fixture-after[data-status="failed"]').waitFor()
  await page.waitForFunction(()=>document.querySelector(".field-message").textContent.includes("Private draft only"))
  assert.ok(await save.isDisabled())
  assert.match(await row.textContent(),/E_VISUAL.*camera_hit_extent/s)
  assert.equal(native(["history"]).length,2)
  assert.deepEqual(errors,[])
  console.log("Portable camera fixture, provenance, guarded title and rejected coordinate previews passed")
}finally{
  runtime?.destroy()
  await browser?.close()
  rmSync(directory,{recursive:true,force:true})
}
