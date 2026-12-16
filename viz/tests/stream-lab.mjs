import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {createServer} from "node:http"
import {once} from "node:events"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"
import {palettes} from "../web/palettes.js"

const target=new URL(process.env.VIZ_EQUAL_TAIL_STREAM||"../../target/viz/viz-lang-Stream.html",import.meta.url)
const arrow=readFileSync(new URL("../../arrow/fixtures/normalized.arrows",import.meta.url))
const reference=JSON.parse(readFileSync(new URL("../examples/normalized.json",import.meta.url),"utf8"))
const cpuOnly=process.argv.includes("--cpu-only")
const textureTarget=process.argv.includes("--texture-target")
const server=createServer((request,response)=>{
  const path=new URL(request.url,"http://127.0.0.1").pathname
  if(path==="/stream"){
    response.writeHead(200,{"Content-Type":"text/html; charset=utf-8"})
    response.end(readFileSync(target))
  }else if(path==="/data/normalized.arrows"){
    response.writeHead(200,{"Content-Type":"application/vnd.apache.arrow.stream",
      "Content-Length":arrow.length,"Content-Disposition":'inline; filename="normalized.arrows"'})
    let offset=0
    function write(){
      const next=Math.min(offset+4096,arrow.length)
      response.write(arrow.subarray(offset,next))
      offset=next
      if(offset===arrow.length)response.end()
      else setImmediate(write)
    }
    write()
  }else response.writeHead(404).end()
})
server.listen(0,"127.0.0.1")
await once(server,"listening")
const address=`http://127.0.0.1:${server.address().port}/stream`
const replayAddress=address+"?study=source-row"
let browser
const mobileGeometry={viewport:{width:390,height:844},deviceScaleFactor:1,isMobile:true,hasTouch:true}

