import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {mkdtempSync,readFileSync,rmSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome} from "./chrome.mjs"
import {transferRequirementDraft} from "../web/requirements.js"

const directory=mkdtempSync("target/requirements-transfer-")
const executable=process.env.VIZ_BIN??"target/debug/viz"
const bundle=pathToFileURL(resolve(process.env.VIZ_REQUIREMENT_TRANSFER_BUNDLE??"target/viz","viz-lang-Studio.html"))
const fixture=JSON.parse(readFileSync("examples/statistics/visual_fixture.json","utf8"))
const name=fixture.rule_name
const chart=fixture.rule.chart
const id="selections/0/x_low"
const tolerance="axis_ranges/0/tolerance"
const extent="hit_extent/x_high"
const native=(args,value)=>JSON.parse(execFileSync(executable,["--db",directory+"/revisions.sqlite",...args],{
  input:value==null?undefined:typeof value==="string"?value:JSON.stringify(value),encoding:"utf8",
}))
const packet=(rows=fixture.rule.rows)=>native(["studio-db",chart,"-"],rows)
const rulePatch=(base,visual_rules)=>native(["apply","-"],{base,mode:"requirements",reason:"Synthetic requirement transfer test",visual_rules})
const editField=(field,value,fixtureName=name)=>{
  const current=native(["requirement-fields",chart,fixtureName])
  const selected=current.fields.find(candidate=>candidate.id===field)
  return native(["apply","-"],{base:current.base,mode:"requirements",reason:"Publish a newer synthetic requirement",
    assertion_edits:{...current.assertion_edits,edits:[{id:field,hash:selected.hash,value}]}})
}
const jsonFile=value=>({name:"snapshot.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(value))})
function checkMissingContext(){
  const fixture={name:"legacy",rule_id:"fixture"}
  const envelope={name:"station",id:"definition",checker:"checker",data_id:"data",rules:"rules"}
  const threshold={id:"field",hash:"base-field",label:"Threshold",value:0}
  const review={
    record:{fixtures:[fixture],unavailable:[]},
    requirements:()=>({context_id:null,fields:[threshold],before:{status:"passed"}}),
  }
  const result=transferRequirementDraft({fixture,record:review.requirements(),edits:[{id:"field",hash:"base-field",value:-0}],
    reason:"Keep the sign",snapshot:{...envelope,revision:2,fixtureReview:review},
    next:{...envelope,revision:3,fixtureReview:review}})
  assert.match(result.error,/context differs or is unavailable/)
  assert.equal(result.patch,undefined)
  // A matching supplied fingerprint cannot hide a difference the checked
  // projections actually expose. Keep decimal representations exact.
  const checked=values=>({...review.requirements(),context_id:"same",context_values:values})
  const record=checked({"/points/1/value/0":"-0.0","/retained_rows/0":"9007199254740992"})
  const head=checked({"/points/1/value/0":"0.0","/retained_rows/0":"9007199254740993"})
  const exact=transferRequirementDraft({fixture,record,edits:[{id:"field",hash:"base-field",value:1}],
    reason:"Review fixed values",snapshot:{...envelope,revision:2,fixtureReview:review},
    next:{...envelope,revision:3,fixtureReview:{...review,requirements:()=>head}}})
  assert.equal(exact.patch,undefined)
  assert.equal(exact.contextMatches,false)
  assert.deepEqual(exact.fixed.map(({id,base,head})=>[id,base,head]),[
    ["/points/1/value/0","-0.0","0.0"],["/retained_rows/0","9007199254740992","9007199254740993"]])
}
let browser
try{
  checkMissingContext()
  native(["init","-"],fixture.source)
  rulePatch(1,{[name]:fixture.rule})
  const original=packet()
  rulePatch(2,{separate_station_check:fixture.rule})
  assert.equal(editField(tolerance,.125).committed,4)
  const current=packet()

  browser=await launchChrome()
  const page=await browser.newPage({viewport:{width:320,height:645},hasTouch:true,acceptDownloads:true})
  const pageErrors=[]
  page.on("pageerror",error=>pageErrors.push(error.message))
  await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await page.goto(bundle.href)
  const checked=chart=>page.waitForFunction(name=>document.querySelector("#statusText").textContent.startsWith("Checked "+name+" · "),chart)
  await checked("summary")
  await page.locator("#file").setInputFiles(jsonFile(original))
  await checked(chart)
  await page.locator("#editTab").tap()
  await page.getByRole("button",{name:"Edit requirement",exact:true}).tap()
  const modal=page.locator("#requirementEditor")
  const reason=modal.locator("#requirementReason")
  const start=modal.locator('[data-assertion="'+id+'"]')
  const proposal=modal.getByRole("button",{name:"Review requirement",exact:true})
  const originalSave=modal.getByRole("button",{name:/^Export requirement/})
  const select=modal.locator("#requirementTransferFile")
  const candidate=modal.locator("#requirementTransferCandidate")
  const ack=modal.locator("#requirementTransferSameProject")
  const review=modal.locator("#requirementTransferCheck")
  const save=modal.locator("#requirementTransferSave")
  const outcome=modal.locator("#requirementTransferOutcome")
  const baseURL=page.url()
  const capture=async button=>{
    assert.ok(await button.isEnabled())
    const transfer=page.waitForEvent("download")
    await button.tap()
    const item=await transfer
    const raw=readFileSync(await item.path(),"utf8")
    await item.delete()
    return raw
  }
  await reason.fill("Keep both audited slots")
  await start.fill("3")
  await modal.locator('[data-assertion="'+extent+'"]').fill("959")
  await proposal.tap()
  assert.ok(await originalSave.isEnabled())
  const oldBytes=await capture(originalSave)
  assert.equal(JSON.parse(oldBytes).base,2)
  await modal.locator("#requirementTransfer summary").press("Enter")
  assert.ok(await modal.evaluate(el=>el.scrollWidth<=el.clientWidth))
  async function load(snapshot){
    await select.setInputFiles(jsonFile(snapshot))
    await page.waitForFunction(revision=>document.querySelector("#requirementTransferCandidate")?.textContent.includes("→ "+revision),snapshot.revision)
    assert.equal(page.url(),baseURL)
    assert.equal(await start.inputValue(),"3")
    assert.ok(await review.isDisabled())
    assert.ok(await save.isDisabled())
  }
  async function compare(){
    await ack.press("Space")
    await review.press("Enter")
  }
  await load(current)
  await start.fill("3.5")
  await compare()
  assert.match(await outcome.textContent(),/original draft fails portable review/)
  assert.ok(await save.isDisabled())
  await start.fill("3")
  await proposal.tap()
  await review.tap()
  assert.equal(await outcome.getAttribute("data-status"),"passed")
  assert.match(await outcome.textContent(),/separate_station_check/)
  assert.match(await outcome.locator('[data-assertion-diff="'+id+'"]').textContent(),/Base 2 · Head 2 · Draft 3/)
  assert.match(await outcome.locator('[data-assertion-diff="'+tolerance+'"]').textContent(),/Base 0 · Head 0.125/)
  assert.match(await outcome.locator('[data-assertion-diff="'+extent+'"]').textContent(),/Base 960 · Head 960 · Draft 959/)
  if(process.env.VIZ_REQUIREMENT_TRANSFER_CAPTURE)await page.screenshot({path:"target/requirement-transfer-phone.png"})
  const bytes=await capture(save)
  const exported=JSON.parse(bytes)
  const nativeTransfer=native(["transfer-requirements","-",chart],oldBytes)
  assert.equal(nativeTransfer.status,"ready")
  assert.deepEqual(exported,nativeTransfer.proposal)
  assert.equal(exported.base,4)
  assert.equal(exported.assertion_edits.edits.length,2)
  assert.notEqual(exported.assertion_edits.edits[0].hash,JSON.parse(oldBytes).assertion_edits.edits[0].hash)
  assert.equal(await capture(originalSave),oldBytes)
  assert.equal(native(["preview","-"],bytes).committed,null)
  assert.equal(native(["history"]).length,4)
  await reason.fill("Keep the same slots")
  assert.ok(await save.isDisabled())
  await reason.fill("Keep both audited slots")
  assert.ok(await originalSave.isDisabled())
  await proposal.tap()
  assert.ok(await originalSave.isEnabled())
  await review.tap()
  assert.ok(await save.isEnabled())
  await ack.press("Space")
  assert.ok(await save.isDisabled())

  assert.equal(editField(id,2.5).committed,5)
  const overlapNative=native(["transfer-requirements","-",chart],oldBytes)
  assert.equal(overlapNative.proposal,null)
  assert.ok(overlapNative.conflicts.some(conflict=>conflict.reason==="overlap"&&conflict.id===id))
  await load(packet())
  await compare()
  assert.match(await outcome.textContent(),/overlap/i)
  assert.match(await outcome.locator('[data-assertion-diff="'+id+'"]').textContent(),/Base 2 · Head 2.5 · Draft 3Overlap/)
  assert.ok(await save.isDisabled())

  const altered=structuredClone(fixture.rule)
  altered.viewport[0]=940
  altered.selections[0].rectangle.bounds[0][0]=2.5
  altered.axis_ranges[0].tolerance=.125
  rulePatch(5,{[name]:altered})
  await load(packet())
  await compare()
  assert.match(await outcome.textContent(),/noneditable fixture context/)
  const viewport=outcome.locator('[data-context-diff="/viewport/0"]')
  assert.match(await viewport.textContent(),/Base 960 · Head 940/)
  assert.equal(await outcome.locator("[data-context-diff]").count(),1)
  const changed=native(["transfer-requirements","-",chart],oldBytes)
  assert.deepEqual(changed.context_changes,{"/viewport/0":{before:960,after:940,change:"changed"}})
  assert.equal(changed.proposal,null)
  assert.ok(await save.isDisabled())
  assert.equal(await capture(originalSave),oldBytes)
  assert.ok(await modal.evaluate(el=>el.scrollWidth<=el.clientWidth+1))

  const hidden={...fixture.rule,dropped_rows:1}
  rulePatch(6,{[name]:hidden})
  const privatePacket=packet()
  const hiddenCheck=JSON.parse(privatePacket.fixture_review_json).fixtures.find(f=>f.name===name)
  assert.ok(hiddenCheck.native_only.includes("dropped_rows"))
  assert.equal(hiddenCheck.expected.dropped_rows,undefined)
  await load(privatePacket)
  await compare()
  assert.match(await outcome.textContent(),/Only native review has the values for .*dropped_rows/)
  assert.match(await outcome.textContent(),/viz transfer-requirements/)
  assert.equal(await outcome.locator("[data-context-diff]").count(),0)
  const nativeOnly=native(["transfer-requirements","-",chart],oldBytes)
  assert.deepEqual(nativeOnly.context_changes,{"/dropped_rows":{before:null,after:1,change:"added"}})
  assert.equal(nativeOnly.proposal,null)
  assert.ok(await save.isDisabled())
  assert.equal(await capture(originalSave),oldBytes)

  const corrupted=structuredClone(current)
  const brokenReview=JSON.parse(corrupted.fixture_review_json)
  for(const item of brokenReview.fixtures)delete item.context_id
  corrupted.fixture_review_json=JSON.stringify(brokenReview)
  await select.setInputFiles(jsonFile(corrupted))
  await page.waitForFunction(()=>document.querySelector("#requirementTransferCandidate")?.textContent.includes("fixture review identity"))
  assert.ok(await ack.isDisabled())
  assert.ok(await save.isDisabled())

  rulePatch(7,{[name]:null})
  await load(packet())
  await compare()
  assert.match(await outcome.textContent(),/named fixture is unavailable/)
  assert.ok(await save.isDisabled())

  await load(packet([[0,1],[3,2],[4,3]]))
  await compare()
  assert.match(await outcome.textContent(),/pins different data/)
  assert.ok(await save.isDisabled())
  await load(original)
  await compare()
  assert.match(await outcome.textContent(),/newer revision/)
  assert.ok(await save.isDisabled())
  await select.setInputFiles(jsonFile({format:"not-a-studio-snapshot"}))
  await page.waitForFunction(()=>document.querySelector("#requirementTransferCandidate")?.textContent.includes("Choose a checked Studio snapshot"))
  assert.match(await candidate.textContent(),/Studio snapshot/)
  assert.equal(await start.inputValue(),"3")
  assert.equal(await reason.inputValue(),"Keep both audited slots")
  assert.equal(page.url(),baseURL)
  assert.deepEqual(pageErrors,[])
  const empty=structuredClone(fixture.rule)
  empty.selections[0].rectangle.bounds[0]=[-10,-1]
  empty.selections[0].slots=[]
  rulePatch(8,{empty_gate:empty})
  const coupledBase=packet()
  assert.equal(editField("selections/0/x_high",-4,"empty_gate").committed,10)
  const coupledHead=packet()
  await page.goto(bundle.href)
  await checked("summary")
  await page.locator("#file").setInputFiles(jsonFile(coupledBase))
  await checked(chart)
  await page.locator("#editTab").tap()
  if(!await page.locator("#fixtureReview").evaluate(section=>section.open))
    await page.locator("#fixtureReview > summary").tap()
  await page.locator('[data-fixture="empty_gate"]').getByRole("button",{name:"Edit requirement",exact:true}).tap()
  await start.fill("-2")
  await reason.fill("Keep the empty selection")
  await proposal.tap()
  assert.ok(await originalSave.isEnabled())
  const coupledNative=native(["transfer-requirements","-",chart],await capture(originalSave))
  assert.equal(coupledNative.proposal,null)
  assert.ok(coupledNative.conflicts.some(conflict=>conflict.reason==="invalid_combination"))
  await modal.locator("#requirementTransfer summary").press("Enter")
  await select.setInputFiles(jsonFile(coupledHead))
  await page.waitForFunction(()=>document.querySelector("#requirementTransferCandidate")?.textContent.includes("→ 10"))
  await compare()
  assert.equal(await outcome.getAttribute("data-status"),"failed")
  assert.match(await outcome.locator('[data-assertion-diff="'+id+'"]').textContent(),/Base -10 · Head -10 · Draft -2/)
  assert.match(await outcome.locator('[data-assertion-diff="selections/0/x_high"]').textContent(),/Base -1 · Head -4/)
  assert.ok(await save.isDisabled())
  assert.ok(await originalSave.isEnabled())
  assert.deepEqual(pageErrors,[])
  console.log("Private requirement transfer matched native proposal, preserved the original draft and blocked corrupt and conflicting inputs")
}finally{
  await browser?.close()
  rmSync(directory,{recursive:true,force:true})
}
