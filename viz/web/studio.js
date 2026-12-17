import {studioTimeline} from "./studio-timeline.js"
import {studioTideLinks} from "./studio-tide.js"
import {irisSpecimenFromURL,isIrisStudy,setIrisSpecimen,studioIrisLinks} from "./studio-iris.js"
import {studioFlowLinks} from "./studio-flow.js"
import {studioRidgeLinks} from "./studio-ridge.js"
import {studioVolumeLinks} from "./studio-volume.js"
import {instrumentLinks} from "./studio-instruments.js"
import {lunarStudyLinks} from "./studio-lunar.js"
import {orbitalLinks} from "./studio-orbit.js"
import {linkedTime} from "./timeline.js"
import {createRuntime,decodeBase64Bytes,showWebGPUError} from "./engine.js"
import {createFractionControls} from "./fraction.js"
import {createProjectionControls} from "./projection-density.js"
import {createView} from "./view.js"
import {palettes,applyPalette} from "./palettes.js"
import {createComparison} from "./compare.js"
import {studioCatalogue,samples,denseExamples,standardExamples,projectExamples,comparisonDemo,stationDemo} from "./samples.js"
import {denseInput,generatedArrowOptions} from "./dense.js"
import {compareStudioRevision,createFieldEditor,readFixtureReview} from "./edit.js"

import {createArrowReview} from "./arrow-review.js"

const arrowReviewFixture=/*ARROW_REVIEW_FIXTURE*/null
const stationFixtureLesson=/*FIXTURE_LESSON*/null
const $ = id => document.getElementById(id)
const editor = $("editor")
const tabs = Array.from(document.querySelectorAll("[data-tab]"))
const format = n => n.toLocaleString("en-US")
const labelValue = n => n.toLocaleString("en-US",{maximumSignificantDigits:4})
const icon = {
  interval:"M2 7h13 M2 4v6 M15 4v6 M8 5a2 2 0 1 1 0 4a2 2 0 1 1 0-4 M8 17h13 M8 14v6 M21 14v6 M16 15a2 2 0 1 1 0 4a2 2 0 1 1 0-4",
  bar:"M2 20h20 M4 17V8h3v9 M11 17V3h3v14 M18 17v-6h3v6",
  line:"M2 17l6-9 5 4 8-9 M2 21h20",
  area:"M2 19v-6l5-7 6 6 7-8 2 13v2z M5 15v4 M9 11v8 M13 12v7 M17 9v10",
  scatter:"M3 16a1 1 0 1 0 2 0a1 1 0 1 0-2 0 M7 9a1 1 0 1 0 2 0a1 1 0 1 0-2 0 M12 13a1 1 0 1 0 2 0a1 1 0 1 0-2 0 M14 5a1 1 0 1 0 2 0a1 1 0 1 0-2 0 M19 9a1 1 0 1 0 2 0a1 1 0 1 0-2 0",
  histogram:"M2 20V13h4V7h4V3h4v7h4v4h4v6z M6 13v7 M10 7v13 M14 10v10 M18 14v6",
  heatmap:"M3 3h18v18H3z M3 9h18 M3 15h18 M9 3v18 M15 3v18 M9 15l6-6 M3 9l6-6 M15 21l6-6",
  donut:"M12 2a10 10 0 1 0 10 10H16a4 4 0 1 1-4-4z M15 2a9 9 0 0 1 7 7H15z",
  surface:"M1 14l7-6 4-6 4 5 7 7-11 8z M4 12l8-5 8 5 M7 18l5-6 5 6 M1 14l11 3 11-3 M12 2v20",
  scatter3d:"M3 5v11l9 5 9-5V5 M12 21V10 M3 5l9 5 9-5 M6 12v1 M9 15v1 M16 11v1 M18 7v1",
  line3d:"M4 5c0-4 16-4 16 0s-16 4-16 8 16 4 16 0-16-4-16-8 M20 13c0 4-16 5-16 8",
  bar3d:"M2 17V9l4-2 4 2v8 M14 17V4l4-2 4 2v13 M2 9l4 2 4-2 M6 11v8 M14 4l4 2 4-2 M18 6v13 M2 17l10 5 10-5",
}
const node = (type, parent, text) => {
  const el=document.createElement(type)
  if(text!=null) el.textContent=text
  parent.append(el)
  return el
}
const pressed = (button, yes) => button.setAttribute("aria-pressed", String(yes))

function menu(){
  for(const [title,include] of [
    ["Large data",s=>s.dense||s.typed],["2D charts",s=>!s.dense&&!s.typed&&!s.spatial&&!s.standard&&!s.project],
    ["3D plots",s=>!s.dense&&s.spatial&&!s.standard&&!s.project],
    ["Projects",s=>s.project],["Standard library",s=>s.standard],
  ]){
    node("h2",$("nav"),title)
    const group=node("optgroup",$("mobileMenu"))
    group.label=title
    for(const item of samples.filter(include)){
      const b=node("button",$("nav"))
      b.dataset.sample=item.name
      const ns="http://www.w3.org/2000/svg"
      const svg=document.createElementNS(ns,"svg")
      svg.setAttribute("viewBox","0 0 24 24")
      svg.setAttribute("aria-hidden","true")
      const path=document.createElementNS(ns,"path")
      path.setAttribute("d",icon[item.kind]||icon.line)
      svg.append(path);b.append(svg,item.label)
      b.onclick=()=>navigate(item)
      node("option",group,item.label).value=item.name
    }
  }
  const tools=node("optgroup",$("mobileMenu"))
  tools.label="Linked analysis"
  node("option",tools,"Compare plots ↗").value="compare"
  $("mobileMenu").onchange=e=>{
    if(e.target.value==="compare"){
      e.target.value=doc.sample.name
      $("compare").click()
    }else navigate(samples.find(s=>s.name===e.target.value))
  }
  for(const [key,label] of Object.entries({coast:"Coastal",kiln:"Earth",grove:"Botanical",dusk:"Dusk"})){
    const b=node("button",$("palette"))
    b.dataset.theme=key
    b.title=label
    b.setAttribute("aria-label",label)
    for(const color of palettes[key].slice(0,4)) node("span",b).style.background=color
    b.onclick=()=>setTheme(key)
  }
}

const orbitLinks=orbitalLinks()
const flightLinks=instrumentLinks()
const volumeLinks=studioVolumeLinks()
let lastLocation,flowLinks,comparisonReturn
const ridgeLinks=studioRidgeLinks(()=>{lastLocation=location.href},(name,request)=>{
  navigate(samples.find(s=>s.name===name),null,null,request)
  $("chartTitle").focus({preventScroll:true})
})
const irisLinks=studioIrisLinks({
  read:()=>irisSpecimenFromURL(new URL(location.href)),
  write:writeIrisSpecimen,
  jump:openIrisStudy,
})
function writeIrisSpecimen(key){
  const url=new URL(location.href)
  setIrisSpecimen(url,key)
  if(url.href!==location.href)history.replaceState(history.state,"",url)
  lastLocation=location.href
}
function openIrisStudy(name,key){
  if(name==="compare")return openComparison("compare",key,true)
  navigate(samples.find(sample=>sample.name===name),null,key)
  comparison?.close()
  $("chartTitle").focus({preventScroll:true})
}
function clearProfileRoute(){
  const url=new URL(location.href)
  if(!url.searchParams.has("view")&&!url.searchParams.has("track")&&!url.searchParams.has("ridge"))return
  url.searchParams.delete("view")
  url.searchParams.delete("track")
  url.searchParams.delete("ridge")
  history.replaceState(null,"",url)
  lastLocation=location.href
}
function profileNotice(message){
  const notice=$("routeNotice")
  notice.hidden=false
  notice.textContent=message
}
const lunarLinks=lunarStudyLinks(()=>{lastLocation=location.href})
const timelineControls=studioTimeline($("plot"))
const tideLinks=studioTideLinks(()=>{lastLocation=location.href},profileNotice)
function navigate(sample,time,specimen=null,ridge=null){
  if(!sample)return
  $("routeNotice").hidden=true
  const url=new URL(location.href)
  url.searchParams.delete("density")
  url.searchParams.delete("line")
  url.searchParams.delete("compareLine")
  url.searchParams.delete("fraction")
  url.searchParams.delete("feature")
  url.searchParams.delete("view")
  url.searchParams.delete("track")
  url.searchParams.delete("ridge")
  url.searchParams.delete("interval")
  if(ridge)url.searchParams.set("ridge",JSON.stringify(ridge))
  if(time==null)url.searchParams.delete("t")
  else url.searchParams.set("t",String(time))
  url.hash=sample.snapshot&&!sample.lesson?"":sample.name
  setIrisSpecimen(url,specimen)
  if(sample.snapshot&&!sample.lesson)history.replaceState(null,"",url)
  else if(url.href!==location.href)history.pushState(null,"",url)
  lastLocation=location.href
  openSample(orbitLinks.variant(sample,time))
}
$("orbitScope").onclick=$("orbitProjection").onclick=event=>{
  const target=orbitLinks.target(event.currentTarget.id==="orbitProjection")
  if(target)navigate(samples.find(s=>s.name===target[0]),target[1])
}
function setTheme(key){
  colors=applyPalette(key)
  for(const b of $("palette").children) pressed(b,b.dataset.theme===key)
  view?.recolor(colors)
  if(current) legend()
}

