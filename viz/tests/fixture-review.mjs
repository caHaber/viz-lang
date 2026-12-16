// SQLite fixture → exact Wasm review → private Studio candidate.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {execFileSync,spawnSync} from "node:child_process"
import {mkdtempSync,readFileSync,rmSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {createRuntime} from "../web/engine.js"
import {launchChrome} from "./chrome.mjs"

const root=new URL("../../",import.meta.url)
process.chdir(fileURLToPath(root))
if(!process.env.VIZ_BIN)execFileSync("cargo",["build","--locked","--bin","viz"],{stdio:"inherit"})
const bundle=new URL("target/viz/",root)
const fixture=JSON.parse(readFileSync(new URL("examples/statistics/visual_fixture.json",root)))
fixture.source=fixture.source.replace('axes "Sample", "Signal (mV)";',
  'axes "Sample", "Signal"; units "sample", "mV";')
delete fixture.rule.units
fixture.rule.axis_units=["sample","mV",""]
const name=fixture.rule.chart, ruleName=fixture.rule_name
const dir=mkdtempSync("target/fixture-review-")
const native=(args,input,expectedCode)=>{
  const result=spawnSync(process.env.VIZ_BIN||"target/debug/viz",
    ["--db",dir+"/project.sqlite",...args],{input,encoding:"utf8"})
  if(expectedCode){
    assert.notEqual(result.status,0)
    const diagnostic=JSON.parse(result.stderr)
    assert.equal(diagnostic.code,expectedCode)
    return diagnostic
  }
  assert.equal(result.status,0,result.stderr||String(result.error))
  return JSON.parse(result.stdout)
}
const digest=text=>createHash("sha256").update(text).digest("hex")
let browser
try{
  const flat={chart:"flat",rows:[[0,0],[1,1],[2,2]],viewport:[640,400],
    hit_extent:{frame:"css_pixels",bounds:[[180,490],[0,400],[0,0]]}}
  const fixed={...flat,fixed_domains:{frame:"chart_xy",bounds:[[-1,3],[0,2]]},
    axis_ranges:[{axis:"y",range:[0,2]}],
    hit_extent:{frame:"css_pixels",bounds:[[120,250],[0,400],[0,0]]}}
  const flatSource='chart flat(x:f64,y:f64){missing reject; scatter(0.0,y) as "Signal";}'
  native(["init","-"],fixture.source+"\n"+flatSource)
  const published=native(["apply","-"],JSON.stringify({
    base:1,mode:"requirements",reason:"Guard exact synthetic fixture gaps",
    visual_rules:{[ruleName]:fixture.rule,flat_hits:flat,pinned_domains:fixed},
  }))
  assert.equal(published.committed,2)
  const packet=native(["studio-db",name,"-"],JSON.stringify(fixture.rule.rows))
  const metadata=JSON.parse(packet.fixture_review_json)
  assert.equal(metadata.data_id,packet.data_id)
  assert.equal(metadata.fixtures[0].name,ruleName)
  assert.ok(!metadata.fixtures[0].native_only.includes("axis_ranges"))
  assert.ok(!metadata.fixtures[0].native_only.includes("selections"))
  assert.deepEqual(metadata.fixtures[0].expected.selections,fixture.rule.selections)

  const runtime=await createRuntime(readFileSync(new URL("viz.wasm",bundle)),{compute:"wasm"})
  const compiler=runtime.compiler
  const review=(source=packet.source,input=packet.json,requirements=packet.fixture_review_json)=>
    compiler.reviewFixtures(source,name,input,requirements)
  const flatPacket=native(["studio-db","flat","-"],JSON.stringify(flat.rows))
  const reviewFlat=(source,raw=flatPacket.fixture_review_json)=>
    compiler.reviewFixtures(source,"flat",flatPacket.json,raw)
  const flatMetadata=JSON.parse(flatPacket.fixture_review_json)
  assert.deepEqual(flatMetadata.fixtures[0].expected.layout,{viewport:flat.viewport,hit_extent:flat.hit_extent})
  assert.equal(reviewFlat(flatSource).fixtures[0].status,"passed")
  assert.equal(reviewFlat(flatSource).fixtures[1].status,"passed")
  assert.deepEqual(flatMetadata.fixtures[1].expected.layout.fixed_domains,fixed.fixed_domains)
  assert.deepEqual(flatMetadata.fixtures[1].expected.layout.axis_ranges,[{...fixed.axis_ranges[0],tolerance:0}])
  const flatField=compiler.fields(flatSource,"flat").find(field=>field.id==="marks/0/x")
  const flatEdit=[{id:flatField.id,hash:flatField.hash,value:"x"}]
  const flatResult=reviewFlat(compiler.preview(flatSource,"flat",flatEdit).source).fixtures[0]
  assert.equal(flatResult.status,"failed")
  assert.equal(flatResult.diagnostic.details.name,"hit_extent")
  assert.deepEqual(flatResult.diagnostic,
    native(["preview","-"],JSON.stringify({base:2,fields:{flat:flatEdit}}),"E_VISUAL"))
  const clippedEdit=[{...flatEdit[0],value:"x + 3.0"}]
  const clipped=reviewFlat(compiler.preview(flatSource,"flat",clippedEdit).source).fixtures[1]
  assert.equal(clipped.diagnostic.details.name,"fixed_domains")
  assert.deepEqual(clipped.diagnostic,
    native(["review-fixtures","-","flat"],JSON.stringify({base:2,fields:{flat:clippedEdit}}))
      .fixtures.pinned_domains.after.diagnostic)
  flatMetadata.fixtures[0].expected.layout.viewport[0]=641
  assert.throws(()=>reviewFlat(flatSource,JSON.stringify(flatMetadata)),{code:"E_FIXTURE_REVIEW"})
  const baseline=review()
  assert.equal(baseline.review_id,metadata.review_id)
  assert.equal(baseline.fixtures[0].status,"passed")
  const shift="if sample == 4.0 { mv + 1.0 } else { mv }"
  const descriptors=compiler.fields(packet.source,name)
  for(const [id,value,assertion] of [
    ["missing","gap","retained_rows"],
    ["presentation/units",'"sample", "V"',"axis_units"],
    ["marks/0/when","sample != 3.0","gaps"],
    ["marks/0/x","sample + 1.0","axis_range"],
    ["marks/0/y",shift,"selection_slots"],
  ]){
    const fields=[{id,value,hash:descriptors.find(field=>field.id===id).hash}]
    const proposed=compiler.preview(packet.source,name,fields)
    const failed=review(proposed.source).fixtures[0]
    assert.equal(failed.status,"failed")
    assert.equal(failed.diagnostic.code,"E_VISUAL")
    assert.equal(failed.diagnostic.details.name,assertion)
    const nativeFailure=native(["preview","-"],JSON.stringify({base:2,fields:{[name]:fields}}),"E_VISUAL")
    assert.deepEqual(failed.diagnostic,nativeFailure)
    if(assertion==="selection_slots")assert.deepEqual(failed.diagnostic.details.actual,[2])
  }
  const staleData=packet.json.replace("[0,10]","[0,12]")
  assert.notEqual(staleData,packet.json)
  assert.throws(()=>review(packet.source,staleData),{code:"E_FIXTURE_REVIEW"})
  const tampered=structuredClone(metadata)
  tampered.fixtures[0].expected.selections[0].rectangle.bounds[0]=[4,2]
  const tamperedJson=JSON.stringify(tampered)
  assert.throws(()=>review(packet.source,packet.json,tamperedJson),{code:"E_FIXTURE_REVIEW"})
  assert.throws(()=>review(packet.source,JSON.parse(packet.json)),TypeError)

  browser=await launchChrome()
  const page=await browser.newPage({viewport:{width:390,height:844}})
  const errors=[]
  page.on("pageerror",e=>errors.push(e.message))
  await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await page.goto(new URL("viz-lang-Studio.html",bundle).href)
  const checked=chart=>page.waitForFunction(chart=>
    document.querySelector("#statusText").textContent.startsWith("Checked "+chart+" ·"),chart)
  await checked("summary")
  const editTab=()=>page.click("#editTab")
  const panel=page.locator("#fixtureReview")
  const row=panel.locator('[data-fixture="'+ruleName+'"]')
  const button=name=>page.getByRole("button",{name,exact:typeof name==="string"})
  const preview=button("Preview changes"), save=button(/Export patch/), apply=button("Apply changes")
  const discard=button("Discard")
  const upload=(value,filename="snapshot.json")=>page.setInputFiles("#file",{
    name:filename,mimeType:"application/json",buffer:Buffer.from(JSON.stringify(value)),
  })
  const open=async snapshot=>{
    await upload(snapshot)
    await checked(name)
    await editTab()
  }
  const state=(side,status)=>row.locator(".fixture-"+side+'[data-status="'+status+'"]').waitFor()
  await editTab()
  await panel.waitFor({state:"hidden"})

  const legacy={...packet}
  delete legacy.fixture_review_json
  await open(legacy)
  await panel.waitFor({state:"hidden"})
  await open(packet)
  await panel.waitFor()
  await state("before","passed")
  await state("after","pending")

  const title=page.getByLabel("Chart title")
  await title.fill("Reviewed private title")
  assert.ok(await save.isDisabled())
  await preview.click()
  await state("after","passed")
  const [download]=await Promise.all([page.waitForEvent("download"),save.click()])
  const patch=JSON.parse(readFileSync(await download.path()))
  assert.equal(patch.studio.data_id,packet.data_id)
  assert.equal(native(["preview","-"],JSON.stringify(patch)).committed,null)
  await title.fill("Uninspected title")
  await state("after","pending")
  assert.ok(await save.isDisabled())
  await title.fill("Station readings")

  const when=page.locator('[data-field="marks/0/when"]')
  await when.fill("sample != 3.0")
  await preview.click()
  await state("after","failed")
  await page.waitForFunction(()=>document.querySelector(".field-message")?.textContent.includes("Private draft only"))
  assert.match(await row.textContent(),/E_VISUAL.*gaps/s)
  assert.ok(await save.isDisabled())
  assert.ok(await apply.isEnabled())
  await discard.click()
  await state("after","pending")
  assert.notEqual(await when.inputValue(),"sample != 3.0")
  assert.ok(await save.isDisabled())

  const y=page.locator('[data-field="marks/0/y"]')
  await y.fill(shift)
  await preview.click()
  await state("after","failed")
  assert.match(await row.textContent(),/E_VISUAL.*selection_slots/s)
  await apply.click()
  await page.waitForFunction(()=>document.querySelector(".field-message")?.textContent.includes("Changes applied"))
  assert.match(await y.inputValue(),/sample\s*==\s*4(?:\.0)?.*mv\s*\+\s*1/s)
  assert.ok(await save.isDisabled())
  assert.equal(native(["history"]).length,2)

  await open(packet)
  await state("before","passed")
  await upload(JSON.parse(staleData)[1],"private-data.json")
  await checked(name)
  await editTab()
  await state("before","passed")
  await state("after","pending")
  await page.waitForFunction(()=>document.querySelector("#fixtureReview")?.textContent.includes("Restore the project base"))
  assert.ok(await save.isDisabled())

  // An internally consistent outer snapshot may still disagree with the
  // separate pinned fixture. It must not produce passing evidence.
  await upload({...packet,json:staleData,data_id:digest(staleData)},"changed-data.json")
  await page.waitForFunction(()=>/^E_FIXTURE_REVIEW/.test(document.querySelector("#statusText").textContent))
  await upload({...packet,fixture_review_json:tamperedJson},"changed-expectations.json")
  await page.waitForFunction(()=>/^E_FIXTURE_REVIEW/.test(document.querySelector("#statusText").textContent))
  assert.deepEqual(errors,[])
  console.log("Wasm and Studio fixture review, private failure, and identity guards passed")
}finally{
  await browser?.close()
  rmSync(dir,{recursive:true,force:true})
}
