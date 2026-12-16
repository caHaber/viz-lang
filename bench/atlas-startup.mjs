// Compare real offline Atlas pages with the same Wasm and assets.
// Example: node bench/atlas-startup.mjs target/atlas-startup/before.html target/atlas-startup/viz-lang-Atlas.html
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync,writeFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome,webGpuAdapter} from "../viz/tests/chrome.mjs"

const [before,after]=process.argv.slice(2)
if(!before||!after)throw Error("Pass the baseline and candidate Atlas HTML files.")
const hash=data=>createHash("sha256").update(data).digest("hex")
const paths={before:resolve(before),after:resolve(after)}
const scripts=Object.fromEntries(Object.entries(paths).map(([lane,path])=>{
  const bytes=readFileSync(path)
  const source=bytes.toString("utf8")
  const payloads=["wasmBytes","maps","data"].map(token=>{
    const pattern=token==="wasmBytes"?/function wasmBytes\(\)\{return decodeBase64Bytes\("([^"]+)"\)\}/:
      new RegExp("^const "+token+"=(.*)$","m")
    const encoded=source.match(pattern)?.[1]
    assert.ok(encoded,"Missing inline "+token+" in "+path)
    return hash(encoded)
  })
  return [lane,{html_bytes:bytes.length,html_sha256:hash(bytes),payloads}]
}))
assert.deepEqual(scripts.before.payloads,scripts.after.payloads,"Images, map data and Wasm must remain byte identical.")
const repeats=Number(process.env.VIZ_ATLAS_BENCH_REPEATS??3)
assert.ok(Number.isInteger(repeats)&&repeats>=2&&repeats<=10)
const webgpu=process.env.VIZ_ATLAS_BENCH_GPU==="1"
const viewport={width:1280,height:840}
const browser=await launchChrome()
const report={mode:webgpu?"webgpu":"canvas",browser:browser.version(),architecture:process.arch,viewport,scripts,
  repetitions:repeats,adapter:null,lanes:{before:[],after:[]}}

async function ready(page,scene,warm=false){
  await page.waitForFunction(({scene,warm})=>window.vizAtlas?.state.body===scene&&
    document.getElementById("loading").hidden&&(!warm||mapAudit.warmPaint===scene),{scene,warm})
  if(webgpu)await page.evaluate(async()=>await (await vizAtlas.runtime.device()).queue.onSubmittedWorkDone())
}
async function snapshot(page){
  return page.evaluate(()=>({
    ms:performance.now(),
    audit:structuredClone(window.mapAudit),
    materials:vizAtlas.renderer.materials?.()??null,
    coast_detail:vizAtlas.renderer.coastDetail??null,
  }))
}
try{
  for(let pair=0;pair<repeats;pair++)for(const route of ["earth","moon","match","orbit"]){
    for(const lane of pair%2?["after","before"]:["before","after"]){
      const page=await browser.newPage({viewport,deviceScaleFactor:1})
      await page.addInitScript(software=>{
        window.mapAudit={decodes:[],photoReads:0,photoBytes:0,mapTextures:[]}
        let atlas
        Object.defineProperty(window,"vizAtlas",{
          get:()=>atlas,
          set:value=>{atlas=value;mapAudit.firstReadyAt=performance.now()},
        })
        if(software)Object.defineProperty(navigator,"gpu",{value:undefined})
        const imageDecode=HTMLImageElement.prototype.decode
        HTMLImageElement.prototype.decode=async function(){
          await imageDecode.call(this)
          if(this.src.startsWith("data:image/jpeg")){
            mapAudit.decodes.push({width:this.naturalWidth,height:this.naturalHeight})
          }
        }
        const cpuRead=OffscreenCanvasRenderingContext2D.prototype.getImageData
        OffscreenCanvasRenderingContext2D.prototype.getImageData=function(x,y,width,height,...options){
          if(width===2048&&height===1024){mapAudit.photoReads++;mapAudit.photoBytes+=width*height*4}
          return cpuRead.call(this,x,y,width,height,...options)
        }
        if(!software){
          const original=GPUDevice.prototype.createTexture
          GPUDevice.prototype.createTexture=function(options){
            const texture=original.call(this,options)
            if(["Blue Marble","Lunar reconnaissance","Natural Earth","Unloaded planetary map binding"].includes(options.label)){
              let logical_bytes=0
              for(let i=0;i<texture.mipLevelCount;i++)
                logical_bytes+=4*Math.max(1,texture.width>>i)*Math.max(1,texture.height>>i)
              mapAudit.mapTextures.push({material:options.label,size:[texture.width,texture.height],logical_bytes})
            }
            return texture
          }
        }
      },!webgpu)
      try{
        const url=pathToFileURL(paths[lane])
        url.hash=route
        await page.goto(url.href)
        await ready(page,route)
        const cold=await snapshot(page)
        if(!webgpu)cold.ms=cold.audit.firstReadyAt
        if(webgpu&&!report.adapter){
          report.adapter=await webGpuAdapter(page)
          assert.ok(report.adapter&&(!report.adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"))
          assert.match(await page.locator("#backend").textContent(),/WebGPU/)
        }
        const warm={}
        if(route==="earth"){
          await page.evaluate(()=>{
            const {renderer}=vizAtlas
            const frame=renderer.frame
            renderer.frame=function(...args){
              frame.apply(this,args)
              mapAudit.warmPaint=vizAtlas.state.body
              mapAudit.warmPaintAt=performance.now()
            }
          })
          for(const target of ["moon","earth"]){
            const start=await page.evaluate(target=>{
              const start=performance.now()
              mapAudit.warmPaint=null
              document.querySelector('[data-body="'+target+'"]').click()
              return start
            },target)
            await ready(page,target,true)
            const result=await snapshot(page)
            warm[target]={...result,ms:(webgpu?result.ms:result.audit.warmPaintAt)-start}
          }
        }
        report.lanes[lane].push({pair,route,cold,warm})
      }finally{await page.close()}
    }
  }
}finally{await browser.close()}
const quantile=(values,q)=>values.toSorted((a,b)=>a-b)[Math.ceil(q*values.length)-1]
const summary=items=>Object.fromEntries([
  ...["earth","moon","match","orbit"].map(route=>[route,items.filter(row=>row.route===route).map(row=>row.cold)]),
  ...["moon","earth"].map(route=>["warm_"+route,items.filter(row=>row.warm[route]).map(row=>row.warm[route])]),
].map(([name,samples])=>[name,{
  p50_ms:quantile(samples.map(row=>row.ms),.5),p95_ms:quantile(samples.map(row=>row.ms),.95),
  photo_reads:samples[0].audit.photoReads,photo_bytes:samples[0].audit.photoBytes,
  texture_bytes:samples[0].audit.mapTextures.reduce((sum,value)=>sum+value.logical_bytes,0),
}]))
report.summary=Object.fromEntries(Object.entries(report.lanes).map(([lane,items])=>[lane,summary(items)]))
if(process.env.VIZ_ATLAS_BENCH_REPORT)writeFileSync(process.env.VIZ_ATLAS_BENCH_REPORT,JSON.stringify(report,null,2)+"\n")
console.log(JSON.stringify(report.summary,null,2))