// Preserve named rows and unknown fields in the editor. Positional samples
// are more readable when each row occupies a single line.
function dataText(rows,categories){
  if(categories?.length) return JSON.stringify({categories,rows},null,2)
  if(rows.length && rows.every(Array.isArray))
    return "[\n  "+rows.map(row=>JSON.stringify(row)).join(",\n  ")+"\n]"
  return JSON.stringify(rows,null,2)
}

function dataInput(text){
  let value
  try { value=JSON.parse(text) }
  catch(e){throw new Error("Data · "+e.message)}
  const data=Array.isArray(value)?{rows:value}:value
  const categories=data?.categories??[]
  if(!Array.isArray(data?.rows)) throw new Error("Data needs an array of rows, or an object with a rows array.")
  if(!Array.isArray(categories) || !categories.every(v=>typeof v==="string"))
    throw new Error("Categories must be an array of strings.")
  return {rows:data.rows,categories}
}

// Quoted fields remain strings, including quoted numbers. A missing field
// differs from an explicit empty string. Quoted newlines are part of the cell.
function csv(text){
  let fields=[],buffer="",quoted=false,inside=false,headers
  const rows=[]
  const numberField=/^-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?$/
  function field(){
    let value=buffer
    if(headers && !quoted){
      if(buffer==="") value=null
      else if(buffer==="true" || buffer==="false") value=buffer==="true"
      else if(numberField.test(buffer)){
        value=Number(buffer)
        if(!Number.isFinite(value) || Number.isInteger(value) && !Number.isSafeInteger(value))
          throw new Error("CSV number outside the browser's safe range at row "+(rows.length+2))
      }
    }
    fields.push(value)
    buffer="";quoted=false
  }
  function record(){
    if(!headers){
      headers=fields.map(v=>v.trim())
      if(headers.some(v=>!v) || new Set(headers).size!==headers.length)
        throw new Error("CSV headers must be distinct and nonempty.")
    } else if(fields.length===1 && fields[0]===null){
      rows.push(null)
    } else {
      if(fields.length!==headers.length)
        throw new Error(`CSV row ${rows.length+2} has ${fields.length} fields, expected ${headers.length}.`)
      rows.push(Object.fromEntries(headers.map((key,i)=>[key,fields[i]])))
    }
    fields=[]
  }
  for(let i=0;i<text.length;i++){
    const c=text[i]
    if(inside){
      if(c!=='"') buffer+=c
      else if(text[i+1]==='"'){buffer+='"';i++}
      else inside=false
    }else if(c===",") field()
    else if(c==="\r" || c==="\n"){
      if(c==="\r" && text[i+1]==="\n") i++
      field();record()
    }else if(c==='"' && !quoted && !buffer) quoted=inside=true
    else if(c==='"'||quoted) throw new Error(`Unexpected CSV quote at row ${rows.length+2}.`)
    else buffer+=c
  }
  if(inside) throw new Error("An opening CSV quote is missing its closing quote.")
  if(buffer || fields.length || quoted){field();record()}
  if(!headers) throw new Error("CSV needs a header row.")
  return dataText(rows)
}

// Each example owns a separate draft. Its last valid binding is kept apart
// from the visible buffers so a failed check cannot overwrite the plot.
const drafts=new Map()
let runtime,view,doc,current,colors,timeout,version=0,spinFrame,lastTurn,fieldEditor,staged,rendererStarted=false
function stopSpin(){
  cancelAnimationFrame(spinFrame);spinFrame=0
  pressed($("spin"),false);$("spin").textContent="Rotate"
}
function toggleSpin(){
  if(spinFrame)return stopSpin()
  pressed($("spin"),true);$("spin").textContent="Pause"
  lastTurn=performance.now()
  const turn=now=>{
    if(!document.hidden)view.rotate(Math.min(65,now-lastTurn)*.00042,0)
    lastTurn=now
    spinFrame=requestAnimationFrame(turn)
  }
  spinFrame=requestAnimationFrame(turn)
}
function setSize(n){
  if(!doc.dense)return
  doc.block?.destroy();doc.block=null
  doc.dense=n;doc.accepted=null;doc.undo=null
  run()
}
// Only the current view and accepted snapshots reachable from a draft or
// its single Undo can keep a table layout alive.
const tableLayouts=new Set()
function releaseUnusedLayouts(){
  const used=new Set([current?.tableLayout?.handle])
  for(const draft of drafts.values()){
    used.add(draft.accepted?.tableLayout?.handle)
    used.add(draft.undo?.accepted?.tableLayout?.handle)
  }
  for(const handle of tableLayouts){
    if(used.has(handle))continue
    handle.destroy()
    tableLayouts.delete(handle)
  }
}
function prepareTableLayout(source,block){
  if(!doc.typed||!runtime.retainTableLayout)return
  // Edited sources may remove sampling or change the requested strategy.
  // Consult checked fields so those drafts follow the normal prepare path.
  if(source!==doc.sample.source){
    const {definitions}=runtime.compiler.check(source)
    const charts=Object.keys(definitions).filter(name=>definitions[name].kind==="chart")
    if(charts.length!==1||!runtime.compiler.fields(source,charts[0])
      .some(field=>field.id==="sampling/budget"&&field.value>0))return
  }
  const size=view.layoutSize
  let handle
  try{handle=runtime.retainTableLayout(source,null,block,...size)}
  catch(error){
    if(error.code==="E_LAYOUT_LIMIT"||error.code==="E_PERFORMANCE")return
    throw error
  }
  const {descriptor,execution}=handle
  if(descriptor.kind!=="line"||descriptor.facet_count||descriptor.series.length!==1||!execution.sampling||
     (descriptor.has_uncertainty&&!descriptor.uncertainty)){
    handle.destroy()
    return
  }
  return {handle,size}
}
function prepareBlock(){
  if(doc.block)return doc.block
  const start=performance.now()
  const {values,columns,recipe,fields}=doc.typed?doc.typed():denseInput(doc.sample.name,doc.dense)
  doc.block=runtime.table(columns,values)
  tideLinks.prime(doc,{columns,values,fields})
  doc.generated={recipe,fields}
  doc.data=doc.originalData=JSON.stringify({format:"Float32Array",order:"row-major",columns,rows:doc.block.rows,bytes:values.byteLength,recipe,
    sample:Array.from({length:6},(_,i)=>Array.from(values.subarray(i*columns.length,(i+1)*columns.length)))},null,2)
  doc.inputMS=performance.now()-start
  if(doc.tab==="data")loadBuffer()
  return doc.block
}
function fresh(sample,route){
  const data=sample.arrow?JSON.stringify(sample.arrow.metadata,null,2):sample.snapshotData??dataText(route?.profile.rows??sample.rows,sample.categories)
  return {sample,source:sample.source,data,originalData:data,arrow:sample.arrow??null,dense:sample.dense??null,typed:sample.typed,
    volume:sample.volume?route:undefined,flow:sample.flow?route:undefined,ridge:sample.ridge?route:undefined,
    tab:sample.lesson?"edit":"source",changed:false,positions:{},accepted:null,undo:null}
}
function status(text,error=false){
  $("statusText").textContent=text
  $("runStatus").classList.toggle("error",error)
  $("runStatus").scrollTop=0
  $("undo").hidden=!doc?.undo
}
function diagnostic(e){
  const where=e.location?" · "+e.location.join("."):""
  const origin=e.definition?" · "+e.definition:""
  const row=e.details?.row!=null && e.code!=="E_ROW"?" · row "+e.details.row:""
  const prefix=e.code?[e.code+origin+where+row,e.message].join("\n"):e.message
  status([prefix,e.hint,current&&view?"The last valid plot is still visible.":""].filter(Boolean).join("\n"),true)
}
function cancel(){
  timelineControls.hide()
  clearTimeout(timeout)
  return ++version
}
function modified(){
  doc.changed=doc.source!==doc.sample.source || doc.data!==doc.originalData
  if(doc.changed){lunarLinks.hide();orbitLinks.hide();flightLinks.hide()}
  tideLinks.guardDraft(doc,runtime?.compiler)
  if((doc.changed||doc.arrow||doc.privateIrisInput)&&isIrisStudy(doc.sample.name))irisLinks.hide(true)
  if((doc.volume||doc.flow||doc.ridge)&&(doc.changed||doc.arrow)){
    ridgeLinks.hide()
    volumeLinks.hide()
    flowLinks.hide()
    clearProfileRoute()
  }
  document.querySelector(`[data-sample="${doc.sample.name}"]`).classList.toggle("draft",doc.changed)
}
function filename(){
  if(doc.tab==="data"&&(doc.dense||doc.typed))return doc.sample.name+"-recipe.json"
  const name=doc.accepted?.name||doc.sample.name
  return name+(doc.arrow&&doc.tab==="data"?"."+doc.arrow.name.split(".").pop():doc.tab==="source"?".viz":".json")
}

