import {chromium} from "playwright-core"
import assert from "node:assert/strict"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
const browser=await chromium.launch({channel:"chrome",headless:true})
try{
 const p=await browser.newPage({viewport:{width:1320,height:880}})
 const root=new URL("../../",import.meta.url)
 const path=file=>pathToFileURL(resolve("docs/viz-lang-"+file+".html")).href
 const capture=async(name,selector)=>p.locator(selector).screenshot({path:resolve("docs/preview/"+name+".png")})
 await p.goto(path("Studio")+"#scatter")
 for(const [name,sample] of [["attractor","scatter"],["interval","summary"],["ridge","surface"]]){
   if(sample!=="scatter")await p.click('[data-sample="'+sample+'"]')
   await p.waitForFunction(n=>document.querySelector("#statusText").textContent.startsWith("Checked "+n+" ·"),sample)
   await p.mouse.move(0,0)
   await capture(name,"#plot")
 }
 await p.goto(path("Atlas"));await p.waitForFunction(()=>window.vizAtlas?.runtime)
 for(const name of ["atlas","orbit","launch","moon"]){
   if(name!=="atlas")await p.click('[data-body="'+name+'"]')
   await p.mouse.move(0,0)
   await p.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))))
   await capture(name,".canvas-wrap")
 }
 await p.goto(path("Instruments"));await p.waitForFunction(()=>document.querySelector("#renderer").textContent==="READY")
 await capture("flight","#flight")
 const address=process.env.VIZ_SERVER
 if(address){
   await p.goto(address+"/examples")
   await p.waitForFunction(()=>document.getElementById("status").textContent.includes("0.375"))
   assert.ok(await p.evaluate(()=>[...document.images].every(img=>img.naturalWidth>0)))
   assert.ok((await p.textContent("#shader")).includes("@compute"))
   await p.fill("#source","chart wrong(){missing reject;}")
   await p.click("#compile")
   assert.match(await p.textContent("#status"),/E_/)
   assert.ok(await p.isDisabled("#save"))
   await p.setViewportSize({width:390,height:844})
   assert.equal(await p.evaluate(()=>document.body.scrollWidth<=innerWidth),true)
 }
 console.log("Gallery images and available compiler checks passed")
}finally{await browser.close()}
