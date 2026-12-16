import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {fileURLToPath} from "node:url"
import {chromium} from "playwright-core"

const root=new URL("../../",import.meta.url)
execFileSync(process.execPath,["viz/build.mjs"],{cwd:fileURLToPath(root),stdio:"inherit"})
const browser=await chromium.launch({channel:"chrome",headless:true})
try{
 const page=await browser.newPage({viewport:{width:390,height:780}})
 const errors=[]
 page.on("pageerror",e=>errors.push(e.message))
 await page.goto(new URL("target/viz/viz-lang-Studio.html",root).href)
 await page.waitForFunction(()=>document.querySelector("#statusText")?.textContent.startsWith("Checked summary · "))
 await page.click("#editTab")
 await page.waitForSelector("#fieldEditor .field-row")
 assert.ok(await page.locator("#fieldEditor .field-group-head").count()>=2)
 const title=page.locator('#fieldEditor [aria-label="Chart title"]')
 await title.fill("Edited chart title")
 await page.click("#fieldEditor .field-actions button:first-child")
 await page.waitForFunction(()=>document.querySelector("#fieldEditor .field-message")?.textContent.includes("Preview ready"))
 assert.ok(await page.locator("#fieldEditor .field-change").count()>0)
 assert.match(await page.textContent("#fieldEditor .field-timings"),/Before · .*After · /)
 assert.equal(await page.locator("#chartTitle").textContent(),"Edited chart title")
 await page.click("#fieldEditor .field-actions button:nth-child(2)")
 await page.waitForFunction(()=>document.querySelector("#fieldEditor .field-message")?.textContent.includes("Changes applied"))
 assert.equal(await title.inputValue(),"Edited chart title")
 await title.fill("Draft patch")
 await page.getByLabel("Base revision").fill("7")
 const download=page.waitForEvent("download")
 await page.click("#fieldEditor .field-top button")
 const item=await download
 assert.equal(item.suggestedFilename(),"summary-edit.json")
 const patch=JSON.parse(await (await item.createReadStream()).toArray().then(parts=>Buffer.concat(parts).toString()))
 assert.equal(patch.base,7)
 assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
 assert.deepEqual(errors,[])
 console.log("Studio field editor preview, apply, export and compact layout passed")
}finally{await browser.close()}