function inputDescription(file){return file?`${file.name} · ${format(file.size)} bytes`:""}
function inspectSection(host,title,value){
  const section=node("section",host);node("h3",section,title)
  const pre=node("pre",section,typeof value==="string"?value:JSON.stringify(value,null,2))
  return pre
}
function openInspector(){
  if(!current)return
  const host=$("inspectBody");host.replaceChildren()
  const model=current.model,execution=model.execution||{}
  const graph=runtime.graph?.(current.source,execution.name||current.name)
  inspectSection(host,"Execution",{
    target:execution.target,reason:execution.reason,precision:execution.precision,
    proofs:execution.proved,timing:execution.timing,stages:execution.stages,plan:execution.plan,cache:execution.cache,
    transfers:execution.transfers,data_helpers:execution.data_helpers
  })
  if(view?.layoutReport)inspectSection(host,"Reference layout · Wasm transfers",view.layoutReport)
  if(model.resident&&view)inspectSection(host,"Interactive frame queue",view.framePacing)
  if(model.resident?.interaction)inspectSection(host,"Linked view · uniforms and reductions",model.resident.interaction)
  if(model.facets?.length)inspectSection(host,"Panels · original row indices start at 0",model.facets)
  if(execution.sampling)inspectSection(host,"Sampling · original row indices start at 0",execution.sampling)
  if(execution.transfers){
    const t=execution.transfers
    inspectSection(host,"Transfers · bytes",
      `Upload: ${format(t.upload||0)} B
Coordinate readback: ${format(t.readback||0)} B
Bounds metadata: ${format(t.metadata||0)} B
Inspection: ${format(t.inspection||0)} B`)
  }
  const inputs=execution.inputs||execution.placements||model.inputs
  if(inputs)inspectSection(host,"Inputs by placement",inputs)
  if(graph)inspectSection(host,"Semantic graph",graph)
  if(current.arrow){
    const meta=current.arrow.metadata
    inspectSection(host,"Arrow input",meta)
  }
  if(!execution.stages&&!execution.plan&&!execution.transfers&&!graph)
    inspectSection(host,"Execution","The runtime did not report stage, plan, cache, transfer, or graph details for this run.")
  $("inspector").showModal()
}

function legend(){
  const host=$("legend")
  host.replaceChildren()
  const {model,hidden}=current
  const signs=view.scene.sign_bars
  const swatch=(el,i)=>node("i",el).style.background=colors[i]
  const key=(color,text)=>{
    const item=node("span",host)
    item.className="single"
    swatch(item,color)
    item.append(text)
  }
  if(signs){
    key(signs.negative,"Negative")
    key(signs.zero,"Zero baseline")
    key(signs.positive,"Positive")
  }else if(model.kind==="surface"){
    const [lo,hi]=view.scene.ranges?.[2]||[]
    const ramp=node("span",host)
    ramp.className="ramp"
    node("span",ramp,lo==null?"Low":labelValue(lo))
    for(let i=0;i<4;i++)swatch(ramp,i)
    node("span",ramp,(hi==null?"High":labelValue(hi))+" · "+(model.axes[2]||model.series[0].name))
  }else if(model.kind==="interval" && model.series.length===1 && view.scene.hits.length<=4){
    const sorted=[...view.scene.hits].sort((a,b)=>a.value[0]-b.value[0])
    for(const hit of sorted){
      const [group,mean,spread]=hit.value
      const label=model.categories[hit.index]||String(group)
      const item=node("span",host)
      item.className="estimate"
      node("span",item,label)
      node("b",item,labelValue(mean)+" ± "+labelValue(spread))
    }
  }else if(model.kind==="donut"){
    const hits=view.scene.hits
    for(const h of hits.slice(0,12))
      key((model.series[0].color+h.index)%4,model.categories[h.index]||labelValue(h.value[0]))
    if(hits.length>12) node("span",host,"+"+(hits.length-12)+" more")
  }else if(model.series.length===1){
    if(model.kind!=="heatmap")key(model.series[0].color,model.series[0].name)
    else node("span",host,model.axes[2]||model.series[0].name)
    if(model.uncertainty||model.has_uncertainty)key(1,"Uncertainty")
  }else{
    for(const [i,s] of model.series.entries()){
      // Keep declared series ordinals intact for fixed and selected anchors.
      if(model.interaction){key(s.color,s.name);continue}
      const b=node("button",host)
      b.dataset.series=i
      pressed(b,!hidden.has(i))
      b.disabled=!hidden.has(i) && hidden.size===model.series.length-1
      swatch(b,s.color)
      b.append(s.name)
      b.onclick=()=>{
        const next=new Set(hidden)
        if(next.has(i))next.delete(i);else next.add(i)
        if(next.size===model.series.length)return
        try{
          show({...current,hidden:next},true)
          $("legend").querySelector(`[data-series="${i}"]`)?.focus({preventScroll:true})
        }catch(e){diagnostic(e)}
      }
    }
  }
}

function showUnavailable(result,accept=true){
  timelineControls.hide()
  const {name,model,info}=result
  current=result
  if(accept&&!result.preview)doc.accepted=result
  const plot=$("plot")
  if(!plot.querySelector("[data-webgpu-error]"))showWebGPUError(plot)
  delete plot.dataset.renderer
  delete plot.dataset.linked
  densityControls.attach(null)
  fractionControls.attach(null,null,null)
  clearMarkerInspection()
  updateMarkerControls()
  releaseUnusedLayouts()
  $("chartTitle").textContent=model.title||name
  $("chartType").textContent="Chart"
  orbitLinks.hide()
  lunarLinks.hide()
  flightLinks.hide()
  ridgeLinks.hide()
  tideLinks.hide()
  volumeLinks.hide()
  flowLinks.hide()
  irisLinks.hide()
  $("about").textContent=info
  $("instructions").textContent=$("selection").textContent=$("counts").textContent=""
  $("sceneTools").hidden=$("cameraTools").hidden=$("legend").hidden=true
  $("sceneTime").textContent=""
  $("backend").textContent="WebGPU unavailable"
  $("backend").title=""
  $("compute").textContent="Inspect checked program"
  $("compute").title=""
  $("compute").disabled=false
  $("png").disabled=true
}

