// A bound Studio preview and the native review use the same exact rows.
import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from "node:fs"
import {resolve} from "node:path"
import {fileURLToPath,pathToFileURL} from "node:url"
import {createRuntime} from "../web/engine.js"
import {launchChrome} from "./chrome.mjs"

const root=new URL("../../",import.meta.url)
process.chdir(fileURLToPath(root))
const bundle=process.env.VIZ_SNAPSHOT_PRECISION_BUNDLE?
  pathToFileURL(resolve(process.env.VIZ_SNAPSHOT_PRECISION_BUNDLE)+"/"):new URL("target/viz/",root)
const directory=mkdtempSync("target/snapshot-precision-")
const source='pub chart station(x:i64,y:f64){title "Exact data"; missing reject; scatter(if x==9007199254740993 {1.0} else {2.0}, y) as "Signal";}'
const raw='[[9007199254740993,-0.0],{"x":-9007199254740993,"y":2.0}]'
const native=(args,input,code)=>{
  const result=spawnSync(process.env.VIZ_BIN||"target/debug/viz",
    ["--db",directory+"/charts.sqlite",...args],{input,encoding:"utf8"})
  if(code){
    assert.notEqual(result.status,0)
    assert.equal(JSON.parse(result.stderr).code,code,result.stderr)
    return
  }
  assert.equal(result.status,0,result.stderr||String(result.error))
  return JSON.parse(result.stdout)
}
let runtime,browser
try{
  native(["init","-"],source)
  native(["apply","-"],'{"base":1,"mode":"requirements","reason":"Pin the exact integer branch","visual_rules":{"exact":{"chart":"station","rows":'+raw+',"points":[{"series":"Signal","index":0,"value":[1,0,0]}]}}}')
  const packet=native(["studio-db","station","-"],raw)
  runtime=await createRuntime(readFileSync(new URL("viz.wasm",bundle)),{compute:"wasm"})
  const model=await runtime.prepareSnapshot(packet.source,packet.name,packet.json,packet.data_id)
  assert.equal(model.execution.snapshot_data_id,packet.data_id)
  assert.deepEqual(model.series[0].points,[[1,-0,0],[2,2,0]])
  assert.equal(runtime.compiler.reviewFixtures(packet.source,packet.name,packet.json,packet.fixture_review_json).fixtures[0].status,"passed")
  const data=runtime.compiler.snapshotData(packet.json,packet.data_id)
  assert.match(data,/9007199254740993/)
  assert.match(data,/-0\.0/)
  assert.equal(native(["studio-db","station","-"],data).data_id,packet.data_id)
  const [,rows,categories]=JSON.parse(packet.json)
  await assert.rejects(runtime.prepare(packet.source,packet.name,rows,categories),{code:"E_INTEGER"})
  for(const altered of [packet.json.replace("9007199254740993","9007199254740992"),packet.json.replace("-0.0","0.0")]){
    await assert.rejects(runtime.prepareSnapshot(packet.source,packet.name,altered,packet.data_id),{code:"E_SNAPSHOT_DATA"})
    assert.throws(()=>runtime.compiler.snapshotData(altered,packet.data_id),{code:"E_SNAPSHOT_DATA"})
    assert.throws(()=>runtime.compiler.reviewFixtures(packet.source,packet.name,altered,packet.fixture_review_json),{code:"E_FIXTURE_REVIEW"})
  }

  browser=await launchChrome()
  const page=await browser.newPage({viewport:{width:390,height:844}})
  const errors=[]
  page.on("pageerror",e=>errors.push(e.message))
  await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await page.goto(new URL("viz-lang-Studio.html",bundle).href)
  const checked=name=>page.waitForFunction(name=>
    document.querySelector("#statusText").textContent.startsWith("Checked "+name+" ·"),name)
  await checked("summary")
  const upload=packet=>page.setInputFiles("#file",{
    name:"exact-snapshot.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(packet)),
  })
  await upload(packet)
  await checked("station")
  await page.click("#dataTab")
  const editor=page.getByLabel("JSON data")
  assert.match(await editor.inputValue(),/9007199254740993/)
  assert.match(await editor.inputValue(),/-0\.0/)
  const [dataFile]=await Promise.all([page.waitForEvent("download"),page.click("#downloadSource")])
  const saved=readFileSync(await dataFile.path(),"utf8")
  const restored=native(["studio-db","station","-"],saved)
  assert.equal(restored.data_id,packet.data_id)
  assert.equal(restored.json,packet.json)
  await upload(restored)
  await checked("station")
  await page.click("#editTab")
  await page.locator('[data-fixture="exact"] .fixture-before[data-status="passed"]').waitFor()
  await page.getByLabel("Chart title").fill("Exact title edit")
  await page.getByRole("button",{name:"Preview changes"}).click()
  await page.locator('[data-fixture="exact"] .fixture-after[data-status="passed"]').waitFor()
  const [patchFile]=await Promise.all([page.waitForEvent("download"),page.getByRole("button",{name:/Export patch/}).click()])
  const patch=readFileSync(await patchFile.path(),"utf8")
  assert.equal(JSON.parse(patch).studio.data_id,packet.data_id)
  assert.equal(native(["preview","-"],patch).committed,null)
  const mismatch=directory+"/mismatch.json"
  writeFileSync(mismatch,saved.replace("-0.0","0.0"))
  native(["review","-","station",mismatch],patch,"E_PREVIEW_DATA")
  assert.equal(native(["apply","-"],patch).committed,3)
  native(["apply","-"],patch,"E_STALE")
  await upload({...restored,json:restored.json.replace("-0.0","0.0")})
  await page.waitForFunction(()=>document.querySelector("#statusText").textContent.includes("differs from its fingerprint"))
  assert.deepEqual(errors,[])
  console.log("Exact Studio snapshot projection, signed zero, guarded edits and round-trip passed")
}finally{
  runtime?.destroy()
  await browser?.close()
  rmSync(directory,{recursive:true,force:true})
}
