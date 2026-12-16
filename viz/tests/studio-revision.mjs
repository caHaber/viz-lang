// Exact native snapshot → private typed edit → explicitly confirmed new base.
import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {mkdtempSync,readFileSync,rmSync} from "node:fs"
import {resolve} from "node:path"
import {fileURLToPath,pathToFileURL} from "node:url"
import {reviewStudioData} from "../web/edit.js"
import {createCompiler} from "../web/engine.js"
import {launchChrome} from "./chrome.mjs"

const root=new URL("../../",import.meta.url)
process.chdir(fileURLToPath(root))
const bundle=process.env.VIZ_STUDIO_REVISION_BUNDLES?
  pathToFileURL(resolve(process.env.VIZ_STUDIO_REVISION_BUNDLES)+"/"):new URL("target/viz/",root)
const directory=mkdtempSync("target/studio-revision-")
const input="[[0.0,2],[1,3],[2,5]]"
const source='fn gain(y:f64)->f64 { y } pub chart signal(x:f64,y:f64){title "Original"; missing reject; line(x,gain(y));}'
let browser,compiler
try{
  const native=(args,body,code,database="project")=>{
    const result=spawnSync(process.env.VIZ_BIN||"target/debug/viz",
      ["--db",directory+"/"+database+".sqlite",...args],{input:body,encoding:"utf8"})
    if(code){
      assert.notEqual(result.status,0)
      assert.equal(JSON.parse(result.stderr).code,code,result.stderr)
      return
    }
    assert.equal(result.status,0,result.stderr||String(result.error))
    return JSON.parse(result.stdout)
  }
  native(["init","-"],source)
  const snapshot=(data=input,database)=>native(["studio-db","signal","-"],data,null,database)
  const first=snapshot()

  browser=await launchChrome()
  const page=await browser.newPage({viewport:{width:390,height:844}})
  const errors=[]
  page.on("pageerror",e=>errors.push(e.message))
  await page.goto(new URL("viz-lang-Studio.html",bundle).href)
  const checked=name=>page.waitForFunction(name=>
    document.querySelector("#statusText").textContent.startsWith("Checked "+name+" ·"),name)
  await checked("summary")
  const upload=packet=>page.setInputFiles("#file",{
    name:"snapshot.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(packet)),
  })
  await upload(first)
  await checked("signal")
  await page.click("#editTab")
  const revision=page.getByLabel("Base revision")
  const y=page.locator('[data-field="marks/0/y"]')
  const edit="gain(y) + 1.0"
  const preview=()=>page.getByRole("button",{name:"Preview changes"}).click()
  const save=page.getByRole("button",{name:/Export patch/})
  const download=async()=>{
    const [result]=await Promise.all([page.waitForEvent("download"),save.click()])
    return JSON.parse(readFileSync(await result.path()))
  }
  await y.fill(edit)
  await preview()
  const oldPatch=await download()
  assert.equal(oldPatch.base,1)

  const revised=source.replace('"Original"','"New head"')
  assert.equal(native(["apply","-"],JSON.stringify({base:1,put:revised})).committed,2)
  native(["apply","-"],JSON.stringify(oldPatch),"E_STALE")
  const second=snapshot()
  const dialog=page.locator("#studioRevision[open]")
  const transfer=page.getByRole("button",{name:"Carry private edits"})
  const keep=page.getByRole("button",{name:"Keep original draft"})
  const confirm=page.getByLabel("Both snapshots came from the same project.")
  await upload(second)
  await dialog.waitFor()
  assert.match(await dialog.textContent(),/Original.*New head/s)
  assert.match(await dialog.textContent(),/gain\(y\) \+ 1\.0/)
  assert.ok(await transfer.isDisabled())
  await keep.click()
  await dialog.waitFor({state:"hidden"})
  assert.equal(await revision.inputValue(),"1")
  assert.equal(await y.inputValue(),edit)

  // A signed-zero change, reordered source rows and a trailing addition are
  // checked at input ordinals, independent of any line ordering or layout.
  const privateLabel="internal_station_categorization"
  const changed=snapshot('{"rows":[[-0.0,2],[2,5],[1,3],[3,931.125]],"categories":["'+privateLabel+'"]}')
  assert.equal(changed.id,second.id)
  assert.equal(changed.rules,second.rules)
  assert.notEqual(changed.data_id,first.data_id)
  assert.match(first.json,/\[0\.0,2\]/)
  assert.match(changed.json,/\[-0\.0,2\]/)

  compiler=await createCompiler(readFileSync(new URL("viz.wasm",bundle)))
  const originalData={inputJson:first.json,data_id:first.data_id}
  const importedData={inputJson:changed.json,data_id:changed.data_id}
  const compared=reviewStudioData(compiler,originalData,importedData)
  assert.deepEqual(compared.rows,{
    before:3,after:4,changed:{count:3,sample:[0,1,2]},removed:{count:0,sample:[]},added:{count:1,sample:[3]},
  })
  assert.deepEqual(compared.categories.keysAdded,{count:1,sample:[0]})
  assert.doesNotMatch(JSON.stringify(compared),/931\.125|internal_station_categorization/)
  const stale={...importedData,data_id:first.data_id}
  assert.throws(()=>compiler.reviewData(
    {json:originalData.inputJson,data_id:originalData.data_id},
    {json:stale.inputJson,data_id:stale.data_id},
  ),{code:"E_SNAPSHOT_DATA"})
  assert.match(reviewStudioData(compiler,originalData,stale).unavailable,/could not verify/)
  assert.match(reviewStudioData(compiler,originalData,{data_id:changed.data_id}).unavailable,/two JSON snapshots/)

  const privateURL=page.url()
  await upload(changed)
  await dialog.waitFor()
  const conflicts=page.locator("#studioRevisionConflicts")
  const details=page.locator("#studioRevisionDetails")
  const detail=label=>details.locator("dt").filter({hasText:label}).locator("xpath=following-sibling::*[1]")
  assert.match(await conflicts.textContent(),/pinned dataset changed/i)
  assert.equal(await detail(/^Pinned rows · changed at shared indices$/).textContent(),"3 · slots 0, 1, 2")
  assert.equal(await detail(/^Pinned rows · trailing slots added$/).textContent(),"1 · slots 3")
  assert.equal(await detail(/^Category identities · added/).textContent(),"1 · slots 0")
  assert.match(await detail(/^Comparison basis$/).textContent(),/Cell values and category labels are hidden/)
  assert.doesNotMatch(await dialog.textContent(),/931\.125|internal_station_categorization/)
  assert.ok(await confirm.isHidden())
  assert.ok(await transfer.isDisabled())
  assert.equal(page.url(),privateURL)
  await keep.click()
  assert.equal(await revision.inputValue(),"1")
  assert.equal(await y.inputValue(),edit)

  // A mismatched payload cannot enter the dialog. A pre-caller-metadata
  // snapshot still opens for review, but cannot authorize a transfer.
  await upload({...changed,data_id:first.data_id})
  await page.waitForFunction(()=>document.querySelector("#statusText").textContent.includes("differs from its fingerprint"))
  assert.ok(await dialog.isHidden())
  assert.equal(await revision.inputValue(),"1")
  assert.equal(await y.inputValue(),edit)
  const {outside_callers:legacyCallers,...legacy}=second
  assert.deepEqual(legacyCallers,{})
  await upload(legacy)
  await dialog.waitFor()
  assert.match(await conflicts.textContent(),/Both snapshots must record outside project callers/)
  assert.ok(await transfer.isDisabled())
  await keep.click()

  // A different local database with the same chart name cannot authorize a
  // transfer when its checked data, implementation or caller scope differs.
  native(["init","-"],source.replace("y }","y * 2.0 }"),null,"other")
  native(["apply","-"],JSON.stringify({base:1,put:"fn downstream(x:f64)->f64{gain(x)}"}),null,"other")
  const other=snapshot("[[0,8],[1,9],[2,10]]","other")
  await upload(other)
  await dialog.waitFor()
  assert.match(await page.locator("#studioRevisionConflicts").textContent(),/pinned dataset changed/i)
  assert.match(await page.locator("#studioRevisionConflicts").textContent(),/outside project callers changed/i)
  assert.ok(await confirm.isHidden())
  assert.ok(await transfer.isDisabled())
  await keep.click()

  native(["init","-"],source,null,"requirements")
  native(["apply","-"],JSON.stringify({base:1,mode:"requirements",reason:"Pin the mark",
    visual_rules:{line:{chart:"signal",rows:JSON.parse(input),kind:"line"}}}),null,"requirements")
  await upload(snapshot(input,"requirements"))
  await dialog.waitFor()
  assert.match(await page.locator("#studioRevisionConflicts").textContent(),/requirements changed/i)
  assert.ok(await transfer.isDisabled())
  await keep.click()

  native(["init","-"],source,null,"same-field")
  native(["apply","-"],JSON.stringify({base:1,put:source.replace("line(x,gain(y))","line(x,gain(y) + 2.0)")}),null,"same-field")
  await upload(snapshot(input,"same-field"))
  await dialog.waitFor()
  assert.match(await page.locator("#studioRevisionConflicts").textContent(),/changed or is unavailable/i)
  assert.ok(await transfer.isDisabled())
  await keep.click()

  await upload(second)
  await dialog.waitFor()
  await confirm.check()
  assert.ok(await transfer.isEnabled())
  await transfer.click()
  await dialog.waitFor({state:"hidden"})
  await checked("signal")
  assert.equal(await revision.inputValue(),"2")
  assert.equal(await y.inputValue(),edit)
  assert.equal(await page.getByLabel("Chart title").inputValue(),"New head")
  assert.ok(await save.isDisabled())
  assert.equal(native(["history"]).length,2)
  await preview()
  const newPatch=await download()
  assert.equal(newPatch.base,2)
  assert.equal(newPatch.studio.before,second.id)
  assert.equal(newPatch.studio.rules,second.rules)
  assert.equal(newPatch.studio.data_id,second.data_id)
  assert.deepEqual(newPatch.fields,oldPatch.fields)
  assert.equal(native(["preview","-"],JSON.stringify(newPatch)).committed,null)
  assert.equal(native(["apply","-"],JSON.stringify(newPatch)).committed,3)
  native(["apply","-"],JSON.stringify(newPatch),"E_STALE")
  assert.equal(snapshot().id,newPatch.studio.after)
  await page.selectOption("#mobileMenu",{label:"signal · r1"})
  assert.equal(await revision.inputValue(),"1")
  assert.equal(await y.inputValue(),edit)
  assert.ok(await save.isDisabled())
  assert.deepEqual(errors,[])
  console.log("Studio newer snapshot comparison, private data review, private transfer and native guards passed")
}finally{
  compiler?.destroy()
  await browser?.close()
  rmSync(directory,{recursive:true,force:true})
}
