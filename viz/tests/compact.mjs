// Checked streaming projection -> compaction -> indirect linked draws.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const textureTarget=process.argv.includes("--texture-target")
const web=new URL("../web/",import.meta.url)
const wasm=process.env.VIZ_COMPACT_WASM||new URL("../../target/viz/viz.wasm",import.meta.url)
const fixture=readFileSync(new URL("../../arrow/fixtures/terrain.arrows",import.meta.url))
const schemaEnd=fixture.readUInt32LE(4)+8
const pieces=[fixture.subarray(0,schemaEnd),fixture.subarray(schemaEnd,-8),fixture.subarray(-8)].map(bytes=>[...bytes])
const repeats=8
const rows=repeats*49*49
const source=`pub chart terrain_stream(x:f64,y:f64) {
  compute gpu;
  missing reject;
  link { projection x, y; histogram z, 16; }
  performance { resident gpu; max_readback 0.bytes; max_allocations 4; complexity linear; }
  rows |> scatter3d(x,y,x+y);
}`
const faultySource=`pub chart fault(x:f64,y:f64) {
  compute gpu;
  missing reject;
  link { projection x, y; histogram z, 16; }
  rows |> scatter3d(x,y,sqrt(x));
}`

const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:640,height:400},deviceScaleFactor:2})
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.route("https://viz.test/**",route=>{
    const path=new URL(route.request().url()).pathname.slice(1)
    if(!path)return route.fulfill({contentType:"text/html",body:"<!doctype html><body></body>"})
    if(!["engine.js","stream.js","compact.js","view.js","interaction.js","dot-motion.js","palettes.js","viz.wasm"].includes(path))return route.abort()
    return route.fulfill({
      contentType:path.endsWith(".wasm")?"application/wasm":"text/javascript",
      body:readFileSync(path.endsWith(".wasm")?wasm:new URL(path,web)),
    })
  })
  if(textureTarget)await page.addInitScript(()=>{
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
            texture=device.createTexture({size:[canvas.width,canvas.height],format,usage:GPUTextureUsage.RENDER_ATTACHMENT|GPUTextureUsage.COPY_SRC})
            window.linkedTestTexture=texture
          }
          return texture
        },
        unconfigure(){texture?.destroy()},
      }
    }
  })
  await page.goto("https://viz.test/")
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter,"Compaction requires a browser WebGPU adapter")
  assert.ok(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1","Set VIZ_ALLOW_SOFTWARE_GPU=1 for software WebGPU parity")

  const observed=await page.evaluate(async({pieces,repeats,rows,source,faultySource,textureTarget})=>{
    const {createRuntime}=await import("/engine.js")
    const {createView}=await import("/view.js")
    const runtime=await createRuntime()
    const other=await createRuntime()
    const device=await runtime.device()
    const root=document.createElement("div")
    root.style.cssText="width:600px;height:360px;position:relative"
    document.body.append(root)
    const errors=[]
    device.addEventListener("uncapturederror",event=>errors.push(event.error.message))
    const byteParts=pieces.map(x=>Uint8Array.from(x))
    let index=0,offset=0
    const input=new ReadableStream({
      type:"bytes",
      pull(controller){
        const req=controller.byobRequest
        const piece=index===0?byteParts[0]:index<=repeats?byteParts[1]:byteParts[2]
        const count=Math.min(req.view.byteLength,piece.length-offset,12391)
        req.view.set(piece.subarray(offset,offset+count))
        offset+=count
        req.respond(count)
        if(offset===piece.length){index++;offset=0}
        if(index===repeats+2)controller.close()
      },
    })
    const checkReject=async action=>{
      try{await action()}catch(error){return error.message}
      throw Error("Expected a rejected compaction operation")
    }
    const originalMap=GPUBuffer.prototype.mapAsync
    const originalDestroy=GPUBuffer.prototype.destroy
    const originalDirectDraw=GPURenderPassEncoder.prototype.draw
    const originalDraw=GPURenderPassEncoder.prototype.drawIndirect
    const originalDispatch=GPUComputePassEncoder.prototype.dispatchWorkgroupsIndirect
    const directDraws=[]
    let maps=0,draws=0,dispatches=0,releaseSource=0,releaseCompacted=0,sourceBuffer,compactBuffer
    GPUBuffer.prototype.mapAsync=function(...args){maps++;return originalMap.apply(this,args)}
    GPUBuffer.prototype.destroy=function(...args){
      if(this===sourceBuffer)releaseSource++
      if(this===compactBuffer)releaseCompacted++
      return originalDestroy.apply(this,args)
    }
    GPURenderPassEncoder.prototype.draw=function(...args){directDraws.push(args);return originalDirectDraw.apply(this,args)}
    GPURenderPassEncoder.prototype.drawIndirect=function(...args){draws++;return originalDraw.apply(this,args)}
    GPUComputePassEncoder.prototype.dispatchWorkgroupsIndirect=function(...args){dispatches++;return originalDispatch.apply(this,args)}

    const full={min:[-3,-3,-6],max:[3,3,6]}
    const partial={min:[-1.5,-1.5,-3],max:[1.5,1.5,3]}
    const empty={min:[7,7,7],max:[8,8,8]}
    let view,graph,sourceChart
    try{
      sourceChart=await runtime.prepareArrowStream(source,"terrain_stream",input,{rows})
      sourceBuffer=sourceChart.resident.output
      const forged=await checkReject(()=>runtime.prepareLinkedCompaction({...sourceChart}))
      const foreign=await checkReject(()=>other.prepareLinkedCompaction(sourceChart))
      graph=await runtime.prepareLinkedCompaction(sourceChart)
      view=await createView(root,runtime,{renderer:"webgpu",labels:false,onError:e=>errors.push(e.message)})
      view.update(sourceChart)
      await view.ready()

      const initial=await graph.select(full)
      const unindexed=await checkReject(()=>graph.inspectSourceIndices())
      compactBuffer=initial.resident.output
      const countBuffer=initial.resident.countBuffer
      view.update(initial)
      await view.ready()
      const sourceHeld=releaseSource
      const changed=await graph.select(partial)
      const retained=initial===changed&&compactBuffer===changed.resident.output&&countBuffer===changed.resident.countBuffer
      const early=await checkReject(()=>changed.resident.selection())
      view.redraw()
      await view.ready()
      const invalid=await checkReject(()=>graph.select({min:[NaN,0,0],max:[0,0,0]}))
      const reductions=changed.resident.reductions
      view.rotate(.1,.1)
      view.redraw()
      await view.ready()
      const reused=changed.resident.reductions===reductions
      view.brush([.25,.25,.75,.75])
      view.slice([.25,.75])
      await view.ready()
      const before={maps,draws,dispatches,transfers:{...changed.resident.transfers}}
      const stats=await view.selection()
      const staging=device.createBuffer({size:changed.resident.bins.size,usage:GPUBufferUsage.COPY_DST|GPUBufferUsage.MAP_READ})
      let histogram
      try{
        const encoder=device.createCommandEncoder()
        encoder.copyBufferToBuffer(changed.resident.bins,0,staging,0,staging.size)
        device.queue.submit([encoder.finish()])
        await staging.mapAsync(GPUMapMode.READ)
        histogram=[...new Uint32Array(staging.getMappedRange())]
      }finally{staging.destroy()}
      const afterExplicit=maps

      await graph.select(empty)
      view.redraw()
      await view.ready()
      const afterEmptyDraw=maps
      const emptyStats=await view.selection()
      const beforeEllipse=maps
      await graph.select({...partial,shape:"ellipse"})
      view.clearSelection()
      await view.ready()
      const afterEllipseDraw=maps
      const ellipseStats=await view.selection()
      const ellipseStage=device.createBuffer({size:changed.resident.bins.size,usage:GPUBufferUsage.COPY_DST|GPUBufferUsage.MAP_READ})
      let ellipseBins
      try{
        const copy=device.createCommandEncoder()
        copy.copyBufferToBuffer(changed.resident.bins,0,ellipseStage,0,ellipseStage.size)
        device.queue.submit([copy.finish()])
        await ellipseStage.mapAsync(GPUMapMode.READ)
        ellipseBins=[...new Uint32Array(ellipseStage.getMappedRange())]
      }finally{ellipseStage.destroy()}
      const ellipseSelection=graph.residency().selection
      const invalidEllipse=await checkReject(()=>graph.select({shape:"ellipse",min:[0,0,-1],max:[0.0001,1,1]}))
      const plan=graph.plan()
      const retainedStorage=graph.residency()
      view.setDistribution("cumulative")
      view.setEqualTail(true)
      const ellipseRanks=await view.inspectEqualTail()
      await graph.select(empty)
      const pendingRanks=await checkReject(()=>view.inspectEqualTail())
      view.redraw()
      const emptyRanks=await view.inspectEqualTail()
      const markerStorage=graph.residency()
      view.destroy()
      view=null
      const closed=await checkReject(()=>graph.select(full))
      const cleanup={releaseSource,releaseCompacted}
      const releasedStorage=graph.residency()

      // A checked f32 projection guard invalidates the compacted linked view.
      const fault=await runtime.prepare(faultySource,"fault",[[-1,0],[1,1]],[],{resident:true})
      const guardGraph=await runtime.prepareLinkedCompaction(fault)
      const guarded=await guardGraph.select(full)
      view=await createView(root,runtime,{renderer:"webgpu",labels:false,onError:e=>errors.push(e.message)})
      view.update(guarded)
      await view.ready()
      const beforeGuardInspect=maps
      const guard=await guardGraph.projectionErrors()
      const guardedStats=await view.selection()
      view.setEqualTail(true)
      const guardedRanks=await view.inspectEqualTail()
      view.destroy()
      view=null
      fault.resident.destroy()

      const tiny=await runtime.prepare(source,"terrain_stream",[[0,0],[1,1]],[],{resident:true})
      const tinyGraph=await runtime.prepareLinkedCompaction(tiny)
      const beforeSparseDraw=maps
      view=await createView(root,runtime,{renderer:"webgpu",labels:false,onError:e=>errors.push(e.message)})
      view.update(tiny)
      await view.ready()
      const ordinary=tiny.resident.linkedMarks
      const sparse=await tinyGraph.select({min:[0,0,0],max:[0,0,0]})
      view.update(sparse)
      await view.ready()
      const afterSparseDraw=maps
      const sparseStats=await view.selection()
      const sparsePlan=tinyGraph.plan()
      view.setEqualTail(true)
      const sparseRanks=await view.inspectEqualTail()
      let lit
      if(textureTarget){
        const texture=window.linkedTestTexture
        const pitch=Math.ceil(texture.width*4/256)*256
        const buffer=device.createBuffer({size:pitch*texture.height,usage:GPUBufferUsage.COPY_DST|GPUBufferUsage.MAP_READ})
        try{
          const encoder=device.createCommandEncoder()
          encoder.copyTextureToBuffer({texture},{buffer,bytesPerRow:pitch},[texture.width,texture.height])
          device.queue.submit([encoder.finish()])
          await buffer.mapAsync(GPUMapMode.READ)
          const px=new Uint8Array(buffer.getMappedRange())
          const dims=runtime.linkLayout(600,360)
          const dpr=texture.width/600
          lit=["main","projection"].map(key=>{
            const [x,y,w,h]=dims[key]
            const at=(x,y)=>Math.floor(y*dpr)*pitch+Math.floor(x*dpr)*4
            const base=at(x+w*.15,y+h*.15)
            const center=at(x+w/2,y+h/2)
            let active=0
            for(let dy=-5;dy<=5;dy++)for(let dx=-5;dx<=5;dx++){
              const i=center+dy*pitch+dx*4
              if(Math.max(...[0,1,2].map(c=>px[i+c]-px[base+c]))>30)active++
            }
            return active
          })
        }finally{buffer.destroy()}
      }
      view.destroy()
      view=null
      tiny.resident.destroy()
      // The compute API can also retain the ordinal maps without allocating
      // a presentation canvas. Never return the stale forward suffix.
      const samples=Array.from({length:17*17},(_,i)=>[i%17,Math.floor(i/17)])
      const next=await runtime.prepare(source,"terrain_stream",samples,[],{resident:true})
      const sizes=await Promise.all([0,13,18].map(columns=>checkReject(()=>runtime.prepareLinkedCompaction(next,
        {sourceGrid:{canvas:document.createElement("canvas"),columns}}))))
      const indexed=await runtime.prepareLinkedCompaction(next,{sourceIndex:true})
      next.resident.destroy()
      const pending=await checkReject(()=>indexed.inspectSourceIndices())
      const events=[]
      for(const lo of [0,8,20]){
        await indexed.select({min:[lo,0,0],max:[lo+8,16,40]})
        const result=await indexed.inspectSourceIndices()
        const original=await indexed.inspectSourceRow(8,{point:true})
        events.push({revision:result.revision,ordinals:Array.from(result.ordinals),original})
      }
      const badOrdinal=await checkReject(()=>indexed.inspectSourceRow(samples.length))
      const focusUnavailable=await checkReject(()=>indexed.focusSourceRow(0))
      const accounting=indexed.residency()
      indexed.destroy()
      const released=await checkReject(()=>indexed.inspectSourceRow(0))
      const sourceInspection={unindexed,focusUnavailable,sizes,pending,events,badOrdinal,accounting,released,plan:indexed.plan()}
      return {sourceInspection,plan,forged,foreign,early,invalid,closed,retained,reused,sourceHeld,cleanup,before,stats,histogram,
        afterExplicit,afterEmptyDraw,emptyStats,beforeGuardInspect,guard,guardedStats,errors,inputReleased:!input.locked,
        ellipseRanks,emptyRanks,markerStorage,pendingRanks,guardedRanks,sparseRanks,
        retainedStorage,releasedStorage,beforeEllipse,afterEllipseDraw,ellipseStats,ellipseBins,ellipseSelection,invalidEllipse,
        beforeSparseDraw,afterSparseDraw,ordinary,sparsePlan,sparseStats,directDraws,lit}
    }finally{
      view?.destroy()
      graph?.destroy()
      sourceChart?.resident?.destroy()
      runtime.destroy()
      other.destroy()
      root.remove()
      GPUBuffer.prototype.mapAsync=originalMap
      GPUBuffer.prototype.destroy=originalDestroy
      GPURenderPassEncoder.prototype.draw=originalDirectDraw
      GPURenderPassEncoder.prototype.drawIndirect=originalDraw
      GPUComputePassEncoder.prototype.dispatchWorkgroupsIndirect=originalDispatch
    }
  },{pieces,repeats,rows,source,faultySource,textureTarget})

  assert.deepEqual(errors,[])
  assert.deepEqual(observed.errors,[])
  const index=observed.sourceInspection
  assert.match(index.unindexed,/not requested/)
  for(const why of index.sizes)assert.match(why,/column count/)
  assert.match(index.pending,/Select a compacted range/)
  assert.match(index.badOrdinal,/ordinal/)
  assert.match(index.released,/closed/)
  assert.equal(index.plan.sourceIndex.abi,"viz-lang:compaction-source-index@1")
  assert.equal(index.plan.sourceGrid,undefined)
  assert.ok(index.focusUnavailable)
  assert.equal(index.plan.workspaceBytes.sourceIndex,17*17*8)
  assert.ok(index.plan.stages.includes("scatter_indexed"))
  assert.equal(index.accounting.automaticReadbackBytes,0)
  assert.equal(index.accounting.explicitInspectionBytes,3*4+2*9*17*4+3*4+2*16)
  for(const [i,start] of [0,8,20].entries()){
    const ordinals=Array.from({length:17*17},(_,i)=>i).filter(n=>n%17>=start&&n%17<=start+8)
    const revision=i+1
    assert.deepEqual(index.events[i],{revision,ordinals,original:{revision,ordinal:8,
      slot:i===2?null:8-start,point:i===2?null:[8,0,8]}})
  }
  assert.match(observed.forged,/live checked linked chart/)
  assert.match(observed.foreign,/live checked linked chart/)
  assert.match(observed.early,/Draw the current/)
  assert.match(observed.invalid,/ordered finite f32/)
  assert.match(observed.closed,/closed/)
  assert.equal(observed.retained,true)
  assert.equal(observed.reused,true)
  assert.equal(observed.inputReleased,true)
  assert.equal(observed.sourceHeld,0)
  assert.deepEqual(observed.cleanup,{releaseSource:1,releaseCompacted:1})
  assert.equal(observed.before.maps,0)
  assert.ok(observed.before.draws>=4)
  assert.ok(observed.before.dispatches>=4)
  assert.deepEqual(observed.before.transfers,{upload:64,readback:0,metadata:0,inspection:0,staging:0})
  assert.equal(observed.plan.automaticReadbackBytes,0)
  assert.equal(observed.plan.selectionUploadBytes,32)
  assert.equal(observed.plan.sourceCapacity,rows)
  assert.equal(observed.plan.peakLogicalBytes,2*rows*16+Math.ceil(rows/128)*4+280)
  assert.equal(observed.retainedStorage.leasedProjectionBytes,observed.plan.projectionBytes)
  assert.equal(observed.retainedStorage.workspaceLiveBytes,observed.plan.peakLogicalBytes-observed.plan.projectionBytes)
  assert.equal(observed.retainedStorage.selectionUploadBytes,128)
  assert.equal(observed.retainedStorage.mapsRequested,3)
  assert.equal(observed.retainedStorage.mapsCompleted,3)
  assert.equal(observed.releasedStorage.leasedProjectionBytes,0)
  assert.equal(observed.releasedStorage.workspaceLiveBytes,0)
  assert.equal(observed.releasedStorage.closed,true)
  assert.equal(observed.afterExplicit,2)
  assert.equal(observed.afterEmptyDraw,2)
  assert.deepEqual(observed.emptyStats,{total:0,selected:0,largest:0})
  assert.equal(observed.beforeGuardInspect,7)
  assert.equal(observed.retainedStorage.equalTailBytes,0)
  assert.equal(observed.markerStorage.equalTailBytes,32)
  assert.equal(observed.markerStorage.explicitInspectionBytes-observed.retainedStorage.explicitInspectionBytes,64)
  assert.equal(observed.markerStorage.automaticReadbackBytes,0)
  assert.equal(observed.releasedStorage.equalTailBytes,0)
  assert.match(observed.pendingRanks,/Draw the current compacted selection/)
  const empty={count:0,p10:null,p50:null,p90:null}
  assert.deepEqual(observed.emptyRanks,{all:empty,selected:empty})
  assert.deepEqual(observed.guardedRanks,observed.emptyRanks)
  const singleton={count:1,p10:8,p50:8,p90:8}
  assert.deepEqual(observed.sparseRanks,{all:singleton,selected:singleton})
  assert.equal(observed.guard,1)
  assert.deepEqual(observed.guardedStats,{total:0,selected:0,largest:0})

  assert.equal(observed.plan.linkedMarks.style,"point")
  assert.ok(observed.directDraws.some(([vertices,instances])=>vertices===rows&&instances===2))
  assert.equal(observed.ordinary.style,"cross")
  assert.ok(observed.directDraws.some(([vertices,instances])=>vertices===6&&instances===4))
  assert.deepEqual(observed.ordinary,observed.sparsePlan.linkedMarks)
  assert.ok(observed.sparsePlan.stages.includes("prepare_linked_sparse"))
  assert.equal(observed.sparsePlan.automaticReadbackBytes,0)
  assert.equal(observed.afterSparseDraw,observed.beforeSparseDraw)
  assert.deepEqual(observed.sparseStats,{total:1,selected:1,largest:1})
  if(textureTarget)assert.ok(observed.lit.every(pixels=>pixels>=8),JSON.stringify(observed.lit))

  assert.equal(observed.beforeEllipse,observed.afterEllipseDraw)
  assert.equal(observed.ellipseSelection.shape,"ellipse")
  assert.deepEqual(observed.plan.projectionAxes,["x","y"])
  assert.match(observed.plan.ellipse.definitionId,/^[a-f0-9]{64}$/)
  assert.match(observed.invalidEllipse,/snapped interval/)
  const ellipseHeights=[]
  for(let y=-12;y<=12;y++)for(let x=-12;x<=12;x++){
    const u=BigInt(x)*1024n/12n,v=BigInt(y)*1024n/12n
    if(u*u+v*v<=1048576n)ellipseHeights.push(x+y)
  }
  const low=Math.min(...ellipseHeights), high=Math.max(...ellipseHeights)
  const ellipseExpected=Array(16).fill(0)
  for(const height of ellipseHeights){
    const bin=Math.min(15,Math.floor(16*Math.fround((height-low)/(high-low))))
    ellipseExpected[bin]+=repeats
  }
  const ellipseRows=ellipseHeights.length*repeats
  const ordered=ellipseHeights.sort((x,y)=>x-y)
  const rank=q=>Math.min(15,Math.floor(16*Math.fround((ordered[Math.ceil(ordered.length*q/10)-1]-low)/(high-low))))
  const selectedRanks={count:ellipseRows,p10:rank(1),p50:rank(5),p90:rank(9)}
  assert.deepEqual(observed.ellipseRanks,{all:selectedRanks,selected:selectedRanks})
  assert.equal(observed.ellipseStats.total,ellipseRows)
  assert.equal(observed.ellipseStats.selected,ellipseRows)
  assert.deepEqual(observed.ellipseBins,[ellipseRows,ellipseRows,Math.max(...ellipseExpected),0,...ellipseExpected,...ellipseExpected])

  const all=Array(16).fill(0),selected=Array(16).fill(0)
  for(let y=0;y<25;y++)for(let x=0;x<25;x++){
    const u=Math.fround(x/24),v=Math.fround(y/24),height=Math.fround((x+y)/48)
    const bin=Math.min(15,Math.floor(height*16))
    all[bin]+=repeats
    if(u>=.25&&v>=.25&&u<=.75&&v<=.75&&height>=.25&&height<=.75)selected[bin]+=repeats
  }
  const totals={total:625*repeats,selected:selected.reduce((a,b)=>a+b,0),largest:Math.max(...all)}
  assert.deepEqual(observed.stats,totals)
  assert.deepEqual(observed.histogram,[totals.total,totals.selected,totals.largest,0,...all,...selected])
  console.log("Browser checked linked compaction",JSON.stringify({adapter,rows,totals,plan:observed.plan},null,2))
}finally{await browser.close()}
