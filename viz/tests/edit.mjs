import {buildStandalone} from "./build.mjs"
import assert from "node:assert/strict"
import {fileURLToPath} from "node:url"
import {launchChrome} from "./chrome.mjs"
import {palettes} from "../web/palettes.js"

const root=new URL("../../",import.meta.url)
buildStandalone()
const browser=await launchChrome()
try{
 const page=await browser.newPage({viewport:{width:390,height:780}})
 const errors=[]
 page.on("pageerror",e=>errors.push(e.message))
 await page.goto(new URL("target/viz/viz-lang-Studio.html",root).href)
 await page.waitForFunction(()=>document.querySelector("#statusText")?.textContent.startsWith("Checked summary · "))
 await page.click("#editTab")
 await page.waitForSelector("#fieldEditor .field-row")
 assert.ok(await page.locator("#fieldEditor .field-group-head").count()>=2)
 // Intent: the base revision number in the Edit header reads in the same ink
 // on paper as the field inputs, in every Studio palette.
 const rgb=hex=>`rgb(${[1,3,5].map(i=>parseInt(hex.slice(i,i+2),16)).join(", ")})`
 const inkOnPaper=key=>({color:rgb(palettes[key][4]),background:rgb(palettes[key][6])})
 const colours=control=>control.evaluate(n=>{const s=getComputedStyle(n);return {color:s.color,background:s.backgroundColor}})
 const revision=page.getByLabel("Base revision")
 const title=page.locator('#fieldEditor [aria-label="Chart title"]')
 for(const key of [...Object.keys(palettes),"coast"]){
  await page.click(`#palette [data-theme=${key}]`)
  assert.deepEqual(await colours(revision),inkOnPaper(key),"Base revision in "+key)
  assert.deepEqual(await colours(title),inkOnPaper(key),"Chart title in "+key)
 }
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
 await revision.fill("7")
 const download=page.waitForEvent("download")
 await page.click("#fieldEditor .field-top button")
 const item=await download
 assert.equal(item.suggestedFilename(),"summary-edit.json")
 const patch=JSON.parse(await (await item.createReadStream()).toArray().then(parts=>Buffer.concat(parts).toString()))
 assert.equal(patch.base,7)
 assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
 await page.selectOption("#mobileMenu","normalize")
 await page.waitForFunction(()=>document.querySelector("#statusText")?.textContent.startsWith("Checked terrain · "))
 await page.click("#editTab")
 const target=page.getByLabel("Edit definition")
 await target.selectOption("normalize")
 assert.deepEqual(await colours(target),inkOnPaper("coast"),"Edit definition select")
 const body=page.getByRole("textbox",{name:"Expression",exact:true})
 assert.deepEqual(await colours(body),inkOnPaper("coast"),"Expression textarea")
 const original=await body.inputValue()
 assert.match(original,/x.*max/)
 await body.fill("unknown_name")
 await page.getByRole("button",{name:"Preview changes"}).click()
 assert.match(await page.textContent(".field-message"),/E_/)
 assert.ok(await page.getByRole("button",{name:"Apply changes"}).isDisabled())
 await body.fill("x / (max + 10.0)")
 await page.getByRole("button",{name:"Preview changes"}).click()
 await page.waitForSelector(".field-affected")
 assert.match(await page.textContent(".field-affected"),/normalize, terrain/)
 await page.getByRole("button",{name:"Apply changes"}).click()
 await page.waitForFunction(()=>document.querySelector(".field-message").textContent.includes("Changes applied"))
 assert.match(await body.inputValue(),/10.0/)
 await page.getByRole("button",{name:"Undo",exact:true}).click()
 await page.waitForFunction(value=>document.querySelector('[data-field=body]')?.value===value,original)
 assert.equal(await target.inputValue(),"normalize")
 assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
 assert.deepEqual(errors,[])
 console.log("Studio field editor preview, apply, export and compact layout passed")
}finally{await browser.close()}