async function install(page){
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.addInitScript(({textureTarget})=>{
    window.streamMaps=0
    if(globalThis.GPUBuffer){
      const active=new Map(),buffers=new WeakMap(),encoded=new WeakMap(),classified=new WeakMap()
      const renderPasses=new WeakMap(),commandPasses=new WeakMap()
      const trace=window.streamTrace={writes:{},writeCalls:{},submissions:{},released:[],active:[],
        logicalPeakBytes:0,stagingPeakBytes:0,explicitCopiedBytes:0,sourceGridDraws:0,sourceGridOnlyCommands:0,focusDraws:0,focusValues:[]}
      const pending=window.streamDeferredMaps={hold:false,releases:[]}
      let next=0
      const update=()=>{
        trace.active=[...active.values()]
        const bytes=(inspection)=>trace.active
          .filter(resource=>(resource.label==="Explicit compacted chart inspection")===inspection)
          .reduce((total,resource)=>total+resource.bytes,0)
        trace.logicalPeakBytes=Math.max(trace.logicalPeakBytes,bytes(false))
        trace.stagingPeakBytes=Math.max(trace.stagingPeakBytes,bytes(true))
      }
      const create=GPUDevice.prototype.createBuffer
      GPUDevice.prototype.createBuffer=function(descriptor){
        const buffer=create.call(this,descriptor)
        const label=descriptor.label||"source storage"
        if(descriptor.usage&GPUBufferUsage.STORAGE||[
          "Linked view","Explicit compacted chart inspection","viz-lang compaction selection",
          "viz-lang compaction sourceGridSettings",
        ].includes(label)){
          const value={id:++next,label,bytes:buffer.size}
          buffers.set(buffer,value)
          active.set(value.id,value)
          update()
        }
        return buffer
      }
      const destroy=GPUBuffer.prototype.destroy
      GPUBuffer.prototype.destroy=function(...args){
        const value=buffers.get(this)
        if(value&&active.delete(value.id)){trace.released.push(value);update()}
        return destroy.apply(this,args)
      }
      const map=GPUBuffer.prototype.mapAsync
      GPUBuffer.prototype.mapAsync=function(...args){
        window.streamMaps++
        const result=map.apply(this,args)
        if(!pending.hold||this.label!=="Explicit compacted chart inspection")return result
        return result.then(()=>new Promise(release=>pending.releases.push(release)))
      }
      const write=GPUQueue.prototype.writeBuffer
      GPUQueue.prototype.writeBuffer=function(buffer,offset,data,from=0,count){
        const unit=data.BYTES_PER_ELEMENT??1
        const bytes=(count??(data.byteLength/unit-from))*unit
        trace.writes[buffer.label]=(trace.writes[buffer.label]??0)+bytes
        trace.writeCalls[buffer.label]=(trace.writeCalls[buffer.label]??0)+1
        if(buffer.label==="viz-lang compaction sourceGridSettings"&&offset===8&&bytes===4)trace.focusValues.push(data[0])
        return write.apply(this,arguments)
      }
      const focusPasses=new WeakSet()
      const pipeline=GPURenderPassEncoder.prototype.setPipeline
      GPURenderPassEncoder.prototype.setPipeline=function(p){
        if(p.label==="Linked source focus")focusPasses.add(this)
        else focusPasses.delete(this)
        return pipeline.apply(this,arguments)
      }
      const draw=GPURenderPassEncoder.prototype.draw
      GPURenderPassEncoder.prototype.draw=function(vertices,instances){
        if(focusPasses.has(this)&&vertices===6&&instances===3)trace.focusDraws++
        return draw.apply(this,arguments)
      }
      const render=GPUCommandEncoder.prototype.beginRenderPass
      GPUCommandEncoder.prototype.beginRenderPass=function(...args){
        encoded.set(this,"render")
        const passes=renderPasses.get(this)??{grid:0,other:0}
        if(args[0].label==="Linked source grid")passes.grid++
        else passes.other++
        renderPasses.set(this,passes)
        return render.apply(this,args)
      }
      const copy=GPUCommandEncoder.prototype.copyBufferToBuffer
      GPUCommandEncoder.prototype.copyBufferToBuffer=function(source,from,dest,to,bytes){
        if(dest.label==="Explicit compacted chart inspection"){
          trace.explicitCopiedBytes+=bytes
          encoded.set(this,"inspection")
        }
        return copy.apply(this,arguments)
      }
      const finish=GPUCommandEncoder.prototype.finish
      GPUCommandEncoder.prototype.finish=function(...args){
        const out=finish.apply(this,args)
        classified.set(out,encoded.get(this)??(this.label==="Select compacted linked rows"?"selection":"projection"))
        commandPasses.set(out,renderPasses.get(this))
        return out
      }
      const submit=GPUQueue.prototype.submit
      GPUQueue.prototype.submit=function(commands){
        const roles=commands.length?[...new Set(commands.map(c=>classified.get(c)))]:["upload"]
        for(const role of roles)trace.submissions[role]=(trace.submissions[role]??0)+1
        for(const command of commands){
          const passes=commandPasses.get(command)
          if(!passes?.grid)continue
          trace.sourceGridDraws+=passes.grid
          if(!passes.other)trace.sourceGridOnlyCommands++
        }
        return submit.call(this,commands)
      }
    }
    if(!textureTarget)return
    const getContext=HTMLCanvasElement.prototype.getContext
    HTMLCanvasElement.prototype.getContext=function(type,...args){
      if(type!=="webgpu")return getContext.call(this,type,...args)
      const canvas=this
      let device,format,texture,size
      return {
        configure(options){({device,format}=options)},
        getCurrentTexture(){
          const next=[canvas.width,canvas.height].join()
          if(size!==next){
            texture?.destroy()
            size=next
            texture=device.createTexture({size:[canvas.width,canvas.height],format,usage:GPUTextureUsage.RENDER_ATTACHMENT})
          }
          return texture
        },
        unconfigure(){texture?.destroy()},
      }
    }
  },{textureTarget})
  return errors
}
const status=(page,mode)=>page.locator(`#stream-status[data-mode="${mode}"][data-ready="true"]`)
const ready=(page,mode)=>status(page,mode).waitFor({timeout:45000})
const rendered=(page)=>page.locator('#stream-plot canvas[role="img"]')
const textCount=n=>n.toLocaleString("en-US")
const countAt=async(page,id)=>Number((await page.textContent("#stream-"+id)).replaceAll(",",""))
async function reportSnapshot(page){
  await page.locator("#stream-residency-report").evaluate(details=>{details.open=true})
  await page.waitForFunction(()=>document.querySelector("#stream-report-json").textContent.includes("stream-lab-residency"))
  return page.evaluate(()=>({
    report:JSON.parse(document.querySelector("#stream-report-json").textContent),
    trace:window.streamTrace,maps:window.streamMaps,
  }))
}
function assertMeasured({report,trace,maps}){
  const {activity,storage}=report
  assert.equal(activity.stream.uploadBytes,trace.writes["viz-lang streamed Arrow input"])
  assert.equal(activity.stream.uploadSubmissions,trace.submissions.upload)
  assert.equal(activity.stream.projectionSubmissions,trace.submissions.projection)
  assert.equal(activity.selection.uploadBytes,trace.writes["viz-lang compaction selection"])
  assert.equal(activity.selection.submissions,trace.submissions.selection)
  assert.equal(activity.view.uniformUploadBytes,trace.writes["Linked view"])
  assert.equal(activity.view.uniformWrites,trace.writeCalls["Linked view"])
  assert.equal(activity.view.renderSubmissions,trace.submissions.render)
  const focus=activity.sourceGrid
  assert.equal(focus.settingsUploadBytes,16)
  assert.equal(focus.settingsUploadBytes+focus.focusUploadBytes,trace.writes["viz-lang compaction sourceGridSettings"])
  assert.equal(trace.writeCalls["viz-lang compaction sourceGridSettings"],1+focus.focusWrites)
  assert.equal(focus.focusWrites,trace.focusValues.length)
  assert.equal(focus.focusDraws,trace.focusDraws)
  assert.equal(focus.focusUploadBytes,4*focus.focusWrites)
  assert.equal(focus.focusOrdinal,trace.focusValues.at(-1)?trace.focusValues.at(-1)-1:null)
  assert.equal(activity.readback.automaticBytes,0)
  assert.equal(activity.readback.mapsRequested,maps)
  assert.equal(activity.readback.mapsCompleted,maps)
  assert.equal(activity.readback.inspectionSubmissions,trace.submissions.inspection??0)
  assert.equal(activity.readback.explicitInspectionBytes,trace.explicitCopiedBytes)
  assert.equal(storage.liveLogicalBytes,trace.active.reduce((total,buffer)=>total+buffer.bytes,0))
  assert.equal(storage.peakLogicalBytes,trace.logicalPeakBytes)
  assert.equal(storage.explicitStagingPeakBytes,trace.stagingPeakBytes)
  assert.equal(storage.driverAllocatedBytes,null)
  assert.equal(report.presentation.includedInLogicalStorage,false)
  assert.deepEqual(report.presentation.sourceGrid.size,[49,49])
  assert.equal(report.presentation.sourceGrid.colorBytes,9_604)
  assert.equal(report.presentation.sourceGrid.settingsBytes,16)
  assert.equal(report.presentation.sourceGrid.includedInLogicalStorage,false)
  assert.equal(storage.stages.at(-1).buffers.find(buffer=>buffer.name==="sourceIndex")?.bytes,8*reference.length)
  assert.equal(storage.stages.at(-1).buffers.find(buffer=>buffer.name==="sourceGridSettings")?.bytes,16)
  assert.ok(activity.sourceGrid.draws>0)
  assert.equal(activity.sourceGrid.draws,trace.sourceGridDraws)
  assert.equal(trace.sourceGridOnlyCommands,0,"source grid must share a render command buffer with the linked view")
  return report
}
const grid=page=>page.locator("#stream-source-canvas")
const cursor=page=>page.locator("#stream-source-ordinal")

