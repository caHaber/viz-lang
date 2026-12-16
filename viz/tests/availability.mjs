// A browser without WebGPU can check and download source without a plot.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {launchChrome} from "./chrome.mjs"

const bundle=new URL(process.env.VIZ_REFERENCE_URL||"../../target/viz/viz-lang-Studio.html",import.meta.url)
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:390,height:844},isMobile:true,hasTouch:true,acceptDownloads:true})
  await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  const errors=[],requests=[]
  page.on("pageerror",error=>errors.push(error.message))
  page.on("request",request=>{if(/^https?:/.test(request.url()))requests.push(new URL(request.url()).pathname)})
  const chart=page.locator("#plot")
  const warning=chart.getByRole("alert")
  const waitForUnavailable=async(prefix)=>{
    await warning.waitFor()
    await page.waitForFunction(prefix=>document.querySelector("#statusText").textContent.startsWith(prefix),prefix)
    assert.match(await warning.textContent(),/WebGPU/i)
    assert.equal(await chart.locator("canvas,img,svg").count(),0)
    assert.equal(await chart.getAttribute("data-renderer"),null)
    assert.ok(await page.isDisabled("#png"))
    assert.ok(await page.isEnabled("#compute"))
  }
  await page.goto(bundle.href+"#summary")
  await waitForUnavailable("Checked summary")
  await page.selectOption("#mobileMenu","braid")
  await waitForUnavailable("Source checked")
  const source=await page.inputValue("#editor")
  assert.match(source,/max_readback 0\.bytes/)
  const [saved]=await Promise.all([
    page.waitForEvent("download"),page.locator("#downloadSource").tap(),
  ])
  assert.equal(readFileSync(await saved.path(),"utf8"),source)
  await page.locator("#compute").tap()
  await page.locator("#inspector").waitFor()
  assert.match(await page.textContent("#inspectBody"),/Semantic graph/)
  await page.locator("#closeInspector").tap()
  await page.selectOption("#mobileMenu","coil")
  await waitForUnavailable("Checked coil")
  assert.deepEqual(requests,[])
  assert.deepEqual(errors,[])
  console.log("Studio reports missing WebGPU with no plot and keeps source checks, downloads and inspection")
}finally{await browser.close()}
