import {createRuntime} from "./engine.js"
import {createView} from "./view.js"
import {palettes,applyPalette} from "./palettes.js"
import {samples,denseExamples} from "./samples.js"
import {denseInput} from "./dense.js"
import {createFieldEditor} from "./edit.js"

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
  for(const spatial of ["dense",false,true]){
    const title=spatial==="dense"?"Large data":spatial?"3D plots":"2D charts"
    node("h2",$("nav"),title)
    const group=node("optgroup",$("mobileMenu"))
    group.label=title
    for(const item of samples.filter(s=>spatial==="dense"?s.dense:!s.dense&&!!s.spatial===spatial)){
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
  $("mobileMenu").onchange=e=>navigate(samples.find(s=>s.name===e.target.value))
  for(const [key,label] of Object.entries({coast:"Coastal",kiln:"Earth",grove:"Botanical",dusk:"Dusk"})){
    const b=node("button",$("palette"))
    b.dataset.theme=key
    b.title=label
    b.setAttribute("aria-label",label)
    for(const color of palettes[key].slice(0,4)) node("span",b).style.background=color
    b.onclick=()=>setTheme(key)
  }
}

function navigate(sample){
  if(!sample)return
  if(location.hash.slice(1)!==sample.name)history.replaceState(null,"","#"+sample.name)
  openSample(sample)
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
let runtime,view,doc,current,colors,timeout,version=0,spinFrame,lastTurn,fieldEditor,staged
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
function prepareBlock(){
  if(doc.block)return doc.block
  if(view.renderer!=="WebGPU")throw new Error("This example requires WebGPU. Open Studio in a browser with GPU acceleration or choose a smaller 2D chart.")
  const start=performance.now()
  const {values,columns,recipe}=denseInput(doc.sample.name,doc.dense)
  doc.block=runtime.table(columns,values)
  doc.data=doc.originalData=JSON.stringify({format:"Float32Array",order:"row-major",columns,rows:doc.dense,bytes:values.byteLength,recipe,
    sample:Array.from({length:6},(_,i)=>Array.from(values.subarray(i*columns.length,(i+1)*columns.length)))},null,2)
  doc.inputMS=performance.now()-start
  if(doc.tab==="data")loadBuffer()
  return doc.block
}
function fresh(sample){
  const data=dataText(sample.rows,sample.categories)
  return {sample,source:sample.source,data,originalData:data,arrow:null,dense:sample.dense??null,
    tab:"source",changed:false,positions:{},accepted:null,undo:null}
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
  status([prefix,e.hint,current?"The last valid plot is still visible.":""].filter(Boolean).join("\n"),true)
}
function cancel(){
  clearTimeout(timeout)
  return ++version
}
function modified(){
  doc.changed=doc.source!==doc.sample.source || doc.data!==doc.originalData
  document.querySelector(`[data-sample="${doc.sample.name}"]`).classList.toggle("draft",doc.changed)
}
function filename(){
  if(doc.tab==="data"&&doc.dense)return doc.sample.name+"-recipe.json"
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
    transfers:execution.transfers
  })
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
  const swatch=(el,i)=>node("i",el).style.background=colors[i]
  const key=(color,text)=>{
    const item=node("span",host)
    item.className="single"
    swatch(item,color)
    item.append(text)
  }
  if(model.kind==="surface"){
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
  }else{
    for(const [i,s] of model.series.entries()){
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

function show(result,keepView=false){
  const {model,hidden,name,info}=result
  const series=model.series.filter((s,i)=>!hidden.has(i))
  view.update(model.resident?model:{...model,series},keepView)
  current=result
  if(!result.preview)doc.accepted=result
  const spatial=view.scene.spatial
  const linked=!!model.resident?.links
  $("plot").dataset.linked=String(linked)
  $("sceneTools").hidden=!doc.dense&&!linked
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
  $("instructions").textContent=model.resident?.density?"Drag to pan · Scroll or pinch to zoom · Click a point to inspect":linked?"Drag to orbit · Shift + arrows to slice · Esc to clear":spatial?"Drag to rotate · Shift + arrows to inspect":"Hover, tap or use the arrow keys to inspect"
  $("selection").textContent=""
  const target=model.execution?.target||"Wasm"
  $("compute").textContent=(target==="Wasm"?"Compute · Wasm":target)+" · Inspect"
  $("compute").title=[model.execution?.precision,model.execution?.reason].filter(Boolean).join(" · ")
  $("png").disabled=false
  legend()
}

async function run(proposal=null){
  if(!view || !doc) return
  const token=cancel()
  const {changed,sample,arrow}=doc
  const source=proposal?.source??doc.source
  const dense=doc.dense
  status("Checking "+filename()+"…")
  try{
    const block=dense?prepareBlock():null
    const data=doc.data
    const {rows,categories}=arrow||dense?{rows:[],categories:[]} : dataInput(data)
    const start=performance.now()
    let model
    if(block){
      model=await runtime.prepareTable(source,null,block)
    }else if(arrow){
      model=await runtime.prepareArrow(source,null,arrow.file,[],{resident:view.renderer==="WebGPU"})
    }else{
      model=await runtime.prepare(source,null,rows,categories,{resident:view.renderer==="WebGPU"})
    }
    const submitted=performance.now()
    if(token!==version){model.resident?.destroy();return}
    const name=model.execution?.name||source.match(/\bchart\s+(\w+)/)?.[1]||sample.name
    const info=changed ? model.axes.filter(Boolean).join(" · ") : sample.info
    model.title ||= name
    const execution=model.execution
    const rowCount=execution?.rows??rows.length
    const message=[
      `Checked ${name} · ${format(rowCount)} input ${rowCount===1?"row":"rows"}`,
      execution?.dropped ? format(execution.dropped)+" dropped" : "",
      execution?.groups?.length ? format(execution.groups.length)+(execution.groups.length===1?" group":" groups") : "",
    ].filter(Boolean).join(" · ")
    show({model,name,info,source,data,message,arrow,preview:!!proposal?.source,hidden:new Set()},current?.model.kind===model.kind && current?.name===name)
    await view.ready()
    if(token!==version)return
    const ready=performance.now()
    if(execution){
      execution.timing={prepare_ms:submitted-start,draw_to_ready_ms:ready-submitted,
        sample_input_setup_ms:dense?doc.inputMS:undefined}
    }
    if(dense){
      $("sceneTime").textContent=(ready-submitted).toFixed(1)+" ms draw"
      $("sceneTime").title="Wall time from chart setup through GPU queue completion on the last run"
    }
    status(proposal?.source?"Preview · "+proposal.changes.map(c=>c.id).join(" · "):message)
    $("filename").textContent=filename()
    return current
  }catch(e){if(token===version){if(proposal?.source)throw e;diagnostic(e)}}

}
function schedule(){
  cancel()
  if($("live").checked){
    status("Waiting for edits…")
    timeout=setTimeout(run,550)
  }else status("Draft changed. Run the plot to check it.")
}

function openSample(sample){
  staged=null
  fieldEditor?.cancel()
  cancel()
  stopSpin()
  if(doc?.block && doc.sample!==sample){doc.block.destroy();doc.block=null}
  if(!drafts.has(sample.name))drafts.set(sample.name,fresh(sample))
  doc=drafts.get(sample.name)
  for(const b of document.querySelectorAll("[data-sample]"))pressed(b,b.dataset.sample===sample.name)
  $("mobileMenu").value=sample.name
  loadBuffer()
  if(doc.accepted && !doc.accepted.model.resident){
    show(doc.accepted)
    if(doc.source===doc.accepted.source && doc.data===doc.accepted.data) return status(doc.accepted.message)
    if(!$("live").checked) return status("Draft changed. Run the plot to check it.")
  }
  run()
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
    const tokens=/"(?:[^"\\]|\\.)*"|\/\/[^\n]*|\b(?:pub|chart|fn|kernel|performance|link|projection|resident|max_readback|max_allocations|complexity|linear|law|spec|let|if|else|title|axes|data|rows|mutate|filter|as|when|bins|missing|gap|reject|drop|compute|gpu|f64|i64|String|bool|true|false|requires|ensures|line|area|bar|histogram|heatmap|donut|scatter|line3d|scatter3d|bar3d|surface|interval|group_by|summarize|arrange|mean|sd)\b|\|>/g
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
  return {name:chartNames[0],source:doc.source,canUndo:!!doc.beforeEdit}
}
function renderFields(){
  const host=$("fieldEditor")
  try{
    const draft=fieldDraft()
    if(fieldEditor){fieldEditor.refresh();return}
    host.replaceChildren()
    fieldEditor=createFieldEditor(host,{
      compiler:runtime.compiler,getDraft:fieldDraft,download,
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
        doc.source=proposal.source
        doc.undo=null
        current.preview=false
        doc.accepted=current
        current.proposal={fields:edits,before:proposal.before,after:proposal.after,changes:proposal.changes}
        doc.positions.source=[0,0,0,0]
        staged=null
        modified()
        status("Applied · "+proposal.changes.map(c=>c.id).join(" · "))
        return true
      },
      async discard(){
        if(!staged||staged.target!==doc)return true
        staged=null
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
  $("buffer").setAttribute("aria-labelledby",doc.tab+"Tab")
  $("filename").textContent=filename()
  const editing=doc.tab==="edit"
  editor.hidden=$("mirror").hidden=editing
  $("fieldEditor").hidden=!editing
  if(editing)return renderFields()
  editor.setAttribute("aria-label",doc.arrow&&doc.tab==="data"?"Arrow input metadata, read only":doc.tab==="source"?"viz-lang source":"JSON data")
  editor.readOnly=!!(doc.arrow||doc.dense)&&doc.tab==="data"
  if(doc.dense&&doc.tab==="data")editor.setAttribute("aria-label","Generated samples and input recipe, read only")
  editor.value=doc[doc.tab]
  const [start,end,top,left]=doc.positions[doc.tab]||[0,0,0,0]
  editor.setSelectionRange(start,end)
  editor.scrollTo(left,top)
  highlight()
}
function changeTab(tab){
  if(tab===doc.tab)return
  if(doc.tab==="edit"){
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
  modified()
  highlight()
  schedule()
}
editor.onkeydown=e=>{
  if(e.key==="Escape")$(doc.tab+"Tab").focus()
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
  if($("help").open || !(e.metaKey||e.ctrlKey)||doc?.tab==="edit")return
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
  const draft=fresh(doc.sample)
  const old=doc
  old.block?.destroy();old.block=null
  old.undo=null
  draft.undo=old
  drafts.set(doc.sample.name,draft)
  openSample(doc.sample)
  modified()
}
$("undo").onclick=()=>{
  if(!doc.undo)return
  drafts.set(doc.sample.name,doc.undo)
  openSample(doc.sample)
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
$("openFile").onclick=()=>$("file").click()
$("file").onchange=async e=>{
  const files=Array.from(e.target.files)
  e.target.value=""
  if(!files.length) return
  const token=cancel()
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
      changes[tab]=ext==="csv"?csv(text):text
    }
    if(token!==version)return
    if(arrowChange||"data" in changes){doc.dense=null;doc.block?.destroy();doc.block=null}
    if(arrowChange){doc.arrow=arrowChange;doc.data=JSON.stringify(arrowChange.metadata,null,2);doc.originalData=doc.data}
    else if("data" in changes)doc.arrow=null
    Object.assign(doc,changes)
    doc.tab="source" in changes?"source":"data"
    doc.positions={}
    doc.undo=null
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
    arrow:current.arrow?.metadata||null,proposal:current.proposal||null}
  download(current.name+"-performance.json",new Blob([JSON.stringify(report,null,2)],{type:"application/json"}))
}
$("zoomIn").onclick=()=>view.zoom(1.2)
$("zoomOut").onclick=()=>view.zoom(1/1.2)
$("home").onclick=()=>{view.reset();$("selection").textContent=""}
$("cameraTools").hidden=true
$("density").onchange=e=>setSize(Number(e.target.value))
$("spin").onclick=toggleSpin
$("clearBrush").onclick=()=>view.clearSelection()
$("measureBrush").onclick=async()=>{
  const snapshot=current
  try{
    const result=await view.selection()
    if(snapshot===current)$("selection").textContent=format(result.selected)+" / "+format(result.total)+" selected"
  }catch(e){diagnostic(e)}
}
$("expand").onclick=()=>{
  const big=document.body.classList.toggle("expanded")
  $("expand").textContent=big?"Show editor":"Expand plot"
  pressed($("expand"),big)
}
document.addEventListener("keydown",e=>{
  if(e.key==="Escape"&&spinFrame)stopSpin()
})
if(/^https?:$/.test(location.protocol)){
  const link=node("a",document.querySelector("header .actions"),"Examples")
  link.href=location.pathname.endsWith(".html")?"./index.html":"/examples"
  link.className="secondary"
  link.style.cssText="display:inline-flex;align-items:center;padding:10px 14px"
}
const fromHash=()=>samples.find(s=>s.name===location.hash.slice(1))
window.addEventListener("hashchange",()=>{const sample=fromHash();if(sample)openSample(sample)})
try{
  runtime=await createRuntime(wasmBytes())
  samples.push(...denseExamples(runtime.compiler.library()))
  menu()
  setTheme("coast")
  openSample(fromHash()||samples[0])
  view=await createView($("plot"),runtime,{
    colors,
    onError:diagnostic,
    onFallback(model){
      if(!current)return
      current.model=model
      $("compute").textContent="Compute · Wasm"
      $("compute").title=model.execution?.reason||""
      legend()
    },
    onBrush({brush,slice}){
      const changed=brush.join()!=="0,0,1,1"||slice.join()!=="0,1"
      $("selection").textContent=changed?"Selection active":""
      $("clearBrush").disabled=!changed
    },
    onPick(hit){
      $("selection").textContent=hit?"Mark "+format(hit.index+1):""
    },
    onChange({renderer,reason,points,triangles,density,view:camera}){
      if(current?.model.resident && view?.scene?.resident===current.model.resident && view.scene.ranges &&
          current.lastRange!==view.scene.ranges){
        current.lastRange=view.scene.ranges
        legend()
      }
      $("plot").dataset.renderer=renderer
      $("backend").textContent="Draw · "+renderer
      $("backend").title=reason||""
      $("counts").textContent=density?`${format(points)} points · ${camera.zoom.toFixed(2)}×`:view?.scene?.resident?.links?`${format(points)} points · 3 linked views`:`${format(points)} marks · ${format(triangles)} triangles`
    }
  })
  await run()
}catch(e){diagnostic(e)}
