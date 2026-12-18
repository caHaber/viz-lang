import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome} from "./chrome.mjs"

const root=new URL("../../",import.meta.url)
const override=process.env.VIZ_ARROW_REVIEW_STUDIO
const bundle=override?(URL.canParse(override)?override:pathToFileURL(resolve(override)).href):
  new URL("target/viz/viz-lang-Studio.html",root).href
const fixture=name=>({name:"local-"+name+".arrows",mimeType:"application/vnd.apache.arrow.stream",
  buffer:readFileSync(new URL("arrow/fixtures/"+name+".arrows",root))})
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:320,height:700},isMobile:true,hasTouch:true})
  page.setDefaultTimeout(18_000)
  const requests=[],errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  page.on("request",request=>requests.push(request.url()))
  await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await page.goto(bundle+"#envelope")
  await page.locator("#plot [data-webgpu-error]").waitFor()
  assert.equal(await page.locator("#plot canvas").count(),0)
  await page.locator("#dataTab").tap()
  const url=page.url(),source=await page.locator("#editor").inputValue(),requestCount=requests.length
  await page.locator("#reviewArrow").tap()
  const dialog=page.locator("#arrowReview"),result=page.locator("#arrowReviewResult")
  const key=dialog.getByRole("textbox",{name:"Key column (optional)"})
  const sample=dialog.getByRole("button",{name:"Try the sample"})
  const wait=pattern=>page.waitForFunction(source=>
    new RegExp(source).test(document.querySelector("#arrowReviewStatus").textContent),pattern.source)
  assert.equal(await key.inputValue(),"")
  await sample.tap()
  await wait(/aligned rows/)
  assert.match(await result.textContent(),/Rows added at end/)
  await key.fill("station")
  assert.ok(await result.isHidden())
  await sample.tap()
  await wait(/matched by key/)
  assert.match(await result.textContent(),/Rows reordered/)
  assert.match(await result.textContent(),/\[0,0,4\]/)
  assert.doesNotMatch(await result.textContent(),/B-12|H-06|900719925474099[23]/)
  await key.fill("temperature")
  await sample.tap()
  await wait(/signed integer or UTF-8/)
  assert.ok(await result.isHidden())
  await key.fill("private-unknown-key")
  await sample.tap()
  await wait(/lacks the requested key column/)
  assert.doesNotMatch(await dialog.locator("#arrowReviewStatus").textContent(),/private-unknown-key/)

  await key.fill("sample_id")
  await dialog.locator("#arrowReviewBefore").setInputFiles(fixture("buoy-before"))
  await dialog.locator("#arrowReviewAfter").setInputFiles(fixture("buoy-after"))
  await dialog.getByRole("button",{name:"Compare files"}).tap()
  await wait(/matched by key/)
  const count=label=>result.locator("dt").filter({hasText:new RegExp("^"+label+"$")})
    .locator("xpath=following-sibling::dd[1]").textContent()
  assert.equal(await count("Keys added"),"2")
  assert.equal(await count("Keys removed"),"1")
  assert.equal(await count("Rows reordered"),"0")
  assert.ok(await dialog.evaluate(node=>node.scrollWidth<=node.clientWidth))
  await dialog.getByRole("button",{name:"Close"}).tap()
  assert.equal(page.url(),url)
  assert.equal(await page.locator("#editor").inputValue(),source)
  assert.equal(requests.length,requestCount)
  assert.deepEqual(errors,[])
  await page.close()
  console.log("Studio keyed Arrow review works on a phone without WebGPU or network requests")
}finally{await browser.close()}
