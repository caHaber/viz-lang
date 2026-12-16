// The browser can read and check a dense example without instantiating its
// resident chart. Hosted copies may show an image using a repository URL.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {launchChrome} from "./chrome.mjs"

const bundle=new URL(process.env.VIZ_REFERENCE_URL||"../../target/viz/viz-lang-Studio.html",import.meta.url)
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:390,height:844},isMobile:true,hasTouch:true})
  await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  const preview=page.getByRole("region",{name:"WebGPU unavailable"})
  const chart=page.locator("#plot")
  const requests=[]
  page.on("request",request=>{if(/^https?:/.test(request.url()))requests.push(new URL(request.url()).pathname)})
  const waitForUnavailable=async()=>{
    await preview.waitFor()
    await page.waitForFunction(()=>document.querySelector("#statusText").textContent.startsWith("Source checked"))
    assert.equal(await chart.getAttribute("data-renderer"),null)
    assert.ok(await page.isDisabled("#png"))
    assert.ok(await page.isDisabled("#compute"))
    assert.ok(await page.getByRole("button",{name:/in Canvas/}).isVisible())
  }
  await page.goto(bundle.href+"#summary")
  await page.locator('#plot[data-renderer="Canvas 2D"]').waitFor()
  await page.selectOption("#mobileMenu","braid")
  await waitForUnavailable()
  assert.match(await page.inputValue("#editor"),/max_readback 0\.bytes/)
  assert.equal(await preview.locator("img").count(),0)
  assert.match(await preview.textContent(),/Live plot unavailable/)
  assert.deepEqual(requests,[],"the offline fallback must not request previews")
  await page.getByRole("button",{name:"Open Line 3D in Canvas"}).click()
  await page.locator('#plot[data-renderer="Canvas 2D"]').waitFor()
  assert.equal(await preview.count(),0)
  assert.equal(await page.inputValue("#mobileMenu"),"coil")

  const hosted="https://viz.test/repo/viz-lang-Studio.html"
  await page.route("https://viz.test/repo/**",route=>{
    const path=new URL(route.request().url()).pathname
    if(path.endsWith("viz-lang-Studio.html")){
      return route.fulfill({contentType:"text/html",body:readFileSync(bundle)})
    }
    if(path.endsWith("/preview/linked.webp")||path.endsWith("/preview/spiral.png")){
      const file=path.split("/").at(-1)
      const image=readFileSync(new URL("../../docs/preview/"+file,import.meta.url))
      return route.fulfill({contentType:file.endsWith(".webp")?"image/webp":"image/png",body:image})
    }
    return route.fulfill({status:404,body:"Preview not found"})
  })
  await page.goto(hosted+"#braid")
  await waitForUnavailable()
  const image=preview.getByRole("img",{name:"Preview of Braided field"})
  await image.evaluate(image=>image.decode())
  await preview.getByRole("heading",{name:"Static preview"}).waitFor()
  assert.ok(requests.includes("/repo/preview/linked.webp"))
  assert.ok(!requests.includes("/repo/preview/linked.png"),"modern preview avoids the much larger PNG")
  await page.selectOption("#mobileMenu","spiral")
  const fallback=preview.getByRole("img",{name:"Preview of Spiral arms"})
  await fallback.waitFor()
  await page.waitForFunction(()=>document.querySelector(".availability-preview img")?.currentSrc.endsWith("/spiral.png"))
  await fallback.evaluate(image=>image.decode())
  assert.deepEqual(requests.filter(path=>path.includes("/spiral.")),["/repo/preview/spiral.webp","/repo/preview/spiral.png"])
  await page.selectOption("#mobileMenu","interference")
  await page.waitForFunction(()=>document.querySelector("#chartTitle").textContent==="Interference" &&
    !document.querySelector(".availability-preview img"))
  await waitForUnavailable()
  await preview.getByRole("heading",{name:"Live plot unavailable"}).waitFor()
  assert.deepEqual(errors,[])
  console.log("Studio WebGPU availability, offline source, relative hosted previews and Canvas navigation passed")
}finally{await browser.close()}