function show(result,keepView=false){
  timelineControls.hide()
  const {model,hidden,name,info,tableLayout}=result
  if(!view){showUnavailable(result);return}
  if(tableLayout){
    view.updateTableLayout(model,tableLayout,keepView)
    tableLayouts.add(tableLayout.handle)
  }else{
    const series=model.interaction?model.series:model.series.filter((s,i)=>!hidden.has(i))
    view.update(model.resident?model:{...model,series},keepView)
  }
  current=result
  if(!result.preview)doc.accepted=result
  releaseUnusedLayouts()
  const spatial=view.scene.spatial
  const linked=!!model.resident?.links
  $("plot").dataset.linked=String(linked)
  $("sceneTools").hidden=!doc.dense&&!linked
  $("distributionControl").hidden=$("inspectBins").hidden=!linked||!model.resident.distribution?.recipe
  $("distributionMode").value=view.distribution
  densityControls.attach(view)
  densityControls.invalidate()
  const producer=linked?{source:result.source,name,rows:model.resident.grid.points,
    counted:!!model.resident.compacted}:null
  fractionControls.attach(runtime,view,linked?model:null,false,producer)
  if(linked&&!doc.changed&&!keepView){
    densityControls.openFromURL()
    void fractionControls.openFromURL()
  }
  clearMarkerInspection()
  updateMarkerControls()
  if(linked)$("inspectBins").title="Read "+format(model.resident.bins.size)+" bytes of GPU bin counters"
  $("density").parentElement.hidden=!doc.dense
  $("density").value=String(doc.dense)
  $("spin").hidden=!spatial
  $("clearBrush").hidden=$("measureBrush").hidden=!linked
  $("sceneTime").textContent=""
  $("legend").hidden=!!doc.dense
  $("cameraTools").hidden=!spatial&&!model.resident?.density
  const mark=model.kind.replace(/3d$/,"")
  $("chartType").textContent=(spatial?"3D":"2D")+" · "+mark
  $("chartTitle").textContent=model.title||name
  $("about").textContent=info
  if(doc.sample.name==="std_brush_fraction"&&!doc.changed&&!result.preview){
    const link=document.createElement("a")
    link.textContent="Brush the ridge in Stream Lab"
    link.href=(location.protocol==="file:"||location.pathname.endsWith(".html")?"./viz-lang-Stream.html":"/stream")+"?fraction=8"
    link.className="fraction-link"
    $("about").append(" ",link)
  }
  $("instructions").textContent=model.resident?.density?"Drag to pan · Scroll or pinch to zoom · Click a point to inspect":linked?"P projection · S slice · O orbit · Arrows move · Shift resizes · Esc clears":spatial?"Drag to rotate · Shift + arrows to inspect":"Hover, tap or use the arrow keys to inspect"
  $("selection").textContent=""
  const target=model.execution?.target||"Wasm"
  $("compute").textContent=(target==="Wasm"?"Compute · Wasm":target)+" · Inspect"
  $("compute").title=[model.execution?.precision,model.execution?.reason].filter(Boolean).join(" · ")
  $("compute").disabled=$("png").disabled=false
  legend()
  orbitLinks.show(doc,result,view)
  lunarLinks.show(doc,result,view)
  flightLinks.show(doc,result,view)
  ridgeLinks.show(doc,result,view)
  void tideLinks.show(doc,result,view,runtime.compiler)
  volumeLinks.show(doc,result,view)
  flowLinks.show(doc,result,view)
  irisLinks.show(doc,result,view)
  timelineControls.show(runtime,view)
}

async function run(proposal=null,opening=false){
  if(!rendererStarted||!doc)return
  const token=cancel()
  const {changed,sample,arrow}=doc
  const source=proposal?.source??doc.source
  const dense=doc.dense
  status("Checking "+filename()+"…")
  let tableLayout
  try{
    // Preparing a typed table requires a device. Keep generated inputs lazy
    // for inspection and export when there is no live plot.
    if((dense||doc.typed)&&!view){
      const {definitions}=runtime.compiler.check(source)
      const charts=Object.keys(definitions).filter(name=>definitions[name].kind==="chart")
      if(charts.length!==1)throw Error("Expected exactly one chart in the source.")
      const [name]=charts
      const message="Source checked · WebGPU required for live rendering"
      showUnavailable({model:{title:sample.label,execution:{name,target:"Compiler",reason:"WebGPU is required to render this chart."}},
        name,info:sample.info,source,data:doc.data,message,preview:!!proposal?.source})
      status(message)
      return current
    }
    const block=dense||doc.typed?prepareBlock():null
    const data=doc.data
    const snapshot=sample.snapshot
    const pinned=snapshot?.inputJson!==undefined&&data===doc.originalData&&!arrow&&!block
    const start=performance.now()
    let model
    if(block){
      tableLayout=view?prepareTableLayout(source,block):undefined
      model=tableLayout?{...tableLayout.handle.descriptor,execution:tableLayout.handle.execution}:
        await runtime.prepareTable(source,null,block)
    }else if(arrow){
      model=await runtime.prepareArrow(source,null,arrow.file,[],{resident:!!view})
    }else if(pinned){
      model=await runtime.prepareSnapshot(source,null,snapshot.inputJson,snapshot.data_id,{resident:!!view})
    }else{
      const {rows,categories}=dataInput(data)
      // The grid sample explicitly asks for the bounded reference. The
      // live histogram consumer always requires a device on either route.
      const resident=!!view
      if(sample.referenceDomains&&rows.length<=128&&!categories?.length){
        const {chart,...ref}=runtime.referenceSample(source,sample.definition.name,rows)
        if(ref.device_plan_executed!==false||ref.purpose!=="reference_inspection")throw Error("Expected a checked reference sample")
        model=chart
        if(ref.id===sample.definition.id&&!changed)model.domains=sample.referenceDomains
        model.execution={...ref,name:sample.definition.name,target:"Wasm",
          reason:"Bounded CPU reference. No device plan or residency guarantee was exercised.",
          transfers:{upload:0,readback:0},stages:[{operation:"Reference inspection",backend:"Wasm",precision:ref.precision}]}
      }else model=await runtime.prepare(source,null,rows,categories,{resident})
    }
    const submitted=performance.now()
    if(token!==version){model.resident?.destroy();return}
    const name=model.execution?.name||source.match(/\bchart\s+(\w+)/)?.[1]||sample.name
    const info=changed ? model.axes.filter(Boolean).join(" · ") : sample.info
    model.title ||= sample.standard?sample.label:name
    const execution=model.execution
    const rowCount=execution?.rows??model.series[0]?.points?.length??0
    const message=[
      `Checked ${name} · ${format(rowCount)} input ${rowCount===1?"row":"rows"}`,
      model.facets?.length ? format(model.facets.length)+" panels · shared scales" : "",
      execution?.sampling ? format(execution.sampling.retained_slots)+" retained including "+format(execution.sampling.gap_slots)+" gaps" : "",
      execution?.dropped ? format(execution.dropped)+" dropped" : "",
      execution?.groups?.length ? format(execution.groups.length)+(execution.groups.length===1?" group":" groups") : "",
    ].filter(Boolean).join(" · ")
    // Browser history can select a different brush replay on the very same
    // chart. A new linked producer needs the route's own initial view.
    const keepView=current?.model.kind===model.kind&&current?.name===name&&!(opening&&model.resident?.links)
    show({model,name,info,source,data,message,arrow,tableLayout,preview:!!proposal?.source,hidden:new Set()},keepView)
    tableLayout=undefined
    await view?.ready()
    if(token!==version)return
    const ready=performance.now()
    if(execution){
      execution.timing={prepare_ms:submitted-start,draw_to_ready_ms:view?ready-submitted:undefined,
        sample_input_setup_ms:block?doc.inputMS:undefined}
    }
    if(dense&&view){
      $("sceneTime").textContent=(ready-submitted).toFixed(1)+" ms draw"
      $("sceneTime").title="Wall time from chart setup through GPU queue completion on the last run"
    }
    status(proposal?.source?"Preview · "+proposal.changes.map(c=>c.id).join(" · "):message)
    $("filename").textContent=filename()
    return current
  }catch(e){if(token===version){if(proposal?.source)throw e;diagnostic(e)}}
  finally{tableLayout?.handle.destroy()}
}
function schedule(){
  cancel()
  if($("live").checked){
    status("Waiting for edits…")
    timeout=setTimeout(run,550)
  }else status("Draft changed. Run the plot to check it.")
}

function openSample(sample,keepProfile=false){
  rememberFields()
  staged=null
  fieldEditor?.cancel()
  cancel()
  stopSpin()
  if(doc?.block&&doc!==drafts.get(sample)){doc.block.destroy();doc.block=null}
  orbitLinks.hide()
  lunarLinks.hide()
  flightLinks.hide()
  ridgeLinks.hide()
  tideLinks.hide()
  volumeLinks.hide()
  flowLinks.hide()
  irisLinks.hide()
  const controller=sample.volume?volumeLinks:sample.flow?flowLinks:sample.ridge?ridgeLinks:null
  if(controller&&!keepProfile){
    const existing=drafts.get(sample)
    if(existing?.changed||existing?.arrow){
      if(new URL(location.href).searchParams.has(sample.volume?"view":sample.flow?"track":"ridge")){
        clearProfileRoute()
        profileNotice("Private profile draft kept. Restore the example to return to its checked values.")
      }
    }else{
      const route=controller.resolve(sample)
      if(route.error){
        clearProfileRoute()
        profileNotice(route.error+" Showing the default checked profile.")
      }
      if((existing?.volume??existing?.flow??existing?.ridge)?.key!==route.key)drafts.set(sample,fresh(sample,route))
    }
  }
  if(!drafts.has(sample))drafts.set(sample,fresh(sample))
  doc=drafts.get(sample)
  if(doc.changed||doc.arrow)tideLinks.guardDraft(doc,runtime?.compiler)
  if((doc.changed||doc.arrow||doc.privateIrisInput)&&isIrisStudy(sample.name))irisLinks.hide(true)
  for(const b of document.querySelectorAll("[data-sample]"))pressed(b,b.dataset.sample===sample.name)
  $("mobileMenu").value=sample.name
  const active=$("nav").querySelector('[aria-pressed="true"]')
  if(active&&$("nav").clientHeight){
    const top=active.getBoundingClientRect().top-$("nav").getBoundingClientRect().top
    if(top<0||top+active.offsetHeight>$("nav").clientHeight)$("nav").scrollTop+=top-$("nav").clientHeight/2
  }
  loadBuffer()
  if(doc.accepted && !doc.accepted.model.resident){
    show(doc.accepted)
    if(doc.source===doc.accepted.source && doc.data===doc.accepted.data) return status(doc.accepted.message)
    if(!$("live").checked) return status("Draft changed. Run the plot to check it.")
  }
  run(null,true)
}

