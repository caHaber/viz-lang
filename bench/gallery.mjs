// Compare local, generated Pages directories in alternating fresh contexts.
// No server compression, CDN, cross-visit cache, browser launch or display scanout.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFile} from "node:fs/promises"
import {createServer} from "node:http"
import {once} from "node:events"
import {extname,resolve} from "node:path"
import {launchChrome} from "../viz/tests/chrome.mjs"

const folders=process.argv.slice(2)
if(!folders.length)folders.push("docs")
const samples=Number(process.env.VIZ_GALLERY_RUNS||11)
assert.ok(Number.isInteger(samples)&&samples>=3)
const sizes=[{width:390,height:844},{width:1280,height:860}]
const types={".js":"text/javascript",".html":"text/html; charset=utf-8",".viz":"text/plain",".wasm":"application/wasm",".webp":"image/webp",".png":"image/png"}
const server=createServer(async(req,res)=>{
  const path=new URL(req.url,"http://localhost").pathname
  if(path==="/favicon.ico"){res.writeHead(204).end();return}
  const match=/^\/(\d+)\/(index\.html|(?:catalogue|engine|stream|compact)\.js|viz\.wasm|data\/normalize\.viz|preview\/[a-z0-9_-]+\.(?:webp|png))$/.exec(path)
  if(!match||!folders[match[1]]){res.writeHead(404).end();return}
  try{
    const content=await readFile(resolve(folders[match[1]],match[2]))
    res.writeHead(200,{"Content-Type":types[extname(path)],"Content-Length":content.length,"Cache-Control":"no-store"})
    res.end(content)
  }catch{res.writeHead(404).end()}
})
const browser=await launchChrome()
const lanes=[]
try{
  server.listen(0,"127.0.0.1")
  await once(server,"listening")
  const origin="http://127.0.0.1:"+server.address().port
  for(const folder of folders){
    const index=await readFile(resolve(folder,"index.html"))
    lanes.push({index_sha256:createHash("sha256").update(index).digest("hex"),viewports:[]})
  }
  for(const viewport of sizes){
    const results=lanes.map(()=>[])
    for(let i=-1;i<samples;i++){
      for(let j=0;j<lanes.length;j++){
        const lane=(i+j+1)%lanes.length
        const page=await browser.newPage({viewport,deviceScaleFactor:1,isMobile:viewport.width<600})
        const errors=[]
        page.on("pageerror",error=>errors.push(error.message))
        page.on("response",response=>{if(!response.ok())errors.push(response.status()+" "+response.url())})
        await page.addInitScript(()=>{
          document.addEventListener("DOMContentLoaded",async()=>{
            const image=document.querySelector(".hero img")
            await image.decode()
            requestAnimationFrame(()=>requestAnimationFrame(()=>{window.galleryFrame=performance.now()}))
          })
        })
        await page.goto(origin+"/"+lane+"/index.html",{waitUntil:"networkidle"})
        await page.waitForFunction(()=>window.galleryFrame)
        const record=await page.evaluate(()=>{
          const resources=[...performance.getEntriesByType("navigation"),...performance.getEntriesByType("resource")]
          const sum=entries=>entries.reduce((bytes,r)=>bytes+r.encodedBodySize,0)
          const input=document.querySelector("#find")
          const start=performance.now()
          input.value="spiral disk"
          input.dispatchEvent(new Event("input"))
          const count=document.getElementById("matches").innerText
          const filter_ms=performance.now()-start
          return {frame_ms:window.galleryFrame,body_bytes:sum(resources),image_bytes:sum(resources.filter(r=>r.initiatorType==="img")),
            wasm_bytes:sum(resources.filter(r=>r.name.endsWith(".wasm"))),count,filter_ms}
        })
        assert.match(record.count,/^1 of \d+$/)
        const start=await page.evaluate(()=>{
          const start=performance.now()
          document.querySelector('nav a[href="#compiler"]').click()
          return start
        })
        await page.waitForFunction(()=>document.querySelector("#status").textContent.includes("0.375"))
        record.compiler_link_ms=await page.evaluate(start=>performance.now()-start,start)
        assert.deepEqual(errors,[])
        if(i>=0)results[lane].push(record)
        await page.close()
      }
    }
    results.forEach((runs,lane)=>{
      const report={viewport,count:runs[0].count}
      assert.ok(runs.every(r=>r.count===report.count))
      for(const key of Object.keys(runs[0]).filter(key=>key!=="count")){
        const raw=runs.map(r=>+r[key].toFixed(3))
        const sorted=raw.toSorted((a,b)=>a-b)
        report[key]={raw,p50:sorted[Math.ceil(samples*.5)-1],p95:sorted[Math.ceil(samples*.95)-1]}
      }
      lanes[lane].viewports.push(report)
    })
  }
  console.log(JSON.stringify({profile:"gallery-local@1",version:browser.version(),samples,warmup:1,
    note:"Loopback no-store, device scale 1. Frame includes DOMContentLoaded, decoded hero and two animation frames. Body bytes at network idle before a filter. Compiler link interval includes browser automation and waiting for the first result.",
    lanes},null,2))
}finally{server.close();await browser.close()}
