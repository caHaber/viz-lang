// Browser parity for opt-in linked projection density. This test serves the
// live host modules with a separately staged compiler Wasm image.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {launchChrome,webGpuAdapter} from "./chrome.mjs"

const web=new URL("../web/",import.meta.url)
const wasm=resolve(process.env.VIZ_LINKED_DENSITY_WASM??"target/viz/viz.wasm")
const fixture=[[0,0,0],[1,1,1],[.25,.75,.125],[.25,.75,.875],[.28125,.75,.125],[.24,.75,.5]]
const chart=using=>`pub chart field(x:f64,y:f64,z:f64) {
  compute gpu;
  missing reject;
  link { projection x, y; histogram z, 32; ${using} }
  rows |> scatter3d(x,y,z);
}`
const edited=`kernel shifted(value:f64,bins:f64)->f64 {
  fmin(floor(value * bins) + 1.0, bins - 1.0)
}
use std::links::linked_selected;
`+chart("using shifted, linked_selected;")
const faulty=chart("").replace("scatter3d(x,y,z)","scatter3d(x,y,sqrt(z))")
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:880,height:700},hasTouch:true})
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.route("https://density.test/**",route=>{
    const path=new URL(route.request().url()).pathname.slice(1)
    if(!path)return route.fulfill({contentType:"text/html",body:"<!doctype html><body></body>"})
    if(path==="viz.wasm")return route.fulfill({contentType:"application/wasm",path:wasm})
    if(["engine.js","view.js","interaction.js","dot-motion.js","palettes.js","stream.js","compact.js"].includes(path))
      return route.fulfill({contentType:"text/javascript",body:readFileSync(new URL(path,web))})
    return route.abort()
  })
  await page.goto("https://density.test/")
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter,"Linked projection density requires browser WebGPU")
  if(adapter.software)assert.equal(process.env.VIZ_ALLOW_SOFTWARE_GPU,"1")
  const results=await page.evaluate(async({fixture,source,edited,faulty})=>{
    const {createRuntime}=await import("/engine.js")
    const {createView}=await import("/view.js")
    const runtime=await createRuntime()
    const device=await runtime.device()
    const deviceErrors=[]
    device.addEventListener("uncapturederror",error=>deviceErrors.push(error.error.message))
    const traffic={maps:0,writes:0,submits:0,copies:[],clear:[],densityBuffers:0,indirect:[]}
    function observe(proto,method,callback){
      const original=proto[method]
      proto[method]=function(...args){callback(args);return original.apply(this,args)}
    }
    const densityLabel="Linked projection density counts"
    observe(GPUBuffer.prototype,"mapAsync",()=>traffic.maps++)
    observe(GPUQueue.prototype,"writeBuffer",()=>traffic.writes++)
    observe(GPUQueue.prototype,"submit",()=>traffic.submits++)
    observe(GPUCommandEncoder.prototype,"copyBufferToBuffer",args=>traffic.copies.push(args[4]))
    observe(GPUDevice.prototype,"createBuffer",args=>{if(args[0].label===densityLabel)traffic.densityBuffers++})
    observe(GPUCommandEncoder.prototype,"clearBuffer",args=>{
      if(args[0].label===densityLabel)traffic.clear.push([args[1],args[2]])
    })
    observe(GPURenderPassEncoder.prototype,"drawIndirect",args=>{
      if(args[0].label===densityLabel)traffic.indirect.push(args[1])
    })
    const motion=()=>({maps:traffic.maps,writes:traffic.writes,submits:traffic.submits})
    const full={min:[0,0,0],max:[1,1,1]}
    const empty={min:[2,2,2],max:[3,3,3]}
    const brushes={rect:[.25,.75,.28125,.75],slice:[.125,.125]}
    const subject=async(src,rows)=>runtime.prepare(src,"field",rows,[],{resident:true})
    const records=[]
    async function scenario(repeats,counted){
      const rows=Array.from({length:repeats},()=>fixture).flat()
      const original=await subject(source,rows)
      const grid=counted?document.createElement("canvas"):null
      const graph=counted?await runtime.prepareLinkedCompaction(original,{sourceGrid:{canvas:grid,columns:6}}):null
      const chart=graph?await graph.select(full):original
      const {resident}=chart
      const node=document.createElement("div")
      node.style.cssText="width:800px;height:580px;position:relative"
      document.body.append(node)
      const view=await createView(node,runtime,{renderer:"webgpu",labels:false})
      const stats=()=>({...resident.interaction})
      try{
        const initialAllocations=traffic.densityBuffers
        view.update(chart)
        await view.ready()
        const initial=stats()
        if(Object.hasOwn(resident.projectionDensity,"suffix"))throw Error("Points transported an unused density shader")
        const beforeToggle=motion()
        view.setProjection("density")
        await view.ready()
        const toggled=stats()
        const afterToggle=motion()
        const firstClears=traffic.clear.at(-1)
        const mode=view.projection
        const skip=motion()
        view.setProjectionCell([31,31])
        view.setProjectionCellPicking(true)
        const invalid=[]
        for(const action of [
          ()=>view.setProjection("pixels"),()=>view.setProjectionCell([32,31]),()=>view.setProjectionCellPicking(1),
        ])try{action()}catch(error){invalid.push(error.name)}
        const focusValidation={invalid,mode:view.projection,cell:view.projectionCell,picking:view.projectionCellPicking}
        const focusOnly=motion()
        view.setProjectionCellPicking(false)
        view.rotate(.12,.1)
        node.style.width="780px"
        view.redraw()
        await view.ready()
        const camera=stats()
        view.setDistribution("cumulative")
        view.setEqualTail(true)
        view.brush(brushes.rect)
        view.slice(brushes.slice)
        await view.ready()
        const brushed=stats()
        const secondClears=traffic.clear.slice(-2)
        const autoMaps=traffic.maps-beforeToggle.maps
        const beforeRead={...motion(),copies:traffic.copies.length}
        const first=await view.inspectProjectionCell(8,24)
        const excluded=await view.inspectProjectionCell(31,31)
        const afterRead={...motion(),copies:traffic.copies.slice(beforeRead.copies)}
        const pending=view.inspectProjectionCell(8,24)
        view.setProjectionCell([8,24])
        const stale=await pending
        const histogram=await view.inspectDistribution()
        const markers=await view.inspectEqualTail()
        const graphRevisions=[]
        if(graph){
          const companion=graph.residency()
          await graph.select(empty)
          const waiting=await view.inspectProjectionCell(8,24)
          view.redraw()
          await view.ready()
          const afterEmpty=await view.inspectProjectionCell(8,24)
          graphRevisions.push({waiting,afterEmpty,draw:stats(),companion})
        }
        view.setProjection("points")
        const disabled={projection:view.projection,picking:view.projectionCellPicking,cell:view.projectionCell}
        const retained=stats()
        const beforeReenable=traffic.densityBuffers
        view.setProjection("density")
        await view.ready()
        const reenabled=stats()
        records.push({repeats,counted,initialAllocations,initial,beforeToggle,toggled,afterToggle,firstClears,
          mode,skip,focusValidation,focusOnly,camera,brushed,secondClears,autoMaps,beforeRead,first,excluded,afterRead,stale,
          histogram,markers,graphRevisions,disabled,retained,beforeReenable,afterReenable:traffic.densityBuffers,reenabled})
      }finally{
        view.destroy()
        if(graph)original.resident.destroy()
        node.remove()
      }
    }
    for(const [repeats,counted] of [[1,false],[1500,false],[1,true],[1500,true]])await scenario(repeats,counted)
    const edit=await subject(edited,fixture)
    const root=document.createElement("div")
    root.style.cssText="width:800px;height:580px;position:relative"
    document.body.append(root)
    const picks=[],pickMode=[]
    const view=await createView(root,runtime,{renderer:"webgpu",labels:false,
      onProjectionCell:cell=>picks.push(cell),onProjectionCellPicking:enabled=>pickMode.push(enabled)})
    view.update(edit)
    let unsupported
    try{view.setProjection("density")}catch(error){unsupported=error.message}
    const fault=await subject(faulty,[[-1,-1,-1],[0,0,0],[1,1,1]])
    view.update(fault)
    view.setProjection("density")
    let guard
    try{await view.inspectProjectionCell(0,0)}catch(error){guard=[error.code,error.guard]}
    view.update(await subject(source,[...fixture,[.25,.78125,.125]]))
    view.setProjection("density")
    view.setProjectionCell([4,5])
    view.setProjectionCellPicking(true)
    await view.ready()
    window.densityTest={view,runtime,root,traffic,picks,pickMode,deviceErrors}
    return {records,unsupported,guard,indirect:traffic.indirect}
  },{fixture,source:chart(""),edited,faulty})

  for(const run of results.records){
    const {repeats,counted,initial,toggled,brushed,reenabled}=run
    assert.equal(run.mode,"density")
    assert.equal(initial.density_bytes,0)
    assert.equal(initial.density_dispatches,0)
    assert.equal(toggled.density_dispatches,1)
    assert.equal(toggled.density_bytes,8216)
    assert.equal(toggled.histogram_dispatches,initial.histogram_dispatches)
    assert.equal(run.afterToggle.writes,run.beforeToggle.writes)
    assert.equal(run.afterToggle.submits,run.beforeToggle.submits+1)
    assert.deepEqual(run.focusOnly,run.skip)
    assert.deepEqual(run.focusValidation,{invalid:["TypeError","RangeError","TypeError"],
      mode:"density",cell:[31,31],picking:true})
    assert.equal(run.camera.density_dispatches,1)
    assert.deepEqual(run.firstClears,[0,8216])
    assert.equal(brushed.density_dispatches,3)
    assert.equal(brushed.density_brush_dispatches,2)
    assert.deepEqual(run.secondClears,[[4120,4096],[4120,4096]])
    assert.equal(brushed.density_clear_bytes,8216+2*4096)
    assert.equal(run.autoMaps,0)
    assert.deepEqual(run.first,{column:8,row:24,all:2*repeats,selected:repeats,bytes:12,revision:counted?1:null,brushRevision:3,
      extent:[[.25,.28125],[.75,.78125]]})
    assert.equal(run.excluded.all,repeats)
    assert.equal(run.excluded.selected,0)
    assert.equal(run.afterRead.maps,run.beforeRead.maps+2)
    assert.equal(run.afterRead.submits,run.beforeRead.submits+2)
    assert.deepEqual(run.afterRead.copies,[4,4,4,4,4,4])
    assert.equal(run.stale,null)
    assert.equal(run.histogram.total,6*repeats)
    assert.equal(run.histogram.selected,2*repeats)
    assert.equal(run.markers.selected.count,2*repeats)
    if(counted){
      const [record]=run.graphRevisions
      assert.equal(record.waiting,null)
      assert.equal(record.afterEmpty.all,0)
      assert.equal(record.afterEmpty.selected,0)
      assert.equal(record.afterEmpty.revision,2)
      assert.equal(record.afterEmpty.brushRevision,4)
      assert.ok(record.companion.sourceGridDraws>0)
      assert.equal(record.companion.densityBytes,8216)
      assert.equal(record.draw.density_dispatches,4)
      assert.equal(record.draw.revision_start.densityInspectionBytes,36)
    }
    assert.deepEqual(run.disabled,{projection:"points",picking:false,cell:null})
    assert.equal(run.retained.density_bytes,8216)
    assert.equal(run.beforeReenable,run.initialAllocations+1)
    assert.equal(run.afterReenable,run.beforeReenable)
    assert.equal(reenabled.density_dispatches,run.retained.density_dispatches+1)
  }
  assert.match(results.unsupported,/No checked projection density/)
  assert.deepEqual(results.guard,["E_LINKED_DENSITY_GUARD",1])
  assert.ok(results.indirect.length>0&&results.indirect.every(offset=>offset===0))

  const overlay=page.locator("canvas[tabindex]")
  const focusBefore=await page.evaluate(()=>{const {maps,writes,submits}=densityTest.traffic;return {maps,writes,submits}})
  await overlay.press("ArrowUp")
  const point=await page.evaluate(()=>{
    const {view,root}=densityTest
    const [x,y,w,h]=view.scene.panels.projection
    const {left,top}=root.getBoundingClientRect()
    return [left+x+31.5*w/32,top+y+.5*h/32]
  })
  await page.touchscreen.tap(...point)
  await overlay.press("Escape")
  const focusAfter=await page.evaluate(()=>{
    const {view,traffic,picks,pickMode,deviceErrors}=densityTest
    const {maps,writes,submits}=traffic
    return {picks,pickMode,cell:view.projectionCell,picking:view.projectionCellPicking,
      counters:{maps,writes,submits},deviceErrors}
  })
  assert.deepEqual(focusAfter.picks,[[4,6],[31,31]])
  assert.deepEqual(focusAfter.pickMode,[true,false])
  assert.deepEqual(focusAfter.cell,[31,31])
  assert.equal(focusAfter.picking,false)
  assert.deepEqual(focusAfter.counters,focusBefore)
  assert.deepEqual(focusAfter.deviceErrors,[])
  assert.deepEqual(errors,[])
  const brushedCell=await page.evaluate(async()=>{
    const {view,traffic}=densityTest
    const before=traffic.maps
    view.slice([.125,.125])
    view.brushProjectionCell(8,24)
    const interiorFocus=view.focus
    const invalid=[]
    for(const args of [[-1,24],[8,32],[8.5,24],[8,NaN]]){
      try{view.brushProjectionCell(...args)}catch(error){invalid.push(error.name)}
    }
    const afterInvalid=view.focus
    const automatic=traffic.maps-before
    const inside=await view.inspectProjectionCell(8,24)
    const east=await view.inspectProjectionCell(9,24)
    const north=await view.inspectProjectionCell(8,25)
    view.slice([1,1])
    view.brushProjectionCell(31,31)
    const finalFocus=view.focus
    const final=await view.inspectProjectionCell(31,31)
    return {interiorFocus,afterInvalid,automatic,invalid,inside,east,north,finalFocus,final}
  })
  const {brush,slice}=brushedCell.interiorFocus
  assert.deepEqual(brush.slice(0,2),[.25,.75])
  assert.ok(brush[2]<.28125&&brush[3]<.78125)
  assert.deepEqual(slice,[.125,.125])
  assert.deepEqual(brushedCell.afterInvalid,brushedCell.interiorFocus)
  assert.deepEqual(brushedCell.invalid,Array(4).fill("RangeError"))
  assert.equal(brushedCell.automatic,0)
  assert.deepEqual([brushedCell.inside.all,brushedCell.inside.selected],[2,1])
  assert.deepEqual([brushedCell.east.all,brushedCell.east.selected],[1,0])
  assert.deepEqual([brushedCell.north.all,brushedCell.north.selected],[1,0])
  assert.deepEqual(brushedCell.finalFocus,{brush:[31/32,31/32,1,1],slice:[1,1]})
  assert.deepEqual([brushedCell.final.all,brushedCell.final.selected],[1,1])
  await page.evaluate(()=>{densityTest.view.destroy();densityTest.runtime.destroy()})
  console.log("Linked projection density direct and compacted parity, traffic and touch passed",adapter)
}finally{await browser.close()}