// The textarea is the editable buffer. The mirror only adds colors and
// never interprets a name or string from the buffer as HTML.
function syncScroll(){
  $("mirror").scrollTop=editor.scrollTop
  $("mirror").scrollLeft=editor.scrollLeft
}
function highlight(){
  const text=editor.value
  const pre=$("mirror")
  if(doc.tab==="data"||text.length>100000){
    pre.textContent=text+"\n"
  }else{
    const fragment=document.createDocumentFragment()
    const tokens=/"(?:[^"\\]|\\.)*"|\/\/[^\n]*|\b(?:pub|chart|fn|kernel|performance|link|using|projection|resident|max_readback|max_allocations|complexity|linear|law|spec|let|if|else|title|axes|units|data|rows|mutate|filter|as|when|bins|sample|minmax|facet|by|uncertainty|missing|gap|reject|drop|compute|gpu|f64|i64|String|bool|true|false|requires|ensures|line|area|bar|histogram|heatmap|donut|scatter|line3d|scatter3d|bar3d|surface|interval|group_by|summarize|arrange|mean|sd|median|quantile|q1|q3)\b|\|>/g
    let start=0
    for(const match of text.matchAll(tokens)){
      fragment.append(text.slice(start,match.index))
      const token=match[0]
      node(token.startsWith("//")?"em":token.startsWith('"')?"b":"span",fragment,token)
      start=match.index+token.length
    }
    fragment.append(text.slice(start)+"\n")
    pre.replaceChildren(fragment)
  }
  syncScroll()
}
function fieldDraft(){
  const checked=runtime.compiler.check(doc.source)
  const chartNames=Object.keys(checked.definitions).filter(n=>checked.definitions[n].kind==="chart")
  if(chartNames.length!==1)throw Error("Edit requires exactly one chart in this source file.")
  const snapshot=doc.sample.snapshot
  const compatible=!snapshot||(chartNames[0]===snapshot.name&&checked.definitions[chartNames[0]].id===snapshot.id&&
    doc.arrow===(doc.sample.arrow??null)&&doc.data===doc.originalData)
  const reachable=new Set(chartNames)
  for(const name of reachable)for(const call of checked.definitions[name].calls)reachable.add(call)
  const targets=[...reachable].filter(n=>["chart","fn","kernel"].includes(checked.definitions[n].kind))
  const pending=doc.pendingFields?.source===doc.source?doc.pendingFields:null
  return {name:chartNames[0],source:doc.source,canUndo:!!doc.beforeEdit,snapshot,compatible,targets,definitions:checked.definitions,pending,lesson:doc.sample.lesson}
}
function rememberFields(){
  if(doc?.tab!=="edit"||!doc.sample.snapshot||!fieldEditor)return
  const pending=fieldEditor.capture()
  doc.pendingFields=pending?{...pending,source:doc.source}:null
}
function renderFields(){
  const host=$("fieldEditor")
  try{
    const draft=fieldDraft()
    if(fieldEditor){fieldEditor.refresh(draft.pending);return}
    host.replaceChildren()
    fieldEditor=createFieldEditor(host,{
      compiler:runtime.compiler,getDraft:fieldDraft,download,
      async loadRequirementSnapshot(file){
        let packet
        try{packet=JSON.parse(await file.text())}catch{}
        if(packet?.format!=="viz-studio-1")throw Error("Choose a checked Studio snapshot JSON file.")
        return (await checkedStudioSnapshot(packet)).snapshot
      },
      async preview(proposal){
        const target=doc
        const before=target.accepted?.model.execution
        const result=await run(proposal)
        if(!result||doc!==target||doc.tab!=="edit")return
        staged={result,proposal,target,from:target.source}
        return {before,after:result.model.execution}
      },
      async apply(proposal,edits){
        if(!staged||staged.target!==doc||staged.from!==doc.source||staged.proposal.after!==proposal.after||current!==staged.result){
          throw Error("The draft has changed. Preview the fields again.")
        }
        doc.beforeEdit=doc.source
        doc.pendingFields=null
        doc.source=proposal.source
        doc.undo=null
        current.preview=false
        doc.accepted=current
        releaseUnusedLayouts()
        current.proposal={name:proposal.name,affected:proposal.affected,fields:edits,before:proposal.before,after:proposal.after,changes:proposal.changes}
        doc.positions.source=[0,0,0,0]
        staged=null
        modified()
        status("Applied · "+proposal.changes.map(c=>c.id).join(" · "))
        return true
      },
      async discard(){
        if(!staged||staged.target!==doc)return true
        staged=null
        const accepted=doc.accepted
        if(accepted?.tableLayout&&accepted.source===doc.source&&accepted.data===doc.data){
          show(accepted,true)
          status(accepted.message)
          return true
        }
        return !!await run()
      },
      async undo(){
        if(!doc.beforeEdit)return false
        staged=null
        const old=doc.source
        doc.source=doc.beforeEdit
        doc.beforeEdit=null
        if(!await run()){doc.beforeEdit=doc.source;doc.source=old;return false}
        modified()
        return true
      }
    })
  }catch(e){
    fieldEditor=null
    host.replaceChildren()
    const error=node("p",host,[e.code,e.message,"Correct the source to edit its checked fields."].filter(Boolean).join(" · "))
    error.style.padding="22px"
  }
}
function loadBuffer(){
  for(const b of tabs){
    const active=b.dataset.tab===doc.tab
    b.setAttribute("aria-selected",String(active))
    b.tabIndex=active?0:-1
  }
  const generated=doc.tab==="data"&&!!(doc.dense||doc.typed)
  $("saveArrow").hidden=!generated
  $("reviewArrow").hidden=doc.tab!=="data"||!runtime.compiler.reviewArrow
  // Generate dense input on demand when the live renderer is unavailable.
  if(generated&&!doc.block){
    try{return prepareBlock()}catch(error){diagnostic(error)}
  }
  $("buffer").setAttribute("aria-labelledby",doc.tab+"Tab")
  $("filename").textContent=filename()
  const editing=doc.tab==="edit"
  editor.hidden=$("mirror").hidden=editing
  $("fieldEditor").hidden=!editing
  if(editing)return renderFields()
  editor.setAttribute("aria-label",doc.arrow&&doc.tab==="data"?"Arrow input metadata, read only":doc.tab==="source"?"viz-lang source":"JSON data")
  if(doc.tab==="source")editor.setAttribute("aria-description","Tab indents. Escape moves to Open file. Shift and Tab move to Save file.")
  else editor.removeAttribute("aria-description")
  editor.readOnly=!!(doc.arrow||doc.dense||doc.typed)&&doc.tab==="data"
  if((doc.dense||doc.typed)&&doc.tab==="data")editor.setAttribute("aria-label","Generated samples and input recipe, read only")
  editor.value=doc[doc.tab]
  const [start,end,top,left]=doc.positions[doc.tab]||[0,0,0,0]
  editor.setSelectionRange(start,end)
  editor.scrollTo(left,top)
  highlight()
}
function changeTab(tab){
  if(tab===doc.tab)return
  if(doc.tab==="edit"){
    rememberFields()
    fieldEditor?.cancel()
    if(!staged && current?.preview)run()
  }
  doc.positions[doc.tab]=[editor.selectionStart,editor.selectionEnd,editor.scrollTop,editor.scrollLeft]
  doc.tab=tab
  loadBuffer()
}
for(const b of tabs){
  b.onclick=()=>changeTab(b.dataset.tab)
  b.onkeydown=e=>{
    if(e.ctrlKey||e.metaKey||e.altKey)return
    if(!["ArrowLeft","ArrowRight","Home","End"].includes(e.key))return
    e.preventDefault()
    const target=e.key==="Home"?tabs[0]:e.key==="End"?tabs.at(-1):tabs[(tabs.indexOf(b)+(e.key==="ArrowLeft"?-1:1)+tabs.length)%tabs.length]
    changeTab(target.dataset.tab)
    target.focus()
  }
}
editor.onscroll=syncScroll
editor.oninput=()=>{
  doc[doc.tab]=editor.value
  doc.beforeEdit=null
  doc.undo=null
  releaseUnusedLayouts()
  modified()
  highlight()
  schedule()
}
editor.onkeydown=e=>{
  if(e.isComposing)return
  if(e.key==="Escape"){
    e.preventDefault()
    $(doc.tab==="source"?"openFile":doc.tab+"Tab").focus()
    return
  }
  if(e.key==="Tab" && !e.shiftKey && doc.tab==="source"){
    e.preventDefault()
    const start=editor.selectionStart,end=editor.selectionEnd
    if(start===end)editor.setRangeText("    ",start,end,"end")
    else {
      const line=editor.value.lastIndexOf("\n",start-1)+1
      const text=editor.value.slice(line,end).replace(/^(?!$)/gm,"    ")
      editor.setRangeText(text,line,end,"select")
    }
    editor.oninput()
  }
}
document.addEventListener("keydown",e=>{
  if(!(e.metaKey||e.ctrlKey))return
  if(document.querySelector("dialog[open]")){
    if(e.key==="Enter"||e.key.toLowerCase()==="s")e.preventDefault()
    return
  }
  if(doc?.tab==="edit")return
  if(e.key==="Enter"){e.preventDefault();run()}
  if(e.key.toLowerCase()==="s" && doc){e.preventDefault();$("downloadSource").click()}
})
$("live").onchange=()=>{
  if($("live").checked)run()
  else if(doc.source!==doc.accepted?.source || doc.data!==doc.accepted?.data) schedule()
}
if(!/Mac|iPhone|iPad/.test(navigator.platform))$("run").querySelector("kbd").textContent="Ctrl ↵"
$("run").onclick=()=>run()
$("reset").onclick=()=>{
  const draft=fresh(doc.sample,doc.volume??doc.flow??doc.ridge)
  const old=doc
  old.block?.destroy();old.block=null
  old.undo=null
  draft.undo=old
  drafts.set(doc.sample,draft)
  openSample(doc.sample,true)
  modified()
}
$("undo").onclick=()=>{
  if(!doc.undo)return
  drafts.set(doc.sample,doc.undo)
  openSample(doc.sample,true)
  modified()
}