async function sampledGrid(page){
  const crosshair=page.locator("#stream-source-crosshair")
  await crosshair.evaluate(mark=>{mark.style.visibility="hidden"})
  let png
  try{png=await grid(page).screenshot()}
  finally{await crosshair.evaluate(mark=>{mark.style.visibility=""})}
  return page.evaluate(async({png,colors})=>{
    const image=await createImageBitmap(new Blob([Uint8Array.from(atob(png),char=>char.charCodeAt(0))],{type:"image/png"}))
    const ctx=new OffscreenCanvas(image.width,image.height).getContext("2d")
    ctx.drawImage(image,0,0)
    const {data}=ctx.getImageData(0,0,image.width,image.height)
    const rgb=colors.map(hex=>[1,3,5].map(i=>parseInt(hex.slice(i,i+2),16)))
    return Array.from({length:49*49},(_,i)=>{
      const x=Math.floor((i%49+.5)*image.width/49)
      const y=Math.floor((Math.floor(i/49)+.5)*image.height/49)
      const pixel=(y*image.width+x)*4
      return rgb.findIndex(color=>color.every((channel,j)=>Math.abs(data[pixel+j]-channel)<=2))
    })
  },{png:png.toString("base64"),colors:[palettes.coast[6],palettes.coast[0],palettes.coast[3]]})
}

async function inspectOrdinal(page,ordinal){
  await cursor(page).fill(String(ordinal))
  await cursor(page).press("Enter")
  await page.waitForFunction(ordinal=>
    document.querySelector("#stream-source-status").textContent.startsWith("Ordinal "+ordinal.toLocaleString("en-US")+" ·"),ordinal)
}

async function setReplayRange(page,mode,exclude){
  const button=page.locator("#stream-replay-"+(exclude?"exclude":"include"))
  await button.press("Enter")
  await page.waitForFunction(mode=>{
    const status=document.querySelector("#stream-status")
    return status.dataset.mode===mode&&status.dataset.ready==="true"&&status.textContent.startsWith("Range applied")
  },mode)
  assert.equal(await button.getAttribute("aria-pressed"),"true")
  assert.equal(Number(await page.inputValue("#stream-min")),exclude ? 0.60 : 0.35)
  assert.equal(Number(await page.inputValue("#stream-max")),1.10)
}

async function inspect(page){
  await page.locator("#stream-inspect").click()
  await page.waitForFunction(()=>document.querySelector("#stream-inspection-note").textContent.includes("Counts inspected"))
}
function footprintCount(shape,min,max){
  const grid=value=>BigInt(Math.trunc(Math.fround(value)*1024))
  return reference.filter(row=>{
    const [x,y,z]=[row[0],row[1],row[2]/100]
    if(x<min[0]||x>max[0]||y<min[1]||y>max[1]||z<min[2]||z>max[2])return false
    if(shape==="box")return true
    const t=(value,axis)=>{
      const lo=grid(min[axis]),hi=grid(max[axis])
      return (2n*grid(value)-lo-hi)*1024n/(hi-lo)
    }
    const u=t(x,0),v=t(y,1)
    return u*u+v*v<=1048576n
  }).length
}
async function footprint(page,value,mode,id="shape"){
  await page.locator("#stream-"+id).evaluate((input,value)=>{
    input.value=value
    input.dispatchEvent(new Event("input",{bubbles:true}))
  },value)
  await page.waitForFunction(mode=>{
    const status=document.querySelector("#stream-status")
    return status.dataset.mode===mode&&status.dataset.ready==="true"&&status.textContent.startsWith("Range applied")
  },mode)
}
async function range(page,max,mode){
  await page.locator("#stream-max").evaluate((input,max)=>{
    input.value=max
    input.dispatchEvent(new Event("input",{bubbles:true}))
  },max)
  await page.waitForFunction(mode=>{
    const status=document.querySelector("#stream-status")
    return status.dataset.mode===mode&&status.dataset.ready==="true"&&status.textContent.startsWith("Range applied")
  },mode)
}

