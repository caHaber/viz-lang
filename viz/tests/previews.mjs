import {chromium} from "playwright-core"
import {fileURLToPath} from "node:url"
import {mkdirSync} from "node:fs"
const root=new URL("../../",import.meta.url)
const out=new URL("docs/preview/",root)
mkdirSync(out,{recursive:true})
const browser=await chromium.launch({channel:"chrome",headless:true})
try{
  const page=await browser.newPage({viewport:{width:1440,height:920},deviceScaleFactor:1})
  await page.goto(new URL("docs/viz-lang-Studio.html",root).href)
  for(const name of ["summary","terrain","flowers","means"]){
    if(name!=="summary") await page.click('[data-sample="'+name+'"]')
    await page.waitForFunction(n=>document.getElementById("statusText").textContent.startsWith("Checked "+n+" · "),name)
    await page.mouse.move(5,4)
    await page.evaluate(async()=>{await document.fonts.ready;await new Promise(r=>requestAnimationFrame(()=>requestAnimationFrame(r)))})
    console.log(await page.textContent("#chartTitle"),await page.textContent("#compute"))
    await page.screenshot({path:fileURLToPath(new URL(name+".png",out))})
  }
}finally{await browser.close()}