function download(name,blob){
  const url=URL.createObjectURL(blob)
  const a=document.createElement("a")
  a.href=url
  a.download=name
  a.click()
  setTimeout(()=>URL.revokeObjectURL(url),5000)
}
$("saveArrow").onclick=()=>{
  if(doc.tab!=="data"||!(doc.dense||doc.typed))return
  try{
    const table=prepareBlock()
    const {name,source}=doc.sample
    const id=doc.source===source?runtime.compiler.check(source).definitions[name]?.id:null
    const {recipe,fields}=doc.generated
    const bytes=runtime.exportArrow(table,generatedArrowOptions(name,id,recipe,fields))
    download(name+".arrows",new Blob([bytes],{type:"application/vnd.apache.arrow.stream"}))
  }catch(error){diagnostic(error)}
}
$("downloadSource").onclick=()=>{
  if(doc.arrow&&doc.tab==="data")return download(doc.arrow.name,new Blob([doc.arrow.bytes],{type:"application/vnd.apache.arrow.file"}))
  const type=doc.tab==="data"?"application/json":"text/plain"
  download(filename(),new Blob([doc[doc.tab]],{type}))
}
$("png").disabled=true
$("png").onclick=async()=>{
  const name=current.name
  try{
    download(name+".png",await view.png())
  }catch(e){diagnostic(e)}
}
function offerStudioRevision(original,incoming,previousStatus){
  const dialog=$("studioRevision")
  const title=$("studioRevisionHeading")
  const confirmation=$("studioRevisionConfirm")
  const transfer=$("studioRevisionTransfer")
  const pending=original.pendingFields?.source===original.source?original.pendingFields:null
  let compatible=false
  try{compatible=fieldDraft().compatible}catch{}
  const {conflicts,details}=compareStudioRevision(runtime.compiler,original.sample,incoming,pending,compatible)
  title.textContent="Review revision "+original.sample.snapshot.revision+" → "+incoming.snapshot.revision
  $("studioRevisionStatus").textContent=conflicts.length?
    "Keep the private draft or open the imported snapshot on its own.":
    "The selected fields can transfer. Confirm the two snapshots are from the same project."
  $("studioRevisionConflicts").replaceChildren()
  for(const reason of conflicts)node("li",$("studioRevisionConflicts"),reason)
  const container=$("studioRevisionDetails")
  container.replaceChildren()
  for(const {label,before,after,same} of details){
    node("dt",container,label)
    node("dd",container,same?before:"Original · "+before)
    if(!same)node("dd",container,"Imported · "+after)
  }
  $("studioRevisionConfirmLabel").hidden=!!conflicts.length
  confirmation.checked=false
  transfer.disabled=true
  confirmation.onchange=()=>{transfer.disabled=!!conflicts.length||!confirmation.checked}
  dialog.oncancel=()=>{
    status(previousStatus.message,previousStatus.error)
  }
  $("studioRevisionKeep").onclick=()=>{
    dialog.close()
    status(previousStatus.message,previousStatus.error)
  }
  $("studioRevisionOpen").onclick=()=>{
    dialog.close()
    navigate(incoming)
  }
  transfer.onclick=()=>{
    if(transfer.disabled||doc!==original)return
    const replacement=fresh(incoming)
    replacement.tab="edit"
    replacement.pendingFields={target:pending.target,edits:pending.edits,source:replacement.source,transferred:true}
    drafts.set(incoming,replacement)
    original.sample.snapshot.conflict="This draft uses revision "+original.sample.snapshot.revision+
      ". Private edits were carried to revision "+incoming.snapshot.revision+"."
    dialog.close()
    navigate(incoming)
  }
  dialog.showModal()
  title.focus()
}

