import {chromium} from "playwright-core"
import {pathToFileURL} from "node:url"
import {resolve,dirname} from "node:path"
import {fileURLToPath} from "node:url"
const [page="Plan",w="1440",h="970",mode=""] =process.argv.slice(2)
const repo=resolve(dirname(fileURLToPath(import.meta.url)),"../..")
const browser=await chromium.launch({channel:'chrome',headless:true})
try{
const p=await browser.newPage({viewport:{width:Number(w),height:Number(h)}})
p.on("pageerror",e=>console.log(e))
p.on("console",m=>console.log(m.type(),m.text().slice(0,400)))
await p.goto(pathToFileURL(resolve(repo,"target/viz/viz-lang-"+page+".html")).href)
await p.waitForFunction(()=>document.querySelector("[data-renderer]"),null,{timeout:5000}).catch(()=>{})
console.log(await p.evaluate(()=>[document.body.scrollWidth,document.body.scrollHeight,document.querySelector("[data-renderer]")?.dataset.renderer,!!navigator.gpu]))
await p.screenshot({path:resolve("/tmp/viz-lang-"+page+w+".png"),fullPage:mode==="full"})
}finally{await browser.close()}
