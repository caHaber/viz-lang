import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {launchChrome} from "./chrome.mjs"

// The page should be fully usable from disk with no server or WebGPU.
const url=new URL(process.env.VIZ_ARCHITECTURE_URL??"../../target/viz/viz-lang-Architecture.html",import.meta.url)
const browser=await launchChrome()
const check=async width=>{
  const mobile=width<500
  const errors=[],requests=[]
  const page=await browser.newPage({viewport:{width,height:mobile?805:900},hasTouch:mobile,isMobile:mobile,acceptDownloads:true})
  await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  page.on("request",req=>{if(/^https?:/.test(req.url()))requests.push(req.url())})
  page.on("pageerror",e=>errors.push(e.message))
  const el=id=>page.locator("#architecture"+id)
  const use=async locator=>mobile?locator.tap():locator.click()
  const save=async (control,extension)=>{
    const started=page.waitForEvent("download")
    await use(el(control))
    const d=await started
    assert.ok(d.suggestedFilename().endsWith(extension))
    const raw=readFileSync(await d.path(),"utf8")
    await d.delete()
    return raw
  }
  const open=async name=>{
    if(name)await use(page.locator('[data-arch="architecture-'+name+'"]'))
    const key="architecture"+(name?"-"+name:"")
    await page.waitForSelector('#architectureStudy[data-ready="true"][data-study="'+key+'"]')
    assert.equal(await page.locator('[data-arch="'+key+'"]').getAttribute("aria-current"),"page")
    assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true)
    assert.ok(await el("Error").isHidden())
    assert.equal(await page.locator("#architecturePlot [tabindex='0']").count(),1)
  }
  await page.goto(url.href)
  await open("")
  assert.equal(await el("Label").textContent(),"Checked graph")
  const current=page.locator("#architecturePlot [tabindex='0']")
  await current.press("ArrowRight")
  assert.equal(await el("Label").textContent(),"Rust")
  await current.press("Home")
  assert.equal(await el("Label").textContent(),".viz source")
  await use(el("Next"))
  await use(el("Previous"))
  assert.equal(await el("Label").textContent(),".viz source")
  await open("review")
  await current.press("End")
  assert.match(await el("Note").textContent(),/cycle/)
  await open("population")
  assert.match(await el("Counts").textContent(),/2,401/)
  const svg=await save("SaveSvg",".svg")
  const svgInfo=await page.evaluate(s=>{
    const doc=new DOMParser().parseFromString(s,"image/svg+xml")
    return [doc.querySelectorAll("parsererror,script").length,doc.querySelectorAll(".arch-ribbon").length]
  },svg)
  assert.deepEqual(svgInfo,[0,6])
  await open("dependencies")
  await use(page.locator("#architecturePlot [aria-label='charts → geometry']"))
  assert.ok(await el("Neighbors").locator("li").count()>1)
  assert.match(await el("Neighbors").textContent(),/braid/)
  await use(el("Edit"))
  const firstSource=await el("Source").inputValue(),firstData=await el("Data").inputValue()
  assert.match(firstSource,/matrix\(/)
  assert.equal(await save("SaveSource",".viz"),firstSource)
  assert.deepEqual(JSON.parse(await save("SaveData",".json")),JSON.parse(firstData))
  const invalid=JSON.parse(firstData)
  invalid.rows.push(invalid.rows[0])
  await el("Data").fill(JSON.stringify(invalid))
  const last=await el("Plot").innerHTML()
  await use(el("Run"))
  await page.waitForFunction(()=>!document.querySelector("#architectureError").hidden)
  assert.match(await el("Error").textContent(),/duplicate matrix cell/)
  assert.equal(await el("Plot").innerHTML(),last)
  await el("Source").fill(firstSource.replace(/\bmatrix\(/,"flow("))
  await el("Data").fill('{"categories":["Input","<text>","Output"],"rows":[[0,1,1],[1,2,1]]}')
  await use(el("Run"))
  await page.waitForFunction(()=>document.querySelector("#architectureKind").textContent.startsWith("Flowchart"))
  assert.ok(await el("Error").isHidden())
  assert.equal(await el("Plot").locator("text").filter({hasText:"<text>"}).count(),1)
  assert.match(await save("SaveSvg",".svg"),/&lt;text&gt;/)
  await open("population")
  await open("dependencies")
  await page.waitForFunction(()=>document.querySelector("#architectureKind").textContent.startsWith("Flowchart"))
  await use(el("Reset"))
  await page.waitForFunction(()=>document.querySelector("#architectureKind").textContent.startsWith("Dependency matrix"))
  assert.equal(await el("Source").inputValue(),firstSource)
  assert.equal(await el("Data").inputValue(),firstData)
  assert.deepEqual(errors,[])
  if(url.protocol==="file:")assert.deepEqual(requests,[])
  await page.close()
}
try{
  for(const width of [1366,320])await check(width)
  console.log("Architecture diagrams passed desktop and phone checks for navigation, private edits, rejection, keyboard, touch, and exports")
}finally{await browser.close()}