try{
  browser=await launchChrome()
  if(!cpuOnly){
    const desktop=await browser.newPage({viewport:{width:1300,height:920},acceptDownloads:true})
    const errors=await install(desktop)
    const loadStarted=performance.now()
    await desktop.goto(address)
    const adapter=await webGpuAdapter(desktop)
    assert.ok(adapter,"Streamed ridge GPU test requires an adapter")
    assert.ok(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1","Set VIZ_ALLOW_SOFTWARE_GPU=1 to permit software WebGPU")
    await ready(desktop,"gpu")
    assert.equal(await desktop.locator("#stream-source-replay").isVisible(),false)
    const loadMs=performance.now()-loadStarted
    assert.ok(parseFloat((await desktop.textContent("#stream-ready-time")).replaceAll(",",""))>0)
    assert.equal(await desktop.textContent("#stream-loaded"),"2,401")
    assert.equal(await desktop.textContent("#stream-batches"),"5")
    assert.equal(await desktop.textContent("#stream-upload"),"28,812 B")
    assert.equal(await desktop.textContent("#stream-ipc"),textCount(arrow.length)+" B")
    assert.equal(await desktop.textContent("#stream-readback"),"0 B")
    assert.equal(await desktop.evaluate(()=>window.streamMaps),0)
    const initialSnapshot=await reportSnapshot(desktop)
    const initial=assertMeasured(initialSnapshot)
    assert.deepEqual(initial.revisions,{range:1,histogramSubmitted:1,rangeQueueComplete:1,brush:0})
    assert.equal(initial.inspection,null)
    assert.equal(initial.sourceInspection,null)
    assert.equal(await grid(desktop).getAttribute("width"),"49")
    assert.equal(await grid(desktop).getAttribute("height"),"49")
    if(!textureTarget)assert.ok((await sampledGrid(desktop)).every(color=>color===2),"An unfiltered unbrushed ridge must mark all source cells as members of the full selection")
    assert.equal(initial.storage.stages[3].buffers.filter(item=>item.name==="Projected positions").length,1)
    assert.equal(initialSnapshot.trace.released.filter(b=>b.label==="source storage").length,2)
    assert.equal(initialSnapshot.trace.active.filter(b=>b.label==="source storage").length,1)
    assert.ok(initialSnapshot.trace.released.some(b=>b.label==="viz-lang streamed Arrow input"))
    // Many cursor events in one frame submit just the latest ordinal. This
    // neither reads the inverse index back nor refreshes either reduction.
    assert.equal(initial.activity.sourceGrid.focusOrdinal,null)
    await grid(desktop).evaluate(canvas=>{
      canvas.focus({preventScroll:true})
      for(let i=0;i<24;i++)for(const key of ["ArrowRight","ArrowDown"]){
        canvas.dispatchEvent(new KeyboardEvent("keydown",{key,cancelable:true}))
      }
    })
    const waitOrdinal=ordinal=>desktop.waitForFunction(ordinal=>
      JSON.parse(document.querySelector("#stream-report-json").textContent).activity.sourceGrid.focusOrdinal===ordinal,ordinal)
    await waitOrdinal(1200)
    const focused=assertMeasured(await reportSnapshot(desktop))
    assert.equal(focused.activity.sourceGrid.focusWrites,1)
    assert.equal(focused.activity.sourceGrid.focusDraws,1)
    assert.equal(focused.activity.sourceGrid.draws,initial.activity.sourceGrid.draws)
    assert.equal(focused.activity.view.histogramDispatches,initial.activity.view.histogramDispatches)
    assert.equal(focused.activity.view.uniformWrites,initial.activity.view.uniformWrites)
    assert.equal(focused.activity.readback.mapsRequested,0)
    await rendered(desktop).press("o")
    await rendered(desktop).press("ArrowRight")
    await desktop.waitForFunction(submits=>JSON.parse(document.querySelector("#stream-report-json").textContent).activity.view.renderSubmissions>submits,
      focused.activity.view.renderSubmissions)
    const camera=assertMeasured(await reportSnapshot(desktop))
    assert.equal(camera.activity.sourceGrid.draws,initial.activity.sourceGrid.draws)
    assert.equal(camera.activity.sourceGrid.focusOrdinal,1200)
    assert.equal(camera.activity.sourceGrid.focusWrites,1)
    assert.ok(camera.activity.sourceGrid.focusDraws>focused.activity.sourceGrid.focusDraws)
    await grid(desktop).press("Escape")
    await waitOrdinal(null)
    const cleared=assertMeasured(await reportSnapshot(desktop))
    assert.equal(cleared.activity.sourceGrid.focusUploadBytes,8)
    assert.equal(cleared.activity.sourceGrid.draws,initial.activity.sourceGrid.draws)
    assert.equal(cleared.activity.readback.mapsRequested,0)
    assert.ok(await desktop.locator("#stream-source-crosshair").isHidden())
    const [download]=await Promise.all([
      desktop.waitForEvent("download"),
      desktop.locator("#stream-download-arrow").click(),
    ])
    assert.equal(download.suggestedFilename(),"normalized.arrows")
    assert.ok(readFileSync(await download.path()).equals(arrow))
    await inspect(desktop)
    assert.equal(await countAt(desktop,"compacted"),2401)
    assert.equal(await countAt(desktop,"brushed"),2401)
    assert.equal(await desktop.evaluate(()=>window.streamMaps),2)

    await range(desktop,.80,"gpu")
    assert.equal(await desktop.textContent("#stream-compacted"),"—")
    assert.equal(await desktop.evaluate(()=>window.streamMaps),2)
    const filtered=assertMeasured(await reportSnapshot(desktop))
    assert.equal(filtered.revisions.range,2)
    assert.equal(filtered.inspection,null)
    assert.equal(filtered.storage.liveLogicalBytes,initial.storage.liveLogicalBytes)
    assert.equal(filtered.activity.selection.uploadBytes-initial.activity.selection.uploadBytes,32)
    assert.equal(filtered.activity.view.currentRange.histogramDispatches,1)
    assert.equal(filtered.activity.view.currentRange.fullHistogramDispatches,1)
    assert.equal(filtered.activity.view.currentRange.brushDispatches,0)
    assert.equal(filtered.activity.view.linkedHistogram.abi,"viz-lang:linked-histogram@2")
    await inspect(desktop)
    const eligible=reference.filter(r=>r[2]<=80).length
    assert.equal(await countAt(desktop,"compacted"),eligible)
    assert.equal(await countAt(desktop,"brushed"),eligible)

    const plot=rendered(desktop)
    await plot.focus()
    await desktop.keyboard.press("p")
    await desktop.keyboard.press("ArrowRight")
    await desktop.keyboard.press("ArrowUp")
    await desktop.waitForFunction(()=>document.querySelector("#stream-plot [role=status]").textContent.includes("Projection brush"))
    assert.equal(await desktop.evaluate(()=>window.streamMaps),4)
    await inspect(desktop)
    const brushed=await countAt(desktop,"brushed")
    assert.ok(brushed<eligible)
    if(!textureTarget){
      const sampled=await sampledGrid(desktop)
      assert.deepEqual(sampled.map(color=>color===0),reference.map(row=>row[2]>80))
      assert.equal(sampled.filter(color=>color===2).length,brushed)
      assert.equal(sampled.filter(color=>color===1).length,eligible-brushed)
    }
    const {currentRange,linkedHistogram}=(await reportSnapshot(desktop)).report.activity.view
    assert.ok(currentRange.brushDispatches>0)
    assert.equal(currentRange.fullHistogramDispatches,1)
    assert.equal(currentRange.histogramClearBytes,filtered.activity.view.currentRange.histogramClearBytes+
      currentRange.brushDispatches*linkedHistogram.brushClear.reduce((n,c)=>n+c.bytes,0))
    await plot.focus()
    await desktop.keyboard.press("Escape")
    await desktop.waitForFunction(()=>document.querySelector("#stream-plot [role=status]").textContent.includes("Selection cleared"))
    await inspect(desktop)
    assert.equal(await countAt(desktop,"brushed"),eligible)
    const after=assertMeasured(await reportSnapshot(desktop))
    assert.equal(after.inspection.range,2)
    assert.equal(after.inspection.linkedRows,eligible)
    assert.equal(after.inspection.brushedRows,eligible)
    assert.equal(after.activity.readback.explicitInspectionBytes,64)
    assert.ok(after.revisions.brush>initial.revisions.brush)
    const [receipt]=await Promise.all([
      desktop.waitForEvent("download"),desktop.locator("#stream-download-report").click(),
    ])
    assert.equal(receipt.suggestedFilename(),"stream-residency.json")
    assert.deepEqual(JSON.parse(readFileSync(await receipt.path(),"utf8")),after)
    const [source]=await Promise.all([
      desktop.waitForEvent("download"),
      desktop.locator("#stream-view-source").click().then(()=>desktop.locator("#stream-download-source").click()),
    ])
    assert.equal(source.suggestedFilename(),"stream-lab.viz")
    assert.match(readFileSync(await source.path(),"utf8"),/pub chart streamed_ridge/)
    const beforeFootprint=await desktop.evaluate(()=>window.streamMaps)
    assert.equal(after.activity.view.cumulativeBytes,0)
    await desktop.click("#stream-cumulative")
    const prefix=assertMeasured(await reportSnapshot(desktop))
    assert.equal(prefix.activity.view.distribution,"cumulative")
    assert.equal(prefix.activity.view.cumulativeDispatches,1)
    assert.equal(prefix.activity.view.cumulativeBytes,240)
    assert.equal(prefix.storage.liveLogicalBytes,after.storage.liveLogicalBytes+240)
    assert.equal(prefix.activity.view.histogramDispatches,after.activity.view.histogramDispatches)
    assert.equal(prefix.activity.readback.mapsRequested,beforeFootprint)
    await desktop.click("#stream-cumulative")
    await desktop.click("#stream-cumulative")
    assert.equal((await reportSnapshot(desktop)).report.activity.view.cumulativeDispatches,1)
    await footprint(desktop,"ellipse","gpu")
    const ellipse=assertMeasured(await reportSnapshot(desktop))
    assert.equal(ellipse.activity.view.cumulativeDispatches,2)
    assert.equal(ellipse.activity.view.currentRange.cumulativeDispatches,1)
    assert.equal(ellipse.selection.shape,"ellipse")
    assert.deepEqual(ellipse.selection.projectionAxes,["x","y"])
    assert.equal(ellipse.selection.precision.coordinateScale,1024)
    assert.equal(ellipse.activity.selection.uploadBytes-after.activity.selection.uploadBytes,32)
    assert.equal(await desktop.evaluate(()=>window.streamMaps),beforeFootprint)
    await inspect(desktop)
    assert.equal(await countAt(desktop,"compacted"),footprintCount("ellipse",[-3,-3,.35],[3,3,.80]))
    await footprint(desktop,"50","gpu","width")
    const narrower=assertMeasured(await reportSnapshot(desktop))
    assert.equal(narrower.selection.max[0],1.5)
    assert.equal(narrower.inspection,null)
    await inspect(desktop)
    assert.equal(await countAt(desktop,"compacted"),footprintCount("ellipse",[-1.5,-3,.35],[1.5,3,.80]))
    await desktop.locator("#stream-reset-footprint").click()
    await desktop.waitForFunction(()=>document.querySelector("#stream-status").dataset.ready==="true")
    await inspect(desktop)
    assert.equal(await countAt(desktop,"compacted"),eligible)
    const beforeRows=assertMeasured(await reportSnapshot(desktop))
    await grid(desktop).press("Home")
    await grid(desktop).press("ArrowRight")
    await grid(desktop).press("ArrowDown")
    assert.equal(await cursor(desktop).inputValue(),"50")
    assert.equal(await desktop.evaluate(()=>window.streamMaps),beforeRows.activity.readback.mapsRequested)

    const excluded=reference.findIndex(row=>row[2]>80)
    const retained=reference.findIndex((row,index)=>index>excluded&&row[2]<=80)
    await inspectOrdinal(desktop,retained)
    const inspectedRow=assertMeasured(await reportSnapshot(desktop))
    assert.equal(inspectedRow.sourceInspection.ordinal,retained)
    assert.equal(inspectedRow.sourceInspection.slot,reference.slice(0,retained).filter(row=>row[2]<=80).length)
    const [east,north,elevation]=reference[retained]
    assert.deepEqual(inspectedRow.sourceInspection.point.slice(0,2),[east,north])
    assert.ok(Math.abs(inspectedRow.sourceInspection.point[2]-elevation/100)<2e-7)
    assert.equal(inspectedRow.activity.readback.explicitInspectionBytes-beforeRows.activity.readback.explicitInspectionBytes,20)
    assert.equal(inspectedRow.activity.readback.mapsRequested-beforeRows.activity.readback.mapsRequested,2)
    assert.match(await desktop.textContent("#stream-source-status"),/km.*km.*elevation.*m.*20 B read/)

    await inspectOrdinal(desktop,excluded)
    const omitted=assertMeasured(await reportSnapshot(desktop))
    assert.deepEqual(omitted.sourceInspection,{revision:omitted.revisions.range,ordinal:excluded,slot:null,point:null,bytes:4})
    assert.equal(omitted.activity.readback.explicitInspectionBytes-inspectedRow.activity.readback.explicitInspectionBytes,4)

    // Pointer hover is a cursor move. Clicking a cell starts its own explicit read.
    await grid(desktop).scrollIntoViewIfNeeded()
    const map=await grid(desktop).boundingBox()
    const at=[map.x+(retained%49+.5)*map.width/49,map.y+(Math.floor(retained/49)+.5)*map.height/49]
    await desktop.mouse.move(...at)
    assert.equal(await cursor(desktop).inputValue(),String(retained))
    assert.equal(await desktop.evaluate(()=>window.streamMaps),omitted.activity.readback.mapsRequested)
    await desktop.mouse.click(...at)
    await desktop.waitForFunction(()=>document.querySelector("#stream-source-status").textContent.includes("20 B read"))

    // A delayed explicit map may become irrelevant while the cursor or range moves.
    await desktop.evaluate(()=>{streamDeferredMaps.hold=true})
    await grid(desktop).press("Enter")
    await desktop.waitForFunction(()=>streamDeferredMaps.releases.length===1)
    await grid(desktop).press("End")
    await range(desktop,.75,"gpu")
    assert.equal(await cursor(desktop).inputValue(),"2400")
    await desktop.evaluate(()=>{
      streamDeferredMaps.hold=false
      streamDeferredMaps.releases.shift()()
    })
    await desktop.locator("#stream-source-inspect:enabled").waitFor()
    assert.equal((await reportSnapshot(desktop)).report.sourceInspection,null)
    assert.equal(await desktop.textContent("#stream-source-status"),"")

    await desktop.goto(replayAddress)
    await ready(desktop,"gpu")
    assert.equal(await desktop.locator("#stream-source-replay").isVisible(),true)
    assert.equal(await cursor(desktop).inputValue(),"101")
    const replay=assertMeasured(await reportSnapshot(desktop))
    assert.equal(replay.activity.sourceGrid.focusOrdinal,101)
    assert.equal(replay.activity.sourceGrid.focusWrites,1)
    assert.ok(replay.activity.sourceGrid.focusDraws>0)
    assert.equal(replay.activity.readback.mapsRequested,0)
    await desktop.locator("#stream-source-index").evaluate(details=>{details.open=false})
    await desktop.locator("#stream-replay-grid").press("Enter")
    assert.equal(await desktop.locator("#stream-source-index").evaluate(details=>details.open),true)
    await desktop.locator("#stream-source-inspect").press("Enter")
    await desktop.waitForFunction(()=>document.querySelector("#stream-source-status").textContent.includes("20 B read"))
    const included=assertMeasured(await reportSnapshot(desktop))
    assert.equal(included.sourceInspection.ordinal,101)
    assert.equal(included.sourceInspection.slot,101)
    assert.deepEqual(included.sourceInspection.point.slice(0,2),reference[101].slice(0,2))
    assert.ok(Math.abs(included.sourceInspection.point[2]-reference[101][2]/100)<1e-6)
    assert.equal(included.activity.readback.explicitInspectionBytes,20)
    await setReplayRange(desktop,"gpu",true)
    const filteredReplay=assertMeasured(await reportSnapshot(desktop))
    assert.equal(filteredReplay.activity.sourceGrid.focusOrdinal,101)
    assert.equal(filteredReplay.activity.sourceGrid.focusWrites,1)
    assert.equal(filteredReplay.activity.readback.explicitInspectionBytes,20)
    assert.equal(filteredReplay.sourceInspection,null)
    if(!textureTarget)assert.equal((await sampledGrid(desktop))[101],0)
    await desktop.locator("#stream-source-inspect").press("Enter")
    await desktop.waitForFunction(()=>document.querySelector("#stream-source-status").textContent.includes("4 B read"))
    const excludedReplay=assertMeasured(await reportSnapshot(desktop))
    assert.equal(excludedReplay.sourceInspection.ordinal,101)
    assert.equal(excludedReplay.sourceInspection.slot,null)
    assert.equal(excludedReplay.activity.readback.explicitInspectionBytes,24)
    await setReplayRange(desktop,"gpu",false)
    const restored=assertMeasured(await reportSnapshot(desktop))
    assert.equal(restored.activity.sourceGrid.focusOrdinal,101)
    assert.equal(restored.activity.readback.explicitInspectionBytes,24)
    assert.equal(restored.sourceInspection,null)
    if(!textureTarget)assert.equal((await sampledGrid(desktop))[101],2)
    assert.deepEqual(errors,[])
    await desktop.close()

    const phone=await browser.newPage(mobileGeometry)
    const phoneErrors=await install(phone)
    await phone.goto(address)
    await ready(phone,"gpu")
    assert.ok(await phone.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
    await phone.tap("#stream-cumulative")
    assert.equal(await phone.getAttribute("#stream-cumulative","aria-pressed"),"true")
    const markerBaseline=assertMeasured(await reportSnapshot(phone))
    await phone.tap("#stream-equal-tail")
    assert.equal(await phone.getAttribute("#stream-equal-tail","aria-pressed"),"true",await phone.textContent("#stream-interaction"))
    const residentMarkers=assertMeasured(await reportSnapshot(phone))
    assert.equal(residentMarkers.activity.view.equalTail,true)
    assert.equal(residentMarkers.activity.view.equalTailSummaryBytes,32)
    assert.equal(residentMarkers.activity.view.equalTailBytes,32)
    assert.equal(residentMarkers.activity.view.equalTailDispatches,1)
    assert.equal(residentMarkers.activity.view.currentRange.equalTailDispatches,1)
    assert.equal(residentMarkers.storage.liveLogicalBytes,markerBaseline.storage.liveLogicalBytes+32)
    assert.equal(residentMarkers.activity.readback.mapsRequested,markerBaseline.activity.readback.mapsRequested)
    const canvas=rendered(phone)
    await canvas.scrollIntoViewIfNeeded()
    const rect=await canvas.boundingBox()
    const gap=Math.min(rect.width,rect.height)>=320?16:8
    const head=Math.min(rect.width,rect.height)>=240?26:14
    const band=Math.min(Math.max(rect.height*.285,60),rect.width*.45,rect.height*.425)
    const projection={
      x:rect.x+gap*.75,y:rect.y+rect.height-band+head,
      w:rect.width*.5-gap*1.5,h:band-head-gap*.625,
    }
    const cdp=await phone.context().newCDPSession(phone)
    const touch=async(type,points)=>cdp.send("Input.dispatchTouchEvent",{type,touchPoints:points})
    await touch("touchStart",[{x:projection.x+projection.w*.24,y:projection.y+projection.h*.28}])
    await touch("touchMove",[{x:projection.x+projection.w*.67,y:projection.y+projection.h*.73}])
    await touch("touchEnd",[])
    await cdp.detach()
    assert.equal(await phone.evaluate(()=>window.streamMaps),0)
    await inspect(phone)
    const touched=await countAt(phone,"brushed")
    assert.ok(touched>0&&touched<2401,"Touch brush must select a subset of the ridge")
    const markerBeforeRead=assertMeasured(await reportSnapshot(phone))
    await phone.locator("#stream-inspect-markers").press("Enter")
    await phone.locator("#stream-marker-report").waitFor()
    const measuredMarkers=assertMeasured(await reportSnapshot(phone))
    assert.equal(measuredMarkers.activity.readback.explicitInspectionBytes,markerBeforeRead.activity.readback.explicitInspectionBytes+32)
    assert.equal(measuredMarkers.activity.readback.mapsRequested,markerBeforeRead.activity.readback.mapsRequested+1)
    assert.equal(measuredMarkers.equalTailInspection.all.count,2401)
    assert.equal(measuredMarkers.equalTailInspection.selected.count,touched)
    assert.equal(await countAt(phone,"marker-selected-count"),touched)
    for(const rank of ["p10","p50","p90"])
      assert.equal(await countAt(phone,"marker-selected-"+rank),measuredMarkers.equalTailInspection.selected[rank]+1)
    await range(phone,.80,"gpu")
    assert.equal(await phone.locator("#stream-marker-report").isVisible(),false)
    const changedMarkers=assertMeasured(await reportSnapshot(phone))
    assert.equal(changedMarkers.equalTailInspection,null)
    assert.equal(changedMarkers.activity.readback.mapsRequested,measuredMarkers.activity.readback.mapsRequested)
    await range(phone,.35,"gpu")
    await phone.locator("#stream-inspect-markers").press("Enter")
    await phone.locator("#stream-marker-report").waitFor()
    assert.equal(await countAt(phone,"marker-all-count"),0)
    assert.equal(await countAt(phone,"marker-selected-count"),0)
    assert.equal(await phone.textContent("#stream-marker-selected-p50"),"—")
    const beforeTap=assertMeasured(await reportSnapshot(phone))
    const phoneGrid=grid(phone)
    await phoneGrid.scrollIntoViewIfNeeded()
    const cells=await phoneGrid.boundingBox()
    await phone.touchscreen.tap(cells.x+25.5*cells.width/49,cells.y+5.5*cells.height/49)
    await phone.waitForFunction(()=>document.querySelector("#stream-source-status").textContent.includes("4 B read"))
    const phoneRow=assertMeasured(await reportSnapshot(phone))
    assert.equal(phoneRow.sourceInspection.ordinal,5*49+25)
    assert.equal(phoneRow.sourceInspection.slot,null)
    assert.equal(phoneRow.activity.readback.mapsRequested-beforeTap.activity.readback.mapsRequested,1)
    assert.deepEqual(phoneErrors,[])
    await phone.close()
    console.log("Streamed ridge WebGPU counts, desktop keyboard and phone touch passed",{adapter,desktopReadyMs:Math.round(loadMs)})
  }

  const cpu=await browser.newPage(mobileGeometry)
  const cpuErrors=await install(cpu)
  await cpu.addInitScript(()=>Object.defineProperty(navigator,"gpu",{value:undefined}))
  await cpu.goto(address)
  await ready(cpu,"cpu")
  assert.ok(await cpu.evaluate(()=>document.documentElement.scrollWidth<=innerWidth))
  assert.equal(await countAt(cpu,"compacted"),2401)
  assert.equal(await cpu.locator("#stream-inspect").isDisabled(),true)
  assert.equal(await cpu.locator("#stream-equal-tail").isVisible(),false)
  const cpuReport=(await reportSnapshot(cpu)).report
  assert.equal(cpuReport.backend,"cpu")
  assert.equal(cpuReport.storage,null)
  assert.equal(cpuReport.activity,null)
  assert.equal(cpuReport.sourceInspection,null)
  assert.equal(await grid(cpu).isVisible(),false)
  assert.match(await cpu.textContent("#stream-source-unavailable"),/requires WebGPU/)
  assert.equal(await cpu.evaluate(()=>window.streamMaps),0)
  for(const id of ["wordmark","gallery"])assert.equal(await cpu.getAttribute("#stream-"+id,"href"),"/examples")
  await range(cpu,.80,"cpu")
  assert.equal(await countAt(cpu,"compacted"),reference.filter(r=>r[2]<=80).length)
  await footprint(cpu,"ellipse","cpu")
  assert.equal(await countAt(cpu,"compacted"),footprintCount("ellipse",[-3,-3,.35],[3,3,.80]))
  await footprint(cpu,"50","cpu","height")
  assert.equal(await countAt(cpu,"compacted"),footprintCount("ellipse",[-3,-1.5,.35],[3,1.5,.80]))
  await cpu.locator("#stream-reset-footprint").click()
  await cpu.waitForFunction(()=>document.querySelector("#stream-status").dataset.ready==="true")
  await cpu.locator("#stream-reset-range").click()
  await cpu.waitForFunction(()=>document.querySelector("#stream-compacted").textContent==="2,401")
  await cpu.goto(target.href)
  await ready(cpu,"cpu")
  assert.equal(await countAt(cpu,"compacted"),2401)
  for(const id of ["wordmark","gallery"])assert.equal(await cpu.getAttribute("#stream-"+id,"href"),"./viz-lang-Studio.html")
  assert.match(await cpu.getAttribute("#stream-download-arrow","href"),/^data:application\/vnd\.apache\.arrow\.stream;base64,/)
  await cpu.route("https://viz.test/project/**",route=>{
    if(route.request().url().includes("data/normalized.arrows")){
      return route.fulfill({contentType:"application/vnd.apache.arrow.stream",body:arrow})
    }
    return route.fulfill({contentType:"text/html",body:readFileSync(target)})
  })
  await cpu.goto("https://viz.test/project/viz-lang-Stream.html")
  await ready(cpu,"cpu")
  for(const id of ["wordmark","gallery"])assert.equal(await cpu.getAttribute("#stream-"+id,"href"),"./index.html")
  await cpu.goto(replayAddress)
  await ready(cpu,"cpu")
  assert.equal(await cpu.locator("#stream-source-replay").isVisible(),true)
  assert.equal(await cpu.locator("#stream-replay-grid").isVisible(),true)
  assert.ok(await cpu.getByRole("img",{name:"CPU reference source grid, east right and north down"}).isVisible())
  await setReplayRange(cpu,"cpu",true)
  assert.equal(await countAt(cpu,"compacted"),reference.filter(r=>r[2]>=60).length)
  await setReplayRange(cpu,"cpu",false)
  assert.equal(await countAt(cpu,"compacted"),2401)
  assert.equal(await cpu.evaluate(()=>window.streamMaps),0)
  const offlineReplay=new URL(target.href)
  offlineReplay.searchParams.set("study","source-row")
  await cpu.goto(offlineReplay.href)
  await ready(cpu,"cpu")
  assert.equal(await cpu.locator("#stream-source-replay").isVisible(),true)
  assert.deepEqual(cpuErrors,[])
  console.log("Streamed ridge no-WebGPU mobile and standalone CPU reference passed")
}finally{
  await browser?.close()
  await new Promise(resolve=>server.close(resolve))
}
