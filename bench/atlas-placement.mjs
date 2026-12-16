// Compare the Canvas basemap around a checked placement on frozen Atlas pages.
// Set VIZ_ATLAS_PLACEMENT_VERIFY=1 to check visuals and parity without timing.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync,writeFileSync} from "node:fs"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {launchChrome} from "../viz/tests/chrome.mjs"

const [before,after]=process.argv.slice(2)
if(!before||!after)throw Error("Pass the baseline and candidate standalone Atlas HTML files.")
const verify=process.env.VIZ_ATLAS_PLACEMENT_VERIFY==="1"
const paths={before:resolve(before),after:resolve(after)}
const hash=value=>createHash("sha256").update(value).digest("hex")
const keys=["maps","data","placementExample","aircraftExample"]
const assetHashes=Object.fromEntries(Object.entries(paths).map(([lane,path])=>{
  const source=readFileSync(path,"utf8")
  const wasm=source.match(/function wasmBytes\(\)\{return decodeBase64Bytes\("([^"]+)"\)\}/)?.[1]
  const input=keys.map(key=>source.match(new RegExp("^const "+key+"=(.*)$","m"))?.[1])
  assert.ok(wasm&&input.every(Boolean),"Missing frozen Atlas inputs in "+path)
  return [lane,[wasm,...input].map(hash)]
}))
assert.deepEqual(assetHashes.before,assetHashes.after,"The embedded checker, basemap and placement inputs must match.")
const browser=await launchChrome()
const report={mode:verify?"verify":"paired Canvas frames",chrome:browser.version(),architecture:process.arch,
  viewport:{width:390,height:844},assets:assetHashes.after,lanes:{before:[],after:[]}}
async function capture(page,route){
  return page.evaluate(async route=>{
    // A ResizeObserver delivery can occur between the loading flag and
    // paint. Sample the settled pixels after both callbacks have run.
    await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))
    const {renderer,map}=vizAtlas
    const canvas=document.getElementById("base")
    const context=canvas.getContext("2d",{willReadFrequently:true})
    const width=Math.min(260,canvas.width),height=Math.min(180,canvas.height)
    const x=Math.floor((canvas.width-width)/2),y=Math.floor((canvas.height-height)/2)
    const {data}=context.getImageData(x,y,width,height)
    let strongTransitions=0
    function difference(a,b){
      return Math.abs(data[a]-data[b])+Math.abs(data[a+1]-data[b+1])+Math.abs(data[a+2]-data[b+2])
    }
    for(let j=0;j<height-1;j++)for(let i=0;i<width-1;i++){
      const offset=(j*width+i)*4
      if(difference(offset,offset+4)>=70)strongTransitions++
      if(difference(offset,offset+width*4)>=70)strongTransitions++
    }
    return {route,zoom:map.zoom,dimensions:[canvas.width,canvas.height],photo:renderer.photoSampling??"nearest",
      placements:vizAtlas.placement,earth:renderer.materials().earth,strongTransitions,base:canvas.toDataURL()}
  },route)
}
async function paintTime(page){
  return page.evaluate(async()=>{
    const frames=[],{renderer}=vizAtlas,canvas=document.getElementById("globe")
    const frame=renderer.frame
    let next
    renderer.frame=function(...args){
      const start=performance.now()
      frame.apply(this,args)
      next?.(performance.now()-start)
      next=null
    }
    try{
      // Equal alternating camera gestures. Skip two initial frames in each
      // lane before keeping five timing samples.
      for(let i=0;i<7;i++){
        const duration=await new Promise(resolve=>{
          next=resolve
          canvas.dispatchEvent(new KeyboardEvent("keydown",{key:i%2?"ArrowRight":"ArrowLeft",bubbles:true,cancelable:true}))
        })
        if(i>=2)frames.push(duration)
      }
    }finally{renderer.frame=frame}
    return frames
  })
}
function digestFrame(frame){
  const {base,...metadata}=frame
  return {...metadata,sha256:hash(base)}
}
try{
  for(let pair=0;pair<(verify?1:3);pair++){
    for(const lane of pair%2?["after","before"]:["before","after"]){
      const page=await browser.newPage({viewport:report.viewport,isMobile:true,hasTouch:true,deviceScaleFactor:1})
      await page.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
      const url=pathToFileURL(paths[lane])
      url.hash="placement"
      try{
        await page.goto(url.href)
        await page.waitForFunction(()=>window.vizAtlas?.placement?.drawn>0&&document.getElementById("loading").hidden)
        const placement=digestFrame(await capture(page,"placement"))
        assert.equal(placement.earth.logicalBytes,8*1024*1024)
        assert.equal(placement.earth.preparations,1)
        const timings=verify?[]:await paintTime(page)
        // A fresh navigation constructs the same unzoomed photo and
        // default camera independently of the preceding placement.
        url.searchParams.set("check","earth")
        url.hash="earth"
        await page.goto(url.href)
        await page.waitForFunction(()=>window.vizAtlas?.state.body==="earth"&&document.getElementById("loading").hidden)
        const earth=digestFrame(await capture(page,"earth"))
        report.lanes[lane].push({placement,earth,timings})
      }finally{await page.close()}
    }
    const a=report.lanes.before[pair],b=report.lanes.after[pair]
    assert.ok(a.earth.strongTransitions>0&&b.earth.strongTransitions>0,"Expected a painted Earth overview")
    assert.equal(a.earth.sha256,b.earth.sha256,"Overview photo must retain its exact pixels")
    assert.deepEqual(a.placement.placements,b.placement.placements)
    assert.equal(a.placement.zoom,b.placement.zoom)
    assert.equal(b.placement.photo,"bilinear")
    assert.ok(b.placement.strongTransitions<a.placement.strongTransitions,"Smoothing must reduce hard discontinuities")
  }
}finally{await browser.close()}
const rank=(values,q)=>values.toSorted((a,b)=>a-b)[Math.ceil(values.length*q)-1]
report.summary=Object.fromEntries(Object.entries(report.lanes).map(([lane,items])=>{
  const values=items.flatMap(row=>row.timings)
  return [lane,{strongTransitions:items[0].placement.strongTransitions,photoBytes:items[0].placement.earth.logicalBytes,
    ...(values.length?{medianMs:rank(values,.5),p95Ms:rank(values,.95),samples:values.length}:{})}]
}))
if(process.env.VIZ_ATLAS_PLACEMENT_REPORT)writeFileSync(process.env.VIZ_ATLAS_PLACEMENT_REPORT,JSON.stringify(report,null,2)+"\n")
console.log(JSON.stringify(report.summary,null,2))
