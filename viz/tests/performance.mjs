// The published performance page draws its charts with viz-lang through
// WebGPU, keeps every bar's name, loads only its own files, and without
// WebGPU shows the required-device error in every plot while its tables stay
// readable. The intent is the request for a nicely visualized performance
// page, held to the rule that WebGPU is the only renderer. The same checks run
// on the page as it will look once a chart speed report is committed.
import assert from "node:assert/strict"
import {createServer} from "node:http"
import {mkdtempSync,readFileSync,rmSync,statSync} from "node:fs"
import {tmpdir} from "node:os"
import {extname,join,resolve,sep} from "node:path"
import {fileURLToPath} from "node:url"
import {loadPerformance} from "../../bench/site-performance.mjs"
import {renderSite} from "../site/render.mjs"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"
import {publishable,reportsWith} from "./performance-fixture.mjs"

const docs=fileURLToPath(new URL("../../docs/",import.meta.url))
const scratch=mkdtempSync(join(tmpdir(),"viz-performance-page-"))
const index=JSON.parse(readFileSync(join(docs,"gallery.json"),"utf8"))
const speed=renderSite(index,{performance:loadPerformance(reportsWith(scratch,[publishable()]))})["performance.html"]
assert.match(speed,/id="speed"/)
// Each site serves docs/ under its own path; the second replaces only the page.
const sites=[{name:"published",base:"/viz-lang/"},{name:"with a chart speed report",base:"/speed/viz-lang/",page:speed}]
const mime={".html":"text/html",".js":"text/javascript",".wasm":"application/wasm",".json":"application/json"}
const server=createServer((req,res)=>{
  const pathname=new URL(req.url,"http://localhost").pathname
  const site=sites.findLast(site=>pathname.startsWith(site.base))
  if(!site){res.writeHead(404).end();return}
  const name=decodeURIComponent(pathname.slice(site.base.length))
  if(name==="performance.html"&&site.page){res.writeHead(200,{"content-type":"text/html"}).end(site.page);return}
  const file=resolve(docs,name)
  if(!file.startsWith(docs.replace(/\/$/,"")+sep)){res.writeHead(404).end();return}
  try{
    if(!statSync(file).isFile())throw Error("not a file")
    res.writeHead(200,{"content-type":mime[extname(file)]||"application/octet-stream"}).end(readFileSync(file))
  }catch{res.writeHead(404).end()}
})
await new Promise(ok=>server.listen(0,"127.0.0.1",ok))
const origin=`http://127.0.0.1:${server.address().port}`
const ownFiles=["performance.html","performance.js","engine.js","viz.wasm"]
// The bars' fill is the first Coastal pigment.
const bar=[0x20,0x2d,0x85]

