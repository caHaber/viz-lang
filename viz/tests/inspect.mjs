// End to end coverage for the Studio execution inspector and Arrow-backed run.
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {readFileSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {chromium} from "playwright-core"

const root=new URL("../../",import.meta.url)
execFileSync(process.execPath,["viz/build.mjs"],{cwd:fileURLToPath(root),stdio:"inherit"})
const browser=await chromium.launch({channel:"chrome",headless:true})
try{
  const page=await browser.newPage()
  await page.goto(new URL("target/viz/viz-lang-Studio.html",root).href)
  await page.waitForFunction(()=>document.querySelector("#statusText")?.textContent.startsWith("Checked summary · "))
  const upload=async(...files)=>page.setInputFiles("#file",files)
  const source=readFileSync(new URL("viz/examples/normalize.viz",root))
  const arrow=readFileSync(new URL("arrow/fixtures/normalized.arrows",root))
  await upload({name:"normalize.viz",mimeType:"text/plain",buffer:source},
    {name:"normalized.arrows",mimeType:"application/octet-stream",buffer:arrow})
  await page.waitForFunction(()=>document.querySelector("#statusText")?.textContent.startsWith("Checked terrain · "))
  assert.equal(await page.getAttribute("#plot","data-renderer"),"WebGPU")
  await page.click("#compute")
  await page.waitForSelector("#inspector[open]")
  await page.waitForFunction(()=>document.querySelector("#inspectBody")?.textContent.includes("Bounds metadata"))
  const details=await page.textContent("#inspectBody")
  assert.match(details,/stages/i)
  assert.match(details,/Upload: 28,812 B/)
  assert.match(details,/Coordinate readback: 0 B/)
  assert.match(details,/Bounds metadata: 32 B/)
  await page.click("#closeInspector")
  await page.click("#dataTab")
  assert.equal(await page.getAttribute("#editor","readonly"),"")
  assert.match(await page.inputValue("#editor"),/Arrow IPC/)
  const saved=page.waitForEvent("download")
  await page.click("#downloadSource")
  const item=await saved
  assert.equal(item.suggestedFilename(),"normalized.arrows")
  assert.deepEqual(readFileSync(await item.path()),arrow)
  await item.delete()
  await upload({name:"sample.json",mimeType:"application/json",buffer:Buffer.from("[[0,1],[1,2],[2,3]]")})
  await page.waitForFunction(()=>document.getElementById("editor")?.value.includes("[[0,1],[1,2],[2,3]]"))
  assert.equal(await page.locator("#editor").evaluate(el=>el.readOnly),false)
  assert.deepEqual(JSON.parse(await page.inputValue("#editor")),[[0,1],[1,2],[2,3]])
  console.log("Studio inspector · Arrow upload, telemetry, original save and JSON restore")
}finally{await browser.close()}
