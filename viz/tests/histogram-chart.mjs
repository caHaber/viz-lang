// Direct and compacted producers feed a second checked chart on the same
// device. Observe actual queue calls before any explicit inspection.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const web=new URL("../web/",import.meta.url)
const wasm=resolve(process.env.VIZ_WASM??"target/viz/viz.wasm")
const source=bins=>"pub chart cloud(x:f64,y:f64,z:f64){ compute gpu; missing reject; "+
  "link { projection x, y; histogram z, "+bins+"; } rows |> scatter3d(x,y,z); }"
const rows=[[0,0,0],[1,1,1],[.25,0,.5],[.75,1,.5],[.5,0,.25],[.875,1,.75],[0,1,.25],[1,0,.125]]
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:1000,height:880}})
  const errors=[]
  page.on("pageerror",e=>errors.push(e.message))
  await page.route("https://histogram.test/**",route=>{
    const path=new URL(route.request().url()).pathname.slice(1)
    if(!path)return route.fulfill({contentType:"text/html",body:"<!doctype html><body><div id='plot' style='width:850px;height:510px;position:relative'></div><canvas id='fraction' width='540' height='260'></canvas></body>"})
    if(path==="viz.wasm")return route.fulfill({contentType:"application/wasm",path:wasm})
    if(["engine","view","interaction","dot-motion","palettes","stream","compact","histogram-chart"].some(name=>path===name+".js"))
      return route.fulfill({contentType:"text/javascript",body:readFileSync(new URL(path,web))})
    return route.abort()
  })
  await page.goto("https://histogram.test/")
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter,"Histogram chart test needs browser WebGPU")
  if(adapter.software)assert.equal(process.env.VIZ_ALLOW_SOFTWARE_GPU,"1")
  await page.evaluate(async()=>{
    const {createRuntime}=await import("/engine.js")
    const {createView}=await import("/view.js")
    const runtime=await createRuntime()
    const device=await runtime.device()
    const failures=[]
    device.addEventListener("uncapturederror",e=>failures.push(e.error.message))
    const output=document.querySelector("#fraction")
    const view=await createView(document.querySelector("#plot"),runtime,{renderer:"webgpu",labels:false})
    const calls={mapped:0,copies:0,written:0,submits:0,groups:0,childBuffers:0}
    for(const [proto,name,observe] of [
      [GPUDevice.prototype,"createBuffer",({label})=>{if(label?.startsWith("Histogram chart "))calls.childBuffers++}],
      [GPUCommandEncoder.prototype,"copyBufferToBuffer",(_,a,b,c,size)=>calls.copies+=size],
      [GPUQueue.prototype,"writeBuffer",(b,offset,v,start,count)=>calls.written+=count??v.byteLength],
      [GPUQueue.prototype,"submit",()=>calls.submits++],
      [GPUBuffer.prototype,"mapAsync",()=>calls.mapped++],
      [GPUComputePassEncoder.prototype,"dispatchWorkgroups",()=>calls.groups++],
    ]){
      const invoke=proto[name]
      proto[name]=function(...args){observe(...args);return invoke.apply(this,args)}
    }
    const rejects=async(fn,why)=>{
      try{await fn()}catch(error){if(!why.test(error.message))throw error;return}
      throw Error("Unexpected success for "+why)
    }
    window.fixture={runtime,device,view,output,failures,calls,rejects}
  })
  const run=async(bins,counted)=>page.evaluate(async({source,rows,counted})=>{
    const {runtime,view,output,device,calls,rejects}=window.fixture
    const want=runtime.compiler.histogramChart(source,"cloud",rows.length,{counted})
    const original=await runtime.prepare(source,"cloud",rows,[],{resident:true})
    const full={min:[0,0,0],max:[1,1,1]}
    const workspace=counted?await runtime.prepareLinkedCompaction(original):null
    const chart=workspace?await workspace.select(full):original
    if(workspace)original.resident.destroy()
    view.update(chart)
    await view.ready()
    const before={...calls}
    const attach=(producer,options={})=>runtime.attachHistogramChart(producer,{canvas:output,...options})
    await rejects(()=>attach({...chart,resident:chart.resident}),/live checked linked chart/)
    await rejects(()=>attach(chart,{expectedId:"other plan"}),/identity changed/)
    await rejects(()=>attach(chart,{source:"pub chart bad(y:f64){missing reject; line(y,y);}",name:"bad"}),/resident GPU scatter/)
    const child=await attach(chart,{expectedId:want.id})
    if(window.fixture.priorKey)await rejects(()=>child.inspect({expected:window.fixture.priorKey}),/current revision|Draw the current/)
    await rejects(()=>attach(chart),/already supplies/)
    view.redraw()
    await view.ready()
    const initial=child.state()
    if(window.fixture.priorKey){
      if(initial.revision.producer===window.fixture.priorKey.producer)throw Error("Producer token was reused")
      await rejects(()=>child.inspect({expected:window.fixture.priorKey}),/current revision/)
    }
    window.fixture.priorKey=initial.revision
    view.rotate(.08,-.07)
    view.setDistribution("cumulative")
    view.setEqualTail(true)
    await view.ready()
    const unchanged=child.state()
    output.width+=8
    view.redraw()
    await view.ready()
    const resized=child.state()
    const prior={...calls}
    view.brush([0,0,.5,1])
    await view.ready()
    const brush=child.state()
    const automatic={...calls}
    const all=await child.inspect({expected:brush.revision})
    const one=await child.inspect({bin:Math.floor(want.bins/2),counts:true})
    const after={...calls}
    if(workspace){
      const use=workspace.residency()
      if(use.inspectionSubmissions!==2||use.mapsCompleted!==2||use.inspectionStagingLiveBytes!==0||
         use.inspectionStagingPeakBytes!==all.bytes||use.explicitInspectionBytes!==all.bytes+32)
        throw Error("Missing consumer inspection work from the workspace")
    }
    await rejects(()=>child.inspect({bin:want.bins}),/zero-based/)
    await rejects(()=>child.inspect({expected:initial.revision}),/current revision/)
    const pending=child.inspect({bin:0})
    view.brush([.75,0,1,1])
    await view.ready()
    const stale=await pending
    await device.queue.onSubmittedWorkDone()
    const next=await child.inspect()
    let changed=null,empty=null,excluded=null
    if(workspace){
      const lower={min:[0,0,0],max:[1,0,1]},upper={min:[0,1,0],max:[1,1,1]}
      await workspace.select(lower)
      await rejects(()=>child.inspect(),/Draw the current/)
      view.redraw();await view.ready()
      const a=await child.inspect()
      await workspace.select(upper)
      view.redraw();await view.ready()
      const b=await child.inspect()
      changed=[a,b]
      await workspace.select({min:[2,2,2],max:[3,3,3]})
      view.redraw();await view.ready()
      empty=await child.inspect()
      await workspace.select(full)
      view.redraw();await view.ready()
    }
    const plan=child.plan()
    const descriptor=runtime.compiler.closure("use std::charts::brush_fraction;","brush_fraction").source
    const channel=runtime.compiler.fields(descriptor,"brush_fraction").find(f=>f.id==="marks/0/y")
    const edit=value=>runtime.compiler.preview(descriptor,"brush_fraction",[{id:channel.id,hash:channel.hash,value}]).source
    const inverse=edit("1.0 - selected / total")
    child.destroy()
    const reversed=await attach(chart,{source:inverse})
    view.redraw();await view.ready()
    const reverse={plan:reversed.plan(),result:await reversed.inspect()}
    reversed.destroy()
    const invalid=await attach(chart,{source:edit("1.25")})
    view.redraw();await view.ready()
    excluded=await invalid.inspect()
    const retired=invalid.inspect()
    invalid.destroy()
    const afterDestroy=await retired
    const replacement=await attach(chart)
    view.redraw();await view.ready()
    await rejects(()=>replacement.inspect({expected:next.revision}),/current revision/)
    window.fixture.close=()=>{chart.resident.destroy();return replacement.state()}
    return {initial,unchanged,resized,brush,plan,want,before,prior,automatic,after,all,one,next,stale,changed,
      empty,reverse,excluded,afterDestroy,closed:child.state().closed}
  },{source:source(bins),rows,counted})
  function oracle(bins,brush){
    return Array.from({length:bins},(_,bin)=>{
      const values=rows.filter(p=>Math.min(bins-1,Math.floor(p[2]*bins))===bin)
      const selected=values.filter(p=>brush(p[0])).length
      return values.length?[Math.fround((bin+.5)/bins),Math.fround(selected/values.length),0,1]:[0,0,0,0]
    })
  }
  function checkMarks(observed,expected){
    assert.equal(observed.length,expected.length)
    for(const [i,mark] of observed.entries()){
      assert.deepEqual(mark.slice(2),expected[i].slice(2))
      for(const axis of [0,1])assert.ok(Math.abs(mark[axis]-expected[i][axis])<=2**-21,
        "Unexpected device mark "+i+" at axis "+axis)
    }
  }
  function mixedOracle(points,bins,line){
    const limits=[0,1,2].map(axis=>{
      const coordinates=points.map(p=>p[axis])
      const low=Math.min(...coordinates),high=Math.max(...coordinates)
      return low===high?[low-1,high+1]:[low,high]
    })
    const counters=Array.from({length:bins},()=>[0,0])
    const bin=(n,k)=>Math.min(k-1,Math.floor(n*k))
    for(const point of points){
      const [x,y,z]=point.map((v,i)=>(v-limits[i][0])/(limits[i][1]-limits[i][0]))
      let index=bin(z,bins)
      if(line){
        const [column,row]=[x,y].map(n=>bin(n,32))
        if(line.row!==undefined){if(row!==line.row)continue;index=column}
        else{if(column!==line.column)continue;index=row}
      }
      counters[index][0]++
      if(x<=.5)counters[index][1]++
    }
    return counters.map(([total,selected],i)=>total?[(i+.5)/bins,selected/total,0,1]:[0,0,0,0])
  }
  for(const [bins,counted] of [[7,false],[128,false],[4,true]]){
    const r=await run(bins,counted)
    assert.deepEqual(r.plan,r.want)
    assert.ok(!Object.hasOwn(r.plan,"transportWgsl"))
    assert.equal(r.plan.storageBytes,32*bins+32)
    assert.equal(r.initial.updates,1)
    assert.equal(r.initial.dispatches,3)
    assert.equal(r.initial.draws,1)
    assert.equal(r.initial.additionalSubmissions,0)
    assert.deepEqual(r.initial.revision,r.unchanged.revision)
    assert.equal(r.unchanged.draws,1)
    assert.equal(r.resized.draws,2)
    assert.equal(r.resized.dispatches,3)
    assert.equal(r.brush.draws,3)
    assert.equal(r.brush.dispatches,6)
    assert.equal(r.brush.uniformUploadBytes,r.resized.uniformUploadBytes)
    assert.equal(r.automatic.submits-r.prior.submits,1)
    assert.equal(r.automatic.childBuffers-r.before.childBuffers,4)
    assert.equal(r.automatic.copies,r.before.copies)
    assert.equal(r.automatic.mapped,r.before.mapped)
    assert.equal(r.automatic.written-r.prior.written,8) // brush edge and active flag on the producer
    assert.equal(r.all.guard,0)
    assert.equal(r.all.bytes,8+16*bins)
    assert.equal(r.one.bytes,32)
    assert.equal(r.after.copies-r.automatic.copies,8+16*bins+32)
    assert.equal(r.after.mapped-r.automatic.mapped,2)
    assert.equal(r.one.selected,1)
    assert.equal(r.one.total,2)
    assert.equal(r.stale,null)
    assert.equal(r.afterDestroy,null)
    assert.equal(r.closed,true)
    checkMarks(r.all.marks,oracle(bins,x=>x<=.5))
    checkMarks(r.next.marks,oracle(bins,x=>x>=.75))
    assert.notEqual(r.next.revision.histogram,r.all.revision.histogram)
    if(counted){
      assert.notEqual(r.changed[0].revision.range,r.changed[1].revision.range)
      assert.notDeepEqual(r.changed[0].marks,r.changed[1].marks)
      assert.equal(r.empty.guard,0)
      assert.equal(r.empty.plotted,0)
      assert.deepEqual(r.empty.marks,[])
    }
    assert.notEqual(r.reverse.plan.definition,r.plan.definition)
    assert.equal(r.reverse.plan.producerHistogramHash,r.plan.producerHistogramHash)
    checkMarks(r.reverse.result.marks,r.next.marks.map(([x,y,z,on])=>[x,on?Math.fround(1-y):0,z,on]))
    assert.equal(r.excluded.guard,2)
    assert.deepEqual(r.excluded.marks,[])
    const png=await page.locator("#fraction").screenshot()
    const colored=await page.evaluate(async encoded=>{
      const image=await createImageBitmap(await (await fetch("data:image/png;base64,"+encoded)).blob())
      const canvas=new OffscreenCanvas(image.width,image.height)
      const ctx=canvas.getContext("2d")
      ctx.drawImage(image,0,0)
      const pixels=ctx.getImageData(0,0,image.width,image.height).data
      let blue=0
      for(let i=0;i<pixels.length;i+=4)if(pixels[i+2]>pixels[i]+50)blue++
      return blue
    },png.toString("base64"))
    assert.ok(colored>24,"Expected projected points in the presented second chart")
    assert.ok((await page.evaluate(()=>window.fixture.close())).closed)
  }
  for(const counted of [false,true]){
    const density=await page.evaluate(async({src,rows,counted})=>{
      const {runtime,view,output,device,calls,rejects}=window.fixture
      const recipe=runtime.compiler.histogramChart(src,"cloud",rows.length,{counted,port:"density-line"})
      const original=await runtime.prepare(src,"cloud",rows,[],{resident:true})
      const workspace=counted?await runtime.prepareLinkedCompaction(original):null
      const chart=workspace?await workspace.select({min:[0,0,0],max:[1,1,1]}):original
      if(workspace)original.resident.destroy()
      view.update(chart)
      await view.ready()
      view.setProjection("points")
      view.clearSelection()
      await view.ready()
      const attach=(line)=>runtime.attachHistogramChart(chart,{canvas:output,line,expectedId:recipe.id})
      await rejects(()=>attach({row:0}),/Draw checked projection density/)
      view.setProjection("density")
      await view.ready()
      await rejects(()=>attach({row:32}),/row or column/)
      const child=await attach({row:0})
      view.redraw()
      await view.ready()
      const initial=child.state()
      const row=await child.inspect()
      const callsBefore={...calls}
      const activity={...chart.resident.interaction}
      const moves=await Promise.all([child.setLine({row:4}),child.setLine({column:31})])
      const callsAfter={...calls}
      const activityAfter={...chart.resident.interaction}
      const moved=child.state()
      if(await child.setLine({column:31}))throw Error("Repeated selector submitted")
      await device.queue.onSubmittedWorkDone()
      const column=await child.inspect({bin:31,counts:true})
      await rejects(()=>child.inspect({expected:initial.revision}),/current revision/)
      const pending=child.inspect()
      await child.setLine({row:1})
      const stale=await pending
      const empty=await child.inspect({bin:0,counts:true})
      output.width=100
      view.brush([.5,0,1,1])
      await view.ready()
      const invalid=child.state()
      const parentAfter=chart.resident.interaction.render_submissions
      output.width=540
      view.redraw()
      await view.ready()
      const restored=child.state()
      view.setProjection("points")
      await view.ready()
      const off=child.state()
      if(await child.setLine({row:31}))throw Error("Inactive density submitted a selector move")
      view.setProjection("density")
      await view.ready()
      const resumed=await child.inspect({bin:31,counts:true})
      if(workspace){
        await workspace.select({min:[2,2,2],max:[3,3,3]})
        view.redraw()
        await view.ready()
        const noRows=await child.inspect({bin:31,counts:true})
        if(noRows.guard||noRows.plotted||noRows.marks.length||noRows.total)throw Error("Valid empty line exposed marks")
      }
      chart.resident.destroy()
      const closed=child.state().closed
      return {recipe,initial,row,activity,activityAfter,moves,callsBefore,callsAfter,moved,column,stale,empty,
        invalid,parentAfter,restored,off,resumed,closed}
    },{src:source(7).replace("projection x, y; histogram z","projection z, x; histogram y"),rows,counted})
    const {recipe,initial,row,activity,activityAfter,moves,callsBefore,callsAfter,moved,column,stale,empty,
      invalid,parentAfter,restored,off,resumed,closed}=density
    assert.equal(recipe.port,"density-line")
    assert.equal(recipe.bins,32)
    assert.equal(initial.storageBytes,1056)
    assert.equal(initial.selectorBytes,4)
    assert.equal(initial.selectorUploadBytes,4)
    assert.equal(initial.sharedDensityBytes,8216)
    assert.equal(initial.sharedHistogramBytes,0)
    assert.equal(initial.varyingAxis,"z")
    const expected=Array.from({length:32},(_,bin)=>{
      const hit=rows.some(p=>p[0]===0&&Math.min(31,Math.floor(p[2]*32))===bin)
      return hit?[(bin+.5)/32,1,0,1]:[0,0,0,0]
    })
    checkMarks(row.marks,expected)
    assert.deepEqual(moves,[true,true])
    assert.deepEqual(activity,activityAfter)
    assert.equal(callsAfter.groups-callsBefore.groups,3)
    assert.equal(callsAfter.submits-callsBefore.submits,1)
    assert.equal(callsAfter.written-callsBefore.written,4)
    assert.equal(callsAfter.copies-callsBefore.copies,0)
    assert.equal(callsAfter.mapped-callsBefore.mapped,0)
    assert.equal(moved.selectorUploadBytes,8)
    assert.equal(moved.additionalSubmissions,1)
    assert.equal(moved.varyingAxis,"x")
    assert.deepEqual(moved.lineExtent,[31/32,1])
    assert.equal(moved.revision.density,initial.revision.density)
    assert.equal(moved.revision.line,initial.revision.line+1)
    assert.equal(column.total,1)
    assert.equal(column.selected,1)
    assert.deepEqual(column.marks,[[31.5/32,1,0,1]])
    assert.equal(empty.plotted,0)
    assert.equal(empty.total,0)
    assert.deepEqual(empty.marks,[])
    assert.equal(stale,null)
    assert.equal(invalid.suspended,"viewport")
    assert.equal(invalid.revision,null)
    assert.ok(parentAfter>activityAfter.render_submissions)
    assert.equal(restored.suspended,null)
    assert.equal(off.suspended,"density-inactive")
    assert.equal(off.revision,null)
    assert.deepEqual(resumed.densityLine,{row:31})
    assert.equal(resumed.total,1)
    assert.equal(resumed.selected,1)
    assert.equal(closed,true)
  }
  for(const counted of [false,true]){
    const dual=await page.evaluate(async({src,rows,counted})=>{
      const {runtime,view,output,calls,rejects}=window.fixture
      const second=Object.assign(document.createElement("canvas"),{width:540,height:260})
      document.body.append(second)
      const original=await runtime.prepare(src,"cloud",rows,[],{resident:true})
      const workspace=counted?await runtime.prepareLinkedCompaction(original):null
      const chart=workspace?await workspace.select({min:[0,0,0],max:[1,1,1]}):original
      if(workspace)original.resident.destroy()
      view.update(chart)
      view.setProjection("points")
      view.clearSelection()
      await view.ready()
      const attach=(canvas,opts={})=>runtime.attachHistogramChart(chart,{canvas,...opts})
      const primary=await attach(output)
      await rejects(()=>attach(second),/already|slot|primary/i)
      await rejects(()=>attach(second,{slot:"primary"}),/already|slot|primary/i)
      await rejects(()=>attach(output,{slot:"secondary"}),/unused WebGPU canvas/)
      await rejects(()=>attach(second,{slot:"third"}),/slot|primary|secondary/i)
      const secondary=await attach(second,{slot:"secondary"})
      await rejects(()=>attach(document.createElement("canvas"),{slot:"secondary"}),/already|slot|secondary/i)
      view.redraw();await view.ready()
      const joint=runtime.histogramCharts(chart)
      const p0=primary.state(),s0=secondary.state()
      view.rotate(.08,-.07);await view.ready()
      const pCam=primary.state(),sCam=secondary.state()
      const before={...calls}
      view.brush([0,0,.5,1]);await view.ready()
      const afterBrush={...calls}
      const pBrush=primary.state(),sBrush=secondary.state()
      await rejects(()=>secondary.inspect({expected:pBrush.revision}),/current revision/)
      await rejects(()=>primary.inspect({expected:sBrush.revision}),/current revision/)
      const pAll=await primary.inspect({expected:pBrush.revision})
      const sAll=await secondary.inspect({expected:sBrush.revision})
      const afterInspect={...calls}
      const wsRes=workspace?workspace.residency():null
      const desc=runtime.compiler.closure("use std::charts::brush_fraction;","brush_fraction").source
      const ch=runtime.compiler.fields(desc,"brush_fraction").find(f=>f.id==="marks/0/y")
      const edit=v=>runtime.compiler.preview(desc,"brush_fraction",[{id:ch.id,hash:ch.hash,value:v}]).source
      primary.destroy();secondary.destroy()
      const pInv=await attach(output,{source:edit("1.0 - selected / total")})
      const sBad=await attach(second,{slot:"secondary",source:edit("1.25")})
      view.redraw();await view.ready()
      const pIso=await pInv.inspect(),sIso=await sBad.inspect()
      // A suspended viewport should not invalidate its sibling or the producer.
      second.width=40
      view.brush([.75,0,1,1]);await view.ready()
      const active=await pInv.inspect(),suspended=runtime.histogramCharts(chart)
      sBad.destroy()
      const detached={sClosed:sBad.state().closed,pClosed:pInv.state().closed,slots:Object.keys(runtime.histogramCharts(chart).views)}
      second.width=540
      const reattached=await attach(second,{slot:"secondary"})
      view.redraw();await view.ready()
      const rNext=await reattached.inspect()
      chart.resident.destroy()
      const destroyed={pClosed:pInv.state().closed,sClosed:reattached.state().closed}
      second.remove()
      return {p0,s0,joint,active,suspended,pCam,sCam,before,afterBrush,afterInspect,pBrush,sBrush,pAll,sAll,wsRes,pIso,sIso,detached,rNext,destroyed}
    },{src:source(4),rows,counted})
    const {joint,p0,s0}=dual
    assert.deepEqual(joint.views,{primary:p0,secondary:s0})
    assert.notEqual(p0.revision.attachment,s0.revision.attachment)
    assert.equal(joint.referencedBytes,p0.sharedHistogramBytes+p0.sharedDomainBytes+p0.additionalPeakBytes+s0.additionalPeakBytes)
    assert.equal(joint.sharedDensityBytes,0)
    assert.equal(dual.suspended.views.secondary.suspended,"viewport")
    assert.equal(dual.suspended.views.secondary.revision,null)
    assert.equal(dual.active.guard,0)
    assert.deepEqual(dual.pCam.revision,dual.p0.revision)
    assert.deepEqual(dual.sCam.revision,dual.s0.revision)
    assert.equal(dual.pCam.draws,dual.p0.draws)
    assert.equal(dual.sCam.draws,dual.s0.draws)
    assert.equal(dual.pBrush.uniformUploadBytes,dual.p0.uniformUploadBytes)
    assert.equal(dual.sBrush.uniformUploadBytes,dual.s0.uniformUploadBytes)
    assert.equal(dual.afterBrush.submits-dual.before.submits,1)
    assert.equal(dual.afterBrush.copies,dual.before.copies)
    assert.equal(dual.afterBrush.mapped,dual.before.mapped)
    assert.equal(dual.afterInspect.copies-dual.afterBrush.copies,dual.pAll.bytes+dual.sAll.bytes)
    assert.equal(dual.afterInspect.mapped-dual.afterBrush.mapped,2)
    if(counted)assert.equal(dual.wsRes.explicitInspectionBytes,dual.pAll.bytes+dual.sAll.bytes)
    const exp=oracle(4,x=>x<=.5)
    checkMarks(dual.pAll.marks,exp)
    checkMarks(dual.sAll.marks,exp)
    assert.equal(dual.pIso.guard,0)
    assert.equal(dual.sIso.guard,2)
    assert.deepEqual(dual.sIso.marks,[])
    checkMarks(dual.pIso.marks,exp.map(([x,y,z,on])=>[x,on?Math.fround(1-y):0,z,on]))
    assert.deepEqual(dual.detached,{sClosed:true,pClosed:false,slots:["primary"]})
    assert.notEqual(dual.sBrush.revision.attachment,dual.rNext.revision.attachment)
    checkMarks(dual.rNext.marks,oracle(4,x=>x>=.75))
    assert.deepEqual(dual.destroyed,{pClosed:true,sClosed:true})
  }
  for(const counted of [false,true]){
    const mixed=await page.evaluate(async({src,rows,counted})=>{
      const {runtime,view,output,device,calls,rejects}=window.fixture
      const second=Object.assign(document.createElement("canvas"),{width:540,height:260})
      document.body.append(second)
      const original=await runtime.prepare(src,"cloud",rows,[],{resident:true})
      const workspace=counted?await runtime.prepareLinkedCompaction(original):null
      const chart=workspace?await workspace.select({min:[0,0,0],max:[1,1,1]}):original
      if(workspace)original.resident.destroy()
      view.update(chart)
      view.setProjection("density")
      view.setDistribution("histogram")
      view.setEqualTail(false)
      view.clearSelection()
      await view.ready()
      const histogram=await runtime.attachHistogramChart(chart,{canvas:output})
      const density=await runtime.attachHistogramChart(chart,{canvas:second,slot:"secondary",line:{row:0}})
      view.redraw();await view.ready()
      const initial=runtime.histogramCharts(chart)
      view.rotate(.08,-.07);await view.ready()
      const camera=runtime.histogramCharts(chart)
      const before={...calls}
      view.brush([0,0,.5,1]);await view.ready()
      const preInspection={...calls}
      const brushed=runtime.histogramCharts(chart)
      await rejects(()=>density.inspect({expected:initial.views.secondary.revision}),/current revision/)
      await rejects(()=>histogram.inspect({expected:brushed.views.secondary.revision}),/current revision/)
      const h=await histogram.inspect(),d=await density.inspect()
      const afterInspection={...calls}
      const moved=await density.setLine({column:0})
      await device.queue.onSubmittedWorkDone()
      const postMove={...calls}
      const duringMove=runtime.histogramCharts(chart)
      await rejects(()=>density.inspect({expected:brushed.views.secondary.revision}),/current revision/)
      const movedMarks=await density.inspect()
      view.setProjection("points");await view.ready()
      const suspended=runtime.histogramCharts(chart)
      const active=await histogram.inspect({expected:h.revision})
      await rejects(()=>density.inspect({expected:movedMarks.revision}),/Draw the current|current revision/)
      view.setProjection("density");await view.ready()
      await rejects(()=>runtime.attachHistogramChart(chart,{canvas:second,slot:"secondary",line:{row:32}}),/already|row or column/i)
      const resumed=await density.inspect()
      const ranges=[]
      if(workspace){
        await density.setLine({row:16})
        for(const y of [0,1]){
          const old=[histogram.state().revision,density.state().revision]
          const {mapped,copies}=calls
          await workspace.select({min:[0,y,0],max:[1,y,1]})
          await rejects(()=>histogram.inspect({expected:old[0]}),/Draw the current|current revision/)
          await rejects(()=>density.inspect({expected:old[1]}),/Draw the current|current revision/)
          view.redraw();await view.ready()
          if(calls.mapped!==mapped||calls.copies!==copies)throw Error("Range redraw read back device data")
          ranges.push([await histogram.inspect(),await density.inspect()])
        }
      }
      const survivor=histogram.state()
      density.destroy()
      const detached=runtime.histogramCharts(chart)
      chart.resident.destroy()
      second.remove()
      return {initial,camera,before,preInspection,brushed,h,d,afterInspection,moved,postMove,duringMove,movedMarks,
        suspended,active,resumed,ranges,survivor,detached,closed:histogram.state().closed}
    },{src:source(4),rows,counted})
    const {initial,camera,before,preInspection,brushed,h,d,afterInspection,moved,postMove,duringMove,movedMarks,
      suspended,active,resumed,ranges,survivor,detached,closed}=mixed
    const {primary,secondary}=initial.views
    assert.deepEqual(camera,initial)
    assert.equal(initial.sharedHistogramBytes,primary.sharedHistogramBytes)
    assert.equal(initial.sharedDensityBytes,secondary.sharedDensityBytes)
    assert.equal(initial.referencedBytes,primary.sharedDomainBytes+primary.sharedHistogramBytes+
      secondary.sharedDensityBytes+primary.additionalPeakBytes+secondary.additionalPeakBytes)
    for(const slot of ["primary","secondary"]){
      const old=initial.views[slot],next=brushed.views[slot]
      assert.equal(next.revision.histogram,old.revision.histogram+1)
      assert.equal(next.dispatches,old.dispatches+3)
      assert.equal(next.draws,old.draws+1)
      assert.equal(next.uniformUploadBytes,old.uniformUploadBytes)
    }
    assert.equal(preInspection.submits-before.submits,1)
    assert.equal(preInspection.groups-before.groups,counted?7:8) // Counted histogram uses an indirect dispatch.
    assert.equal(preInspection.written-before.written,8)
    assert.equal(preInspection.copies,before.copies)
    assert.equal(preInspection.mapped,before.mapped)
    assert.equal(afterInspection.copies-preInspection.copies,h.bytes+d.bytes)
    assert.equal(afterInspection.mapped-preInspection.mapped,2)
    checkMarks(h.marks,mixedOracle(rows,4))
    checkMarks(d.marks,mixedOracle(rows,32,{row:0}))
    assert.equal(moved,true)
    assert.deepEqual(duringMove.views.primary.revision,h.revision)
    assert.equal(duringMove.views.primary.draws,brushed.views.primary.draws)
    assert.equal(postMove.submits-afterInspection.submits,1)
    assert.equal(postMove.groups-afterInspection.groups,3)
    assert.equal(postMove.written-afterInspection.written,4)
    assert.equal(postMove.copies,afterInspection.copies)
    assert.equal(postMove.mapped,afterInspection.mapped)
    checkMarks(movedMarks.marks,mixedOracle(rows,32,{column:0}))
    assert.equal(suspended.views.secondary.suspended,"density-inactive")
    assert.deepEqual(suspended.views.primary.revision,h.revision)
    assert.deepEqual(active.marks,h.marks)
    assert.deepEqual(resumed.marks,movedMarks.marks)
    for(const [y,[histogram,line]] of ranges.entries()){
      const subset=rows.filter(p=>p[1]===y)
      assert.equal(subset.length,4)
      checkMarks(histogram.marks,mixedOracle(subset,4))
      checkMarks(line.marks,mixedOracle(subset,32,{row:16}))
    }
    if(counted){
      assert.equal(ranges.length,2)
      assert.notDeepEqual(ranges[0][0].marks,ranges[1][0].marks)
      assert.notDeepEqual(ranges[0][1].marks,ranges[1][1].marks)
    }
    assert.deepEqual(detached.views,{primary:survivor})
    assert.equal(detached.sharedDensityBytes,0)
    assert.equal(closed,true)
  }
  await page.evaluate(async({src,rows})=>{
    const {runtime,view,output,rejects}=window.fixture
    const invalidSource=src.replace("scatter3d(x,y,z)","scatter3d(x,y,sqrt(z))")
    const chart=await runtime.prepare(invalidSource,"cloud",[[0,0,-1],...rows],[],{resident:true})
    const child=await runtime.attachHistogramChart(chart,{canvas:output})
    view.update(chart)
    await view.ready()
    const result=await child.inspect()
    if(result.guard!==1||result.marks.length)throw Error("Failed producer exposed marks")
    child.destroy()
    view.setProjection("density")
    await view.ready()
    const line=await runtime.attachHistogramChart(chart,{canvas:output,line:{column:0}})
    view.redraw()
    await view.ready()
    const guardedLine=await line.inspect({bin:0,counts:true})
    if(guardedLine.guard!==1||guardedLine.plotted||guardedLine.marks.length||guardedLine.total!==undefined)
      throw Error("Failed density producer exposed data")
    chart.resident.destroy()
    await rejects(()=>runtime.attachHistogramChart(chart,{canvas:output}),/live checked linked chart/)
    view.destroy()
    runtime.destroy()
  },{src:source(4),rows})
  assert.deepEqual(await page.evaluate(()=>window.fixture.failures),[])
  assert.deepEqual(errors,[])
  console.log("Checked histogram chart, guarded projections, queue traffic, revisions and rendered points passed on",adapter.software?"software":"hardware","WebGPU")
}finally{await browser.close()}