const browser=await launchChrome()
try{
  for(const {name:variant,base} of sites)for(const viewport of [{width:1366,height:900},{width:390,height:844}]){
    const site=origin+base
    const phone=viewport.width<500
    const context=await browser.newContext({viewport,isMobile:phone,hasTouch:phone,deviceScaleFactor:phone?2:1})
    const page=await context.newPage()
    page.setDefaultTimeout(60_000)
    const errors=[],requests=[]
    page.on("pageerror",error=>errors.push(error.message))
    page.on("request",request=>{if(/^https?:/.test(request.url()))requests.push(request.url())})
    await page.goto(site+"performance.html")
    const adapter=await webGpuAdapter(page)
    assert.ok(adapter,"This check draws through WebGPU and needs an adapter")
    assert.ok(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1","Set VIZ_ALLOW_SOFTWARE_GPU=1 to draw with a software adapter")
    const charts=JSON.parse(await page.textContent("#performance-data")).charts
    assert.ok(charts.length>=3)
    await page.waitForFunction(count=>document.querySelectorAll(".perf-plot[data-state]").length===count,charts.length)
    const failed=await page.$$eval('.perf-plot[data-state="error"]',plots=>plots.map(plot=>plot.closest("[data-chart]").dataset.chart+": "+plot.textContent))
    assert.deepEqual(failed,[],`${variant} at ${viewport.width} px draws every plot`)
    for(const chart of charts){
      const plot=page.locator(`[data-chart="${chart.id}"] .perf-plot`)
      assert.equal(await plot.locator("canvas").getAttribute("aria-label"),chart.label)
      const labels=await plot.locator(".perf-labels span").allTextContents()
      for(const name of chart.categories)assert.ok(labels.includes(name),`${variant}: ${chart.id} at ${viewport.width} px names ${name}`)
      // Every label sits inside the drawn plot.
      const outside=await plot.evaluate(root=>{
        const box=root.querySelector(".perf-canvas").getBoundingClientRect()
        return [...root.querySelectorAll(".perf-labels span")].filter(span=>{
          const r=span.getBoundingClientRect()
          return r.left<box.left-.5||r.right>box.right+.5||r.top<box.top-.5||r.bottom>box.bottom+.5
        }).map(span=>span.textContent)
      })
      assert.deepEqual(outside,[],variant+": "+chart.id)
      const png=(await plot.locator("canvas").screenshot()).toString("base64")
      const share=await page.evaluate(async({png,bar})=>{
        const image=await createImageBitmap(new Blob([Uint8Array.from(atob(png),c=>c.charCodeAt(0))],{type:"image/png"}))
        const pen=new OffscreenCanvas(image.width,image.height).getContext("2d")
        pen.drawImage(image,0,0)
        const pixels=pen.getImageData(0,0,image.width,image.height).data
        let count=0
        for(let i=0;i<pixels.length;i+=4)
          if(Math.abs(pixels[i]-bar[0])<=3&&Math.abs(pixels[i+1]-bar[1])<=3&&Math.abs(pixels[i+2]-bar[2])<=3)count++
        return count/(pixels.length/4)
      },{png,bar})
      assert.ok(share>.01,`${variant}: ${chart.id} at ${viewport.width} px draws its bars (${(share*100).toFixed(2)}% bar pixels)`)
    }
    assert.equal(await page.locator("[data-webgpu-error]").count(),0)
    assert.deepEqual(errors,[])
    const loaded=[...new Set(requests.map(url=>new URL(url).pathname.slice(base.length)))].sort()
    assert.deepEqual(loaded,ownFiles.toSorted(),"the page loads only its own files")
    await context.close()

    // Without the WebGPU API, or without an adapter, nothing is drawn another
    // way: each plot says why it is empty, and the tables keep every number.
    for(const missing of ["api","adapter"]){
      const bare=await browser.newContext({viewport,isMobile:phone,hasTouch:phone})
      const plain=await bare.newPage()
      const plainErrors=[]
      plain.on("pageerror",error=>plainErrors.push(error.message))
      await plain.addInitScript(missing=>{
        if(missing==="api")delete Navigator.prototype.gpu
        else GPU.prototype.requestAdapter=async()=>null
      },missing)
      await plain.goto(site+"performance.html")
      await plain.waitForFunction(count=>document.querySelectorAll('.perf-plot[data-state="error"]').length===count,charts.length)
      for(const chart of charts){
        const plot=plain.locator(`[data-chart="${chart.id}"] .perf-plot`)
        assert.equal(await plot.locator('[role="alert"][data-webgpu-error]').count(),1,`${variant}: ${chart.id} without the ${missing}`)
        assert.match(await plot.textContent(),/WebGPU required/)
        assert.equal(await plot.locator("canvas").count(),0)
      }
      const tables=plain.locator("table.perf-table")
      // Download size, warm checks and fresh processes at least.
      assert.ok(await tables.count()>=3)
      for(const table of await tables.all())assert.ok(await table.isVisible())
      assert.equal(await plain.evaluate(()=>document.documentElement.scrollWidth-document.documentElement.clientWidth),0,
        `${variant} fits ${viewport.width} pixels`)
      assert.deepEqual(plainErrors,[])
      await bare.close()
    }
  }
  console.log(`Performance page drew its charts with WebGPU and showed the WebGPU error without it, ${sites.map(site=>site.name).join(" and ")}, at ${origin}`)
}finally{
  await browser.close()
  await new Promise(ok=>server.close(ok))
  rmSync(scratch,{recursive:true,force:true})
}