// Snapshot imports stay private. Revision numbers do not identify a store.
async function checkedStudioSnapshot(packet){
  const {revision,name,id,source,checker,rules,json,ipc,data_id}=packet
  const digest=value=>typeof value==="string"&&/^[a-f0-9]{64}$/.test(value)
  if(!Number.isSafeInteger(revision)||revision<1||typeof name!=="string"||
     typeof source!=="string"||![id,rules,checker,data_id].every(digest))
    throw Error("Invalid Studio snapshot header.")
  const checked=runtime.compiler.check(source)
  if(checked.checker!==checker)throw Error("Compiler changed. Rebuild Studio and export a fresh snapshot.")
  if(checked.definitions[name]?.kind!=="chart"||checked.definitions[name].id!==id||
     Object.values(checked.definitions).filter(d=>d.kind==="chart").length!==1)
    throw Error("The source differs from the checked chart in this snapshot.")
  let arrow=null,snapshotData
  if((typeof ipc==="string")===(typeof json==="string"))throw Error("Expected exactly one Studio dataset.")
  const bytes=typeof ipc==="string"?decodeBase64Bytes(ipc).buffer:new TextEncoder().encode(json)
  const datasetHash=Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",bytes)),b=>b.toString(16).padStart(2,"0")).join("")
  if(data_id!==datasetHash)throw Error("Snapshot data differs from its fingerprint. Export a fresh Studio snapshot.")
  if(typeof ipc==="string"){
    const file=new File([bytes],name+".ipc")
    arrow={name:file.name,file,bytes,metadata:await runtime.inspectArrow(file)}
  }else{
    snapshotData=runtime.compiler.snapshotData(json,data_id)
  }
  const fixtureReview=readFixtureReview(runtime.compiler,packet)
  const callerMetadata=Object.hasOwn(packet,"outside_callers")
  const outside=callerMetadata?packet.outside_callers:{}
  if(!outside||typeof outside!=="object"||Array.isArray(outside)||
      Object.entries(outside).some(([target,count])=>!Object.hasOwn(checked.definitions,target)||!Number.isSafeInteger(count)||count<1))
    throw Error("Invalid Studio project callers.")
  const snapshot={name,revision,id,checker,rules,data_id,inputJson:json,fixtureReview,outside:Object.assign(Object.create(null),outside),callerMetadata}
  return {name:"project_"+samples.length,label:name+" · r"+revision,source,snapshotData,arrow,snapshot,
    info:"Private project draft · revision "+revision+". Preview changes in Edit, then export the inspected patch for viz preview."}
}
async function openSnapshot(packet,token,previousStatus){
  const sample=await checkedStudioSnapshot(packet)
  if(token!==version)return
  const {snapshot}=sample
  const {name,revision}=snapshot
  for(const other of samples){
    const previous=other.snapshot
    if(other.lesson||!previous||previous.name!==name||previous.revision===revision)continue
    const [older,newer]=previous.revision<revision?[previous,snapshot]:[snapshot,previous]
    if(older.id!==newer.id||older.rules!==newer.rules||JSON.stringify(older.outside)!==JSON.stringify(newer.outside))
      older.notice="Chart, callers or requirements differ in revision "+newer.revision+". Confirm that snapshot belongs to your project."
  }
  samples.push(sample)
  const button=node("button",$("nav"),sample.label)
  button.dataset.sample=sample.name
  button.onclick=()=>navigate(sample)
  node("option",$("mobileMenu"),sample.label).value=sample.name
  const active=doc?.sample.snapshot
  if(!doc?.sample.lesson&&active?.name===name&&revision>active.revision){
    rememberFields()
    offerStudioRevision(doc,sample,previousStatus)
    return
  }
  // A local project is unavailable on reload, so do not make a public hash.
  navigate(sample)
}
$("openFile").onclick=()=>$("file").click()
$("file").onchange=async e=>{
  const files=Array.from(e.target.files)
  e.target.value=""
  if(!files.length) return
  const token=cancel()
  const previous={message:$("statusText").textContent,error:$("runStatus").classList.contains("error")}
  // Clear an earlier failure as soon as a new read starts. Navigation and
  // private edits invalidate the token before any late read can update the UI.
  status(files.length===1?"Opening "+files[0].name+"…":"Opening files…")
  try{
    const changes={}
    let arrowChange=null
    for(const file of files){
      const ext=file.name.toLowerCase().split(".").pop()
      if(!["viz","csv","json","arrow","arrows","ipc"].includes(ext))throw new Error("Open a .viz, .csv, .json, .arrow, .arrows or .ipc file.")
      if(["arrow","arrows","ipc"].includes(ext)){
        if(arrowChange)throw new Error("Choose at most one Arrow data file.")
        const metadata=await runtime.inspectArrow(file)
        arrowChange={name:file.name,file,bytes:await file.arrayBuffer(),metadata}
        continue
      }
      const tab=ext==="viz"?"source":"data"
      if(tab in changes)throw new Error("Choose at most one source file and one data file.")
      const text=await file.text()
      if(ext==="json"){
        let packet
        try{packet=JSON.parse(text)}catch{/* Let the normal data editor show invalid JSON. */}
        if(packet?.format==="viz-project-comparison-1"){
          if(files.length!==1)throw Error("Open a project comparison on its own.")
          if(token!==version)return
          if(!comparison)throw Error("Wait for Studio to finish starting before opening a comparison.")
          stopSpin()
          await comparison.open("local",packet)
          if(token===version)status(previous.message,previous.error)
          return
        }
        if(packet?.format==="viz-studio-1"){
          if(files.length!==1)throw Error("Open a Studio snapshot on its own.")
          return await openSnapshot(packet,token,previous)
        }
      }
      changes[tab]=ext==="csv"?csv(text):text
    }
    if(token!==version)return
    if(arrowChange||"data" in changes){doc.dense=null;doc.typed=null;doc.block?.destroy();doc.block=null}
    if(arrowChange){doc.arrow=arrowChange;doc.data=JSON.stringify(arrowChange.metadata,null,2);doc.originalData=doc.data}
    else if("data" in changes)doc.arrow=null
    Object.assign(doc,changes)
    if(isIrisStudy(doc.sample.name))doc.privateIrisInput=true
    doc.tab="source" in changes?"source":"data"
    doc.positions={}
    doc.undo=null
    releaseUnusedLayouts()
    modified()
    loadBuffer()
    run()
  }catch(e){if(token===version)diagnostic(e)}
}
$("openHelp").onclick=()=>$("help").showModal()
$("closeHelp").onclick=()=>$("help").close()
$("compute").onclick=openInspector
$("closeInspector").onclick=()=>$("inspector").close()
$("saveReport").onclick=()=>{
  if(!current)return
  const execution=current.model.execution||{}
  const report={name:current.name,execution,graph:runtime.graph?.(current.source,execution.name||current.name)||null,
    arrow:current.arrow?.metadata||null,proposal:current.proposal||null,
    layout:view?.layoutReport,interaction:current.model.resident?.interaction,
    framePacing:current.model.resident?view?.framePacing:undefined,
    projection:current.model.resident?.links?view?.projection:undefined,
    histogramChart:fractionControls.report??undefined,
    densityInspection:densityControls.inspection??undefined}
  download(current.name+"-performance.json",new Blob([JSON.stringify(report,null,2)],{type:"application/json"}))
}
$("zoomIn").onclick=()=>view.zoom(1.2)
$("zoomOut").onclick=()=>view.zoom(1/1.2)
$("home").onclick=()=>{view.reset();$("selection").textContent=""}
$("cameraTools").hidden=true
$("density").onchange=e=>setSize(Number(e.target.value))
$("spin").onclick=toggleSpin
$("distributionMode").onchange=e=>{
  try{view.setDistribution(e.target.value)}
  catch(error){e.target.value=view.distribution;diagnostic(error)}
}
const fractionControls=createFractionControls()
const densityControls=createProjectionControls({plot:$("plot"),onError:diagnostic,fractions:fractionControls})
let markerRevision=0,markerPending=false
function clearMarkerInspection(){
  markerRevision++
  markerPending=false
  $("marker-report").hidden=true
}
function updateMarkerControls(){
  const recipe=current?.model.resident?.distribution?.equalTailRecipe
  $("equal-tail").hidden=$("inspect-markers").hidden=!recipe
  $("equal-tail").setAttribute("aria-pressed",String(!!view?.equalTail))
  $("inspect-markers").disabled=!recipe||!view?.equalTail||markerPending
  if(recipe)$("inspect-markers").title="Read "+format(recipe.summaryBytes)+" bytes from the GPU"
}
$("equal-tail").onclick=()=>{
  try{
    view.setEqualTail(!view.equalTail)
    clearMarkerInspection()
    updateMarkerControls()
  }catch(error){diagnostic(error)}
}
$("inspect-markers").onclick=async()=>{
  const revision=markerRevision
  const summaryBytes=current.model.resident.distribution.equalTailRecipe.summaryBytes
  markerPending=true
  updateMarkerControls()
  try{
    const data=await view.inspectEqualTail()
    if(revision!==markerRevision||!data)return
    for(const group of ["all","selected"]){
      const result=data[group]
      $("marker-"+group+"-count").textContent=format(result.count)
      for(const rank of ["p10","p50","p90"])
        $("marker-"+group+"-"+rank).textContent=result[rank]===null?"—":format(result[rank]+1)
    }
    $("marker-report").hidden=false
    $("marker-status").textContent="Percentile bins · "+format(summaryBytes)+" bytes read."
  }catch(error){if(revision===markerRevision)diagnostic(error)}
  finally{
    if(revision===markerRevision){
      markerPending=false
      updateMarkerControls()
    }
  }
}
$("closeBins").onclick=()=>$("binDetails").close()
$("inspectBins").onclick=async()=>{
  const snapshot=current
  $("inspectBins").disabled=true
  try{
    const data=await view.inspectDistribution()
    if(!data||snapshot!==current)return
    const cumulative=data.mode==="cumulative"
    $("binHeading").textContent=cumulative?"Cumulative counts":"Bin counts"
    $("binUnit").textContent=cumulative?"Through bin":"Bin"
    $("binCaption").textContent=format(data.selected)+" brushed of "+format(data.total)+
      " points. "+(cumulative?"Both bars use the full sample as their scale.":"The tallest bin sets the scale.")+
      " Read "+format(data.bytes)+" bytes from the device."
    const rows=$("binRows")
    rows.replaceChildren()
    for(let i=0;i<data.all.length;i++){
      const row=node("tr",rows)
      node("th",row,String(i+1)).scope="row"
      for(const series of ["all","brushed"]){
        const cell=node("td",row,format(data[series][i]))
        const track=node("span",cell)
        track.className="binTrack"+(series==="brushed"?" binBrushed":"")
        track.setAttribute("aria-hidden","true")
        node("i",track).style.width=100*data[series][i]/Math.max(1,data.denominator)+"%"
      }
    }
    $("binDetails").showModal()
    $("binDetails").scrollTop=0
  }catch(error){if(current===snapshot)diagnostic(error)}
  finally{$("inspectBins").disabled=false}
}
$("clearBrush").onclick=()=>view.clearSelection()
$("measureBrush").onclick=async()=>{
  const snapshot=current
  try{
    const result=await view.selection()
    if(snapshot===current&&result)$("selection").textContent=format(result.selected)+" / "+format(result.total)+" selected"
  }catch(e){diagnostic(e)}
}
$("expand").onclick=()=>{
  const big=document.body.classList.toggle("expanded")
  $("expand").textContent=big?"Show editor":"Expand plot"
  pressed($("expand"),big)
}
document.addEventListener("keydown",e=>{
  if(e.key==="Escape"&&spinFrame&&!document.querySelector("dialog[open]"))stopSpin()
})
if(/^https?:$/.test(location.protocol)){
  const link=node("a",document.querySelector("header .actions"),"Examples")
  link.href=location.pathname.endsWith(".html")?"./examples.html":"/examples"
  $("galleryBack").href=link.href
  $("galleryBack").setAttribute("aria-label","viz-lang gallery")
  link.className="secondary"
  link.style.cssText="display:inline-flex;align-items:center;padding:10px 14px"
}
function fromHash(){
  const requested=location.hash.slice(1)
  const item=samples.find(s=>(!s.snapshot||s.lesson)&&s.name===requested)
  const notice=$("routeNotice")
  notice.hidden=!requested||comparisonRoute()||!!item
  if(!notice.hidden){
    notice.textContent="That example is unavailable. Showing "+samples[0].label+"."
    history.replaceState(null,"","#"+samples[0].name)
  }
  const url=new URL(location.href)
  if(!["braid","spiral"].includes(item?.name)){
    url.searchParams.delete("density")
    url.searchParams.delete("line")
    url.searchParams.delete("compareLine")
    url.searchParams.delete("fraction")
  }
  if(!item?.catalogue)url.searchParams.delete("feature")
  if(!item?.volume)url.searchParams.delete("view")
  if(!item?.ridge)url.searchParams.delete("ridge")
  if(item?.name!=="tide_watch")url.searchParams.delete("interval")
  if(!item?.flow)url.searchParams.delete("track")
  if(!irisSpecimenFromURL(url))setIrisSpecimen(url,null)
  if((!item?.flight&&!["altitude","lunar_range","orbit_path","orbit_depth"].includes(item?.name))||linkedTime()==null)
    url.searchParams.delete("t")
  if(url.href!==location.href)history.replaceState(null,"",url)
  lastLocation=location.href
  return orbitLinks.variant(item||samples[0],linkedTime())
}
let comparison
function comparisonRoute(){
  return location.hash==="#compare"||location.hash==="#station_shift"
}
function setComparisonRoute(study,specimen=null,push=false){
  const url=new URL(location.href)
  url.searchParams.delete("density")
  url.searchParams.delete("line")
  url.searchParams.delete("compareLine")
  url.searchParams.delete("fraction")
  url.searchParams.delete("feature")
  url.searchParams.delete("t")
  url.searchParams.delete("view")
  url.searchParams.delete("track")
  url.searchParams.delete("ridge")
  url.searchParams.delete("interval")
  url.hash=study==="station_shift"?"station_shift":"compare"
  setIrisSpecimen(url,study==="compare"?specimen:null)
  if(url.href!==location.href)history[push?"pushState":"replaceState"](null,"",url)
  lastLocation=location.href
}
function openComparison(study="compare",specimen=null,push=false){
  if(!comparison)return
  stopSpin()
  if(!comparisonRoute())comparisonReturn=location.href
  setComparisonRoute(study,specimen,push)
  comparison.open(study,undefined,specimen).catch(diagnostic)
}
function restoreRoute(){
  if(!rendererStarted||lastLocation===location.href)return
  for(const dialog of document.querySelectorAll("dialog[open]"))
    if(dialog.id!=="compareDialog"||!comparisonRoute())dialog.close()
  if(comparisonRoute())return openComparison(location.hash.slice(1),irisSpecimenFromURL(new URL(location.href)))
  openSample(fromHash())
}
window.addEventListener("popstate",restoreRoute)
window.addEventListener("hashchange",restoreRoute)
try{
  runtime=await createRuntime(wasmBytes())
  createArrowReview(runtime.compiler,arrowReviewFixture)
  flowLinks=studioFlowLinks(runtime)
  const library=studioCatalogue??runtime.compiler.library()
  samples.push(...denseExamples(library),...standardExamples(library),...projectExamples(runtime))
  if(stationFixtureLesson){
    const lesson=await checkedStudioSnapshot(stationFixtureLesson.packet)
    Object.assign(lesson,{name:stationFixtureLesson.name,label:"Station fixture",kind:"line",project:true,
      lesson:stationFixtureLesson.choices,info:stationFixtureLesson.description})
    samples.push(lesson)
  }
  menu()
  setTheme("coast")
  openSample(fromHash())
  try{
    view=await createView($("plot"),runtime,{
      renderer:"webgpu",colors,
      onError(error){
        if(error.code==="E_WEBGPU"){
          stopSpin()
          view=undefined
          if(current)showUnavailable(current,false)
          else showWebGPUError($("plot"),error.message)
        }else diagnostic(error)
      },
      onProjectionCell:densityControls.onProjectionCell,
      onProjectionCellPicking:densityControls.onProjectionCellPicking,
      onBrush({brush,slice}){
        densityControls.invalidate()
        fractionControls.invalidate()
        clearMarkerInspection()
        updateMarkerControls()
        const changed=brush.join()!=="0,0,1,1"||slice.join()!=="0,1"
        $("selection").textContent=changed?"Selection active":""
        $("clearBrush").disabled=!changed
      },
      onSelect(hit){
        flightLinks.pick(hit,true)
        timelineControls.pick(hit)
      },
      onPick(hit){
        orbitLinks.pick(hit)
        lunarLinks.pick(hit)
        flightLinks.pick(hit)
        ridgeLinks.pick(hit)
        volumeLinks.pick(hit)
        flowLinks.pick(hit)
        irisLinks.pick(hit)
        const row=hit&&(hit.sourceRow??current?.model.execution?.sampling?.source_rows[hit.index])
        $("selection").textContent=row!=null?(hit.facet?hit.facet+" · ":"")+"Source row "+format(row+1):hit?"Mark "+format(hit.index+1):""
      },
      onChange({renderer,reason,points,triangles,density,sampling,view:camera}){
        if(current?.model.resident && view?.scene?.resident===current.model.resident && view.scene.ranges &&
            current.lastRange!==view.scene.ranges){
          current.lastRange=view.scene.ranges
          legend()
        }
        $("plot").dataset.renderer=renderer
        $("backend").textContent="Draw · "+renderer
        $("backend").title=reason||""
        $("counts").textContent=sampling?format(sampling.input_rows)+" rows · "+format(points)+" plotted":density?`${format(points)} points · ${camera.zoom.toFixed(2)}×`:view?.scene?.resident?.links?`${format(points)} points · 3 linked views`:`${format(points)} marks · ${format(triangles)} triangles`
      }
    })
  }catch(error){
    if(error.code!=="E_WEBGPU")throw error
    if(!$("plot").querySelector("[data-webgpu-error]"))showWebGPUError($("plot"),error.message)
  }
  rendererStarted=true
  // A gallery shortcut applies once to the public example on first load.
  // Never open a file or inspect a later private draft from a URL.
  const reviewURL=new URL(location.href)
  const openReview=reviewURL.hash==="#envelope"&&reviewURL.searchParams.getAll("reviewArrow").length===1&&
    reviewURL.searchParams.get("reviewArrow")==="sample"
  if(reviewURL.searchParams.has("reviewArrow")){
    reviewURL.searchParams.delete("reviewArrow")
    history.replaceState(null,"",reviewURL)
    lastLocation=location.href
  }
  const initialDocument=doc
  await run()
  if(openReview&&initialDocument===doc&&!doc.changed&&doc.sample.name==="envelope"&&
    !document.querySelector("dialog[open]")&&!$("arrowReviewSample").hidden){
    changeTab("data")
    $("reviewArrow").click()
    $("arrowReviewSample").click()
  }
  comparison=createComparison({runtime,viewFactory:createView,demo:comparisonDemo(),stations:stationDemo(),colors:()=>colors,download,onRoute:setComparisonRoute,onSpecimen:writeIrisSpecimen,onIrisStudy:openIrisStudy,
    onClose:()=>{
      $("mobileMenu").value=doc.sample.name
      if(!comparisonRoute())return
      const fallback=new URL(location.href)
      fallback.search=""
      fallback.hash=doc.sample.snapshot&&!doc.sample.lesson?"":doc.sample.name
      history.replaceState(null,"",comparisonReturn??fallback)
      comparisonReturn=undefined
      lastLocation=location.href
      const control=$("mobileMenu").getClientRects().length?$("mobileMenu"):$("compare")
      control.focus({preventScroll:true})
    }})
  // The toolbar opens a dialog on this chart. Close restores the chart
  // in place. Explicit cross-study links push a navigable comparison.
  $("compare").onclick=()=>openComparison("compare")
  if(comparisonRoute())openComparison(location.hash.slice(1),irisSpecimenFromURL(new URL(location.href)))
}catch(e){diagnostic(e)}
