// Native SQLite → private browser draft → exact inspected proposal → SQLite.
import {buildStandalone} from "./build.mjs"
import assert from "node:assert/strict"
import {execFileSync,spawnSync} from "node:child_process"
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from "node:fs"
import {fileURLToPath,pathToFileURL} from "node:url"
import {resolve} from "node:path"
import {launchChrome} from "./chrome.mjs"

process.chdir(fileURLToPath(new URL("../../",import.meta.url)))
if(!process.env.VIZ_BIN)execFileSync("cargo",["build","--locked","--bin","viz"],{stdio:"inherit"})
const bundle=process.env.VIZ_STUDIO_REVISION_BUNDLES?
  pathToFileURL(resolve(process.env.VIZ_STUDIO_REVISION_BUNDLES)+"/"):new URL("../../target/viz/",import.meta.url)
if(!process.env.VIZ_STUDIO_REVISION_BUNDLES)buildStandalone()
const dir=mkdtempSync("target/studio-test-")
const native=(args,input,code)=>{
  const result=spawnSync(process.env.VIZ_BIN||"target/debug/viz",["--db",dir+"/charts.sqlite",...args],{input,encoding:"utf8"})
  if(code){
    assert.notEqual(result.status,0)
    assert.equal(JSON.parse(result.stderr).code,code,result.stderr)
    return
  }
  assert.equal(result.status,0,result.stderr)
  return JSON.parse(result.stdout)
}
const browser=await launchChrome()
try{
  native(["init","-"],[
    'fn linear(y:f64)->f64{y * 2.0}',
    'fn common(x:f64)->f64{x + 1.0}',
    'pub chart a(x:f64,y:f64){title "Original";missing reject;line(common(x),linear(y));}',
    'pub chart b(x:f64,y:f64){title "Original";missing reject;line(common(x),y);}',
  ].join("\n"))
  const snapshot=name=>native(["studio-db",name,"-"],"[[1,2],[2,3],[3,5]]")
  const first=snapshot("a"),second=snapshot("b")
  assert.equal(first.revision,1)
  assert.doesNotMatch(first.source,/chart b\(/)
  const page=await browser.newPage({viewport:{width:390,height:844}})
  const errors=[]
  page.on("pageerror",e=>errors.push(e.message))
  await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await page.goto(new URL("viz-lang-Studio.html",bundle).href)
  await page.waitForFunction(()=>document.querySelector("#statusText").textContent.startsWith("Checked summary"))
  const open=async (packet,newer=false)=>{
    await page.setInputFiles("#file",{name:"draft.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(packet))})
    if(newer){
      await page.locator("#studioRevision[open]").waitFor()
      assert.match(await page.locator("#studioRevisionHeading").textContent(),/revision 1 → 3/i)
      await page.getByRole("button",{name:"Open separately"}).click()
    }
    await page.waitForFunction(name=>document.querySelector("#statusText").textContent.startsWith("Checked "+name+" ·"),packet.name)
    await page.click("#editTab")
  }
  const proposal=async(packet,title)=>{
    await open(packet)
    const revision=page.getByLabel("Base revision")
    assert.equal(await revision.inputValue(),"1")
    assert.equal(await revision.isEditable(),false)
    const field=page.getByLabel("Chart title")
    await field.fill(title)
    const save=page.getByRole("button",{name:/Export patch/})
    assert.ok(await save.isDisabled())
    await page.getByRole("button",{name:"Preview changes"}).click()
    await page.waitForFunction(()=>document.querySelector(".field-message").textContent.includes("Preview ready"))
    const [download]=await Promise.all([page.waitForEvent("download"),save.click()])
    const patch=JSON.parse(readFileSync(await download.path()))
    assert.equal(patch.studio.before,packet.id)
    assert.equal(patch.studio.data_id,packet.data_id)
    assert.notEqual(patch.studio.before,patch.studio.after)
    await field.fill("Uninspected")
    assert.ok(await save.isDisabled())
    await page.click("#sourceTab")
    return patch
  }
  const alteredData={...first,json:first.json.replace("[1,2]","[12,42]")}
  await page.setInputFiles("#file",{name:"changed.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(alteredData))})
  await page.waitForFunction(()=>document.querySelector("#statusText").textContent.includes("differs from its fingerprint"))
  const a=await proposal(first,"A changed"),b=await proposal(second,"B changed")
  const fixture=dir+"/fixture.json"
  writeFileSync(fixture,"[[3,2],[2,3],[3,5]]")
  native(["review","-","a",fixture],JSON.stringify(a),"E_PREVIEW_DATA")
  const apply=(p,code)=>native(["apply","-"],JSON.stringify(p),code)
  for(const key of ["before","after","checker","rules"]){
    const invalid=structuredClone(a)
    invalid.studio[key]="0".repeat(64)
    apply(invalid,key==="after"?"E_PREVIEW":"E_STALE")
  }
  assert.equal(native(["preview","-"],JSON.stringify(a)).committed,null)
  assert.equal(apply(a).committed,2)
  assert.equal(apply(b).committed,3)
  apply(a,"E_STALE")
  assert.equal(snapshot("a").id,a.studio.after)
  assert.equal(snapshot("b").id,b.studio.after)
  assert.equal(snapshot("b").revision,3)
  await open(snapshot("a"))
  await page.selectOption("#mobileMenu",{label:"a · r1"})
  await page.click("#editTab")
  assert.match(await page.textContent(".field-message"),/differ in revision 3/)
  await page.click("#sourceTab")
  await open(snapshot("a"),true)
  const target=page.getByLabel("Edit definition")
  const expression=page.getByLabel("Expression",{exact:true})
  const save=page.getByRole("button",{name:/Export patch/})
  await target.selectOption("common")
  await expression.fill("x + 2.0")
  await page.getByRole("button",{name:"Preview changes"}).click()
  await page.waitForSelector(".field-affected")
  assert.match(await page.textContent(".field-message"),/other project caller/)
  assert.ok(await save.isDisabled())
  await target.selectOption("linear")
  await page.waitForFunction(()=>document.querySelector('[data-field=body]')?.value.includes("2.0")&&document.querySelector('[data-field=body]').value.includes("y"))
  await expression.fill("y * 3.0")
  await page.getByRole("button",{name:"Preview changes"}).click()
  await page.waitForFunction(()=>document.querySelector(".field-message").textContent.includes("Preview ready"))
  const [download]=await Promise.all([page.waitForEvent("download"),save.click()])
  const helper=JSON.parse(readFileSync(await download.path()))
  assert.deepEqual(Object.keys(helper.fields),["linear"])
  assert.equal(helper.studio.before,a.studio.after)
  assert.equal(native(["preview","-"],JSON.stringify(helper)).committed,null)
  const shared=structuredClone(helper)
  shared.fields={common:shared.fields.linear}
  apply(shared,"E_PREVIEW_SCOPE")
  assert.equal(apply({base:3,put:"fn extra(y:f64)->f64{linear(y)}"}).committed,4)
  apply(helper,"E_STALE")
  assert.equal(snapshot("a").id,a.studio.after)
  assert.equal(apply({base:4,remove:["extra"]}).committed,5)
  assert.equal(apply(helper).committed,6)
  assert.equal(snapshot("a").id,helper.studio.after)
  assert.deepEqual(errors,[])
  console.log("Studio snapshot review, guarded export, concurrent publication and stale rejection passed")
}finally{
  await browser.close()
  rmSync(dir,{recursive:true,force:true})
}
