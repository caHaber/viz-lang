import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const override=process.env.VIZ_GUIDE_STUDIO_URL??"target/viz/viz-lang-Studio.html"
const address=URL.canParse(override)?override:pathToFileURL(resolve(override)).href
const source=`pub chart guide_entry(x: f64, y: f64) {
    missing gap;
    title "Guide field check";
    axes "Distance", "Depth";
    units "km", "m";
    interact select;
    rule "Threshold" at y(0.0);
    region "Window" at x(-1.0, 2.0);
    scatter(x, y) as "Reading";
}
`
const brushSource=`pub chart brush_entry(x: f64, y: f64) {
    missing gap;
    title "Brush field check";
    axes "Distance", "Depth";
    units "km", "m";
    region "Window" at x(-1.0, 2.0);
    region "Survey" at x(0.0, 3.0);
    interact brush "Window" step 0.5;
    scatter(x, y) as "Reading";
}
`
const data=[[-2,-3],[-1,2],[0,1],[1,3],[2,4],[3,5]]
const packet=(name,text)=>({name,mimeType:"text/plain",buffer:Buffer.from(text)})
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:390,height:844},isMobile:true,hasTouch:true,acceptDownloads:true})
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  page.setDefaultTimeout(20_000)
  await page.goto(new URL("#quartiles",address).href)
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter,"Guide authoring preview requires WebGPU")
  if(adapter.software)assert.equal(process.env.VIZ_ALLOW_SOFTWARE_GPU,"1")
  await page.locator("#plot[data-renderer]").waitFor()
  await page.locator("#file").setInputFiles([packet("guides.viz",source),packet("rows.json",JSON.stringify(data))])
  await page.waitForFunction(()=>document.querySelector("#statusText").textContent.startsWith("Checked guide_entry ·"))
  await page.locator("#editTab").tap()
  const group=page.locator(".field-group-head").filter({hasText:"Guides"})
  await group.tap()
  const field=id=>page.locator(`[data-field="${id}"]`)
  const position=field("interaction/guide/0/start")
  const label=field("interaction/guide/0/label")
  const axis=field("interaction/guide/0/axis")
  const upper=field("interaction/guide/1/end")
  const preview=page.getByRole("button",{name:"Preview changes",exact:true})
  const apply=page.getByRole("button",{name:"Apply changes",exact:true})
  const exportPatch=page.getByRole("button",{name:/Export patch/})
  const overlay=page.locator("#plot canvas[role=img]")
  const message=()=>page.locator(".field-message")
  const waitMessage=pattern=>page.waitForFunction(pattern=>
    new RegExp(pattern,"i").test(document.querySelector(".field-message")?.textContent),pattern.source)
  // A sighted person must see why Export patch is disabled: an invalid guide
  // or brush field shows an accent border and a short reason, and a status
  // line names the field.
  const accent=await page.evaluate(()=>{
    const probe=document.createElement("i");probe.style.color="var(--accent)";document.body.append(probe)
    const color=getComputedStyle(probe).color;probe.remove();return color
  })
  const invalidState=control=>control.evaluate(input=>{
    const reason=document.getElementById(input.getAttribute("aria-errormessage"))
    return {invalid:input.getAttribute("aria-invalid"),border:getComputedStyle(input).borderTopColor,
      reason:reason&&reason.checkVisibility()?reason.textContent:null,
      summary:document.querySelector(".field-invalid").textContent}
  })
  const assertInvalid=async(control,reason,summary)=>{
    assert.deepEqual(await invalidState(control),{invalid:"true",border:accent,reason,summary})
    assert.ok(await exportPatch.isDisabled())
  }
  const assertValid=async control=>{
    const state=await invalidState(control)
    assert.deepEqual([state.invalid,state.reason,state.summary],[null,null,""])
    assert.notEqual(state.border,accent)
  }
  assert.equal(await position.getAttribute("step"),"any")
  assert.equal(await upper.inputValue(),"2")
  await assertValid(position)
  await position.fill("")
  await assertInvalid(position,"Enter a number.","Export patch is disabled until Position · Threshold is valid.")
  await preview.press("Enter")
  await waitMessage(/field value must be a number|expected a finite guide coordinate/)
  assert.ok(await apply.isDisabled())
  assert.match(await overlay.getAttribute("aria-description"),/Threshold rule · Depth \(m\) · at 0/)

  // A finite IEEE signed zero is a real edit, and units follow the changed axis.
  await position.evaluate(input=>{
    input.value="1e-9999"
    input.dispatchEvent(new Event("input",{bubbles:true}))
  })
  await assertInvalid(position,"Rounds to 0 in f64. Enter 0 or a larger magnitude.",
    "Export patch is disabled until Position · Threshold is valid.")
  await upper.fill("")
  await assertInvalid(upper,"Enter a number.",
    "Export patch is disabled until Position · Threshold and End · Window are valid.")
  await upper.fill("2")
  await position.fill("0")
  assert.ok(await preview.isDisabled())
  await position.fill("-0")
  assert.ok(await preview.isEnabled(),"a sign-only zero change is a field edit")
  await label.fill("Datum")
  await axis.selectOption("x")
  await assertValid(position)
  await preview.tap()
  await waitMessage(/Preview ready/)
  assert.match(await overlay.getAttribute("aria-description"),/Datum rule · Distance \(km\) · at -0/)
  assert.match(await page.locator(".field-preview-info").textContent(),/0 → -0/)
  const downloaded=page.waitForEvent("download")
  await exportPatch.press("Enter")
  const download=await downloaded
  const json=readFileSync(await download.path(),"utf8")
  await download.delete()
  assert.match(json,/"value":\s*-0\.0/)
  const edits=JSON.parse(json).fields.guide_entry
  const signed=edits.find(edit=>edit.id==="interaction/guide/0/start")
  assert.ok(Object.is(signed.value,-0))
  assert.match(signed.hash,/^[a-f0-9]{64}$/)
  await apply.tap()
  await waitMessage(/Changes applied/)
  assert.equal(await position.inputValue(),"-0")
  assert.match(await overlay.getAttribute("aria-description"),/Datum rule · Distance \(km\) · at -0/)

  // A region reversal is a compiler rejection even for a local patch export.
  await upper.fill("-2")
  await preview.tap()
  await waitMessage(/region bounds must be strictly ascending/)
  assert.ok(await apply.isDisabled())
  assert.match(await overlay.getAttribute("aria-description"),/Window region · Distance \(km\) · from -1 to 2/)
  await exportPatch.press("Enter")
  assert.match(await message().textContent(),/region bounds must be strictly ascending/)
  await upper.fill("2")

  const interactionGroup=page.locator(".field-group-head").filter({hasText:"Interaction"})
  if(await interactionGroup.getAttribute("aria-expanded")==="false")await interactionGroup.tap()
  const interaction=field("interaction/declaration")
  const before=await interaction.inputValue()
  await interaction.fill(before.replace(/region "Window" at x\([^)]*\);/,'region "Window" at x(-1.0);'))
  await preview.press("Enter")
  await waitMessage(/guide coordinates|expected|E_PARSE/)
  assert.ok(await apply.isDisabled())
  assert.match(await overlay.getAttribute("aria-description"),/Window region .* from -1 to 2/)

  await page.locator("#sourceTab").tap()
  assert.match(await page.locator("#editor").inputValue(),/rule "Datum" at x\(-0(?:\.0)?\);/)

  // Brush fields get the guide checks: an empty or zero step is invalid and
  // blocks export, and a preview names each changed field and value.
  await page.locator("#file").setInputFiles([packet("brush.viz",brushSource),packet("rows.json",JSON.stringify(data))])
  await page.waitForFunction(()=>document.querySelector("#statusText").textContent.startsWith("Checked brush_entry ·"))
  await page.locator("#editTab").tap()
  if(await group.getAttribute("aria-expanded")==="false")await group.tap()
  const step=field("interaction/brush/step")
  const region=field("interaction/brush/label")
  assert.equal(await step.inputValue(),"0.5")
  // The smallest step spans one f64 gap below the region's end at 2.0, 2^-52.
  for(const [text,reason] of [["","Enter a number."],["0","Enter at least 2.220446049250313e-16."]]){
    await step.fill(text)
    await assertInvalid(step,reason,"Export patch is disabled until Brush step is valid.")
  }
  await step.fill("0.25")
  await assertValid(step)
  await preview.tap()
  await waitMessage(/Preview ready/)
  assert.match(await page.locator(".field-preview-info").textContent(),/Brush step0\.5 → 0\.25/)
  await page.getByRole("button",{name:"Discard",exact:true}).tap()
  await waitMessage(/Preview discarded/)
  await region.selectOption("Survey")
  await preview.tap()
  await waitMessage(/Preview ready/)
  assert.match(await page.locator(".field-preview-info").textContent(),/Brush regionWindow → Survey/)
  assert.deepEqual(errors,[])
  console.log("Studio guide and brush fields passed checked preview, signed-zero patch, apply, region diagnostics and brush validation")
}finally{await browser.close()}
