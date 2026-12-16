// End-to-end coverage of the checked flight-log charts, standalone export
// and Studio proposals. Set VIZ_BIN to verify the native CSS-pixel layout.
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {readFileSync,rmSync,mkdtempSync} from "node:fs"
import {join,resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {createRuntime} from "../web/engine.js"
import {launchChrome} from "./chrome.mjs"

const build=resolve("target/viz"),sourceFile=resolve("viz/examples/flight-notes.viz")
const source=readFileSync(sourceFile,"utf8")
const flight=JSON.parse(readFileSync("viz/examples/aircraft/coastal.json"))
const wasm=join(build,"viz.wasm")
const runtime=await createRuntime(readFileSync(wasm),{compute:"wasm"})
const {compiler}=runtime
const work=mkdtempSync(resolve("target/motion-test-"))
const exported=join(work,"coastal_height.html")
const binary=process.env.VIZ_BIN&&resolve(process.env.VIZ_BIN)
const pageAddress=process.env.VIZ_MOTION_URL??pathToFileURL(join(build,"viz-lang-Motion.html")).href
const checked=(...args)=>JSON.parse(execFileSync(binary,args,{
  env:{PATH:"",HOME:work,VIZ_WASM:wasm},encoding:"utf8",cwd:work,
}))
const browser=await launchChrome()
const errors=[]
function record(page){
  page.on("pageerror",error=>errors.push(error.message))
  page.setDefaultTimeout(25_000)
}
async function checkBrowser(width){
  const mobile=width<500
  const page=await browser.newPage({viewport:{width,height:850},hasTouch:mobile,isMobile:mobile})
  record(page)
  const address=new URL(pageAddress)
  address.searchParams.set("t",String(9/33))
  await page.goto(address.href)
  await page.waitForSelector('#motionStudy[data-ready="true"]')
  const overlay=field=>page.locator("#"+field+"Plot canvas[role=img]")
  const click=id=>mobile?page.tap("#"+id):page.click("#"+id)
  const state=async index=>{
    const {position,airspeed,t}=flight.rows[index]
    const format=n=>n.toLocaleString("en-US",{minimumFractionDigits:2,maximumFractionDigits:2})
    assert.equal(await page.getAttribute("#motionStudy","data-selected"),String(index))
    assert.equal(await page.inputValue("#motionTime"),String(index))
    assert.equal(await page.textContent("#motionElapsed"),t+" s")
    assert.equal(await page.textContent("#motionHeight"),format(position[2]))
    assert.equal(await page.textContent("#motionAirspeed"),format(airspeed))
    for(const id of ["heightStudio","airspeedStudio","motionInstruments"]){
      const target=new URL(await page.getAttribute("#"+id,"href"),page.url())
      assert.equal(Number(target.searchParams.get("t")),t/flight.rows.at(-1).t)
    }
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  }
  await state(9)
  const top=()=>page.locator("#heightPlot").evaluate(e=>e.offsetTop)
  const y=await top()
  assert.match(await overlay("height").getAttribute("aria-description"),/Highest.*10.*Lowest.*27/)
  assert.match(await overlay("airspeed").getAttribute("aria-description"),/Fastest.*11/)
  await click("toFastest")
  await state(10)
  await click("toLowest")
  await state(26)
  assert.equal(await top(),y,"a change in the number of digits must not move the plot")
  await click("motionNext")
  await state(27)
  await click("motionBack")
  await state(26)
  await page.locator("#motionTime").press("Home")
  await state(0)
  assert.ok(await page.isDisabled("#motionBack"))
  await click("motionPlay")
  await page.waitForFunction(()=>Number(document.getElementById("motionTime").value)>0)
  await click("motionPlay")
  assert.equal(await page.getAttribute("#motionStudy","data-playing"),"false")
  await state(Number(await page.inputValue("#motionTime")))
  await page.locator("#motionTime").press("End")
  assert.ok(await page.isDisabled("#motionNext"))
  await click("motionPlay")
  await state(0)
  await click("toHighest")
  assert.equal(await page.getAttribute("#motionStudy","data-playing"),"false")
  await state(9)
  await click("motionReverse")
  assert.equal(await page.getAttribute("#motionReverse","aria-pressed"),"true")
  await click("motionPlay")
  await page.waitForFunction(()=>Number(document.getElementById("motionTime").value)<9)
  await click("toFastest")
  await state(10)
  assert.equal(await page.getAttribute("#motionStudy","data-playing"),"false")
  await page.locator("#motionTime").press("Home")
  await click("motionPlay")
  await state(flight.rows.length-1)
  await click("toHighest")
  await click("motionReverse")
  await state(9)
  await page.emulateMedia({reducedMotion:"reduce"})
  await page.waitForFunction(()=>document.querySelector("#motionPolicy").textContent.includes("Reduced motion"))
  await overlay("height").press("ArrowRight")
  await state(9) // inspect without pinning
  await overlay("height").press("Enter")
  await state(0)
  await overlay("airspeed").press("ArrowRight")
  await overlay("airspeed").press("ArrowRight")
  await overlay("airspeed").press("Space")
  await state(1)
  await overlay("height").press("Escape")
  assert.equal(await page.getAttribute("#motionStudy","data-selected"),"")
  for(const field of ["height","airspeed"]){
    assert.match(await page.locator("#"+field+"Plot [role=status]").last().textContent(),/cleared/)
  }
  await click("toFastest")
  await page.setViewportSize({width:mobile?375:1040,height:800})
  await state(10)
  if(!mobile){
    await click("heightStudio")
    await page.waitForFunction(()=>document.getElementById("statusText")?.textContent.startsWith("Checked coastal_height"))
    await page.waitForSelector("#toMotion:not([hidden])")
    assert.equal(await page.inputValue("#flightRecord"),"10")
    await page.locator("#flightRecord").press("ArrowRight")
    assert.match(await page.locator("#plot [role=status]").last().textContent(),/154/)
    await page.click("#toMotion")
    await page.waitForSelector('#motionStudy[data-ready="true"]')
    await state(11)
    await click("motionInstruments")
    await page.waitForSelector('.workspace[data-scene="coastal"][data-ready="true"]')
    const target=new URL(await page.getAttribute("#flightNotes","href"),page.url())
    assert.equal(Number(target.searchParams.get("t")),11/33)
    await page.click("#flightNotes")
    await page.waitForSelector('#motionStudy[data-ready="true"]')
    await state(11)
    await click("airspeedStudio")
    await page.waitForFunction(()=>document.getElementById("statusText")?.textContent.startsWith("Checked coastal_airspeed"))
    await page.click("#editTab")
    const group=page.locator(".field-group-head").filter({hasText:"Interaction"})
    if(await group.getAttribute("aria-expanded")==="false")await group.click()
    const edit=page.getByLabel("Selection, callouts and animation",{exact:true})
    assert.equal(await edit.evaluate(e=>e.tagName),"TEXTAREA")
    const original=await edit.inputValue()
    assert.match(original,/Fastest[\s\S]*420 ms linear/)
    await edit.fill(original.replace("420 ms","0 ms"))
    const preview=page.getByRole("button",{name:"Preview changes"})
    await preview.click()
    await page.waitForFunction(()=>document.querySelector(".field-message")?.textContent.includes("E_INTERACTION"))
    assert.ok(await page.getByRole("button",{name:"Apply changes"}).isDisabled())
    await edit.fill(original.replace("Fastest","Top speed").replace("420 ms linear","200 ms smoothstep"))
    await preview.click()
    await page.waitForFunction(()=>document.querySelector(".field-message")?.textContent.includes("Preview ready"))
    assert.match(await page.locator("#plot canvas[role=img]").getAttribute("aria-description"),/Top speed/)
    assert.ok(await page.locator("#instrumentLinks").isHidden(),"a private draft cannot claim a public clock")
  }
  await page.close()
}
async function checkExport(){
  const page=await browser.newPage({viewport:{width:390,height:844},isMobile:true,hasTouch:true,acceptDownloads:true})
  record(page)
  const requests=[]
  page.on("request",r=>{if(/^https?:/.test(r.url()))requests.push(r.url())})
  await page.goto(pathToFileURL(exported).href)
  await page.waitForFunction(()=>!document.getElementById("save").disabled||document.getElementById("plot-error").textContent)
  assert.equal(await page.textContent("#plot-error"),"")
  const canvas=page.locator('#stage canvas[role=img]')
  assert.match(await canvas.getAttribute("aria-label"),/pins/)
  const png=async()=>{
    const download=page.waitForEvent("download")
    await page.click("#save")
    return readFileSync(await (await download).path())
  }
  const initial=await png()
  await canvas.press("ArrowRight")
  await canvas.press("Enter")
  await canvas.press("ArrowRight")
  await canvas.press("Enter")
  const moving=await png()
  assert.notDeepEqual(moving,initial)
  await page.waitForTimeout(500)
  assert.deepEqual(await png(),moving,"export paints the settled selection immediately")
  assert.deepEqual(requests,[])
  await page.close()
}
try{
  for(const [field,easing] of [["height","smoothstep"],["airspeed","linear"]]){
    const name="coastal_"+field
    const data=join(build,"gallery-data",name+".json")
    const rows=JSON.parse(readFileSync(data))
    assert.deepEqual(rows,flight.rows.map(row=>[row.t,field==="height"?row.position[2]:row.airspeed]))
    const chart=runtime.bind(source,name,rows)
    const scene=runtime.layout(chart,960,560)
    assert.equal(chart.interaction.animation.easing,easing)
    assert.equal(scene.hits.length,rows.length)
    if(binary){
      const native=checked("plot",sourceFile,name,data)
      assert.deepEqual(native.interaction,chart.interaction)
      assert.deepEqual(native.timeline,{period_ms:1000,frames:rows.length,gaps:0,
        duration:rows.at(-1)[0]-rows[0][0]})
      assert.deepEqual(chart.frame_times,rows.map(row=>row[0]))
      assert.deepEqual(native.geometry.callouts,scene.callouts)
      if(field==="height")assert.equal(checked("web",sourceFile,name,data,exported).id,native.id)
    }
    const graph=compiler.graph(source,name)
    assert.equal(graph.nodes["interaction/animation"].metadata.symbol,"std::geometry::ease_"+easing)
    const control=compiler.fields(source,name).find(f=>f.id==="interaction/declaration")
    const edit=value=>({id:control.id,hash:control.hash,value})
    const changed=compiler.preview(source,name,[edit(control.value.replace("420 ms","200 ms"))])
    const groups=compiler.graph(changed.source,name).dependency_groups
    for(const [id,group] of Object.entries(graph.dependency_groups))
      assert.equal(group.key!==groups[id].key,id==="presentation")
    assert.throws(()=>compiler.preview(changed.source,name,[edit("")]))
    assert.throws(()=>compiler.preview(source,name,[edit("animate selection 0 ms linear;")]))
  }
  for(const width of [1280,320])await checkBrowser(width)
  if(binary)await checkExport()
  assert.deepEqual(errors,[])
  console.log("Flight log passed two-axis selection, playback, private guards, keyboard, phone and cross-page time"+(binary?", native coordinates and settled offline PNG":""))
}finally{
  await browser.close()
  runtime.destroy()
  rmSync(work,{recursive:true,force:true})
}
