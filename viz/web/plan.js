import {createRuntime} from "./engine.js"
import {createView} from "./view.js"
import {palettes,applyPalette} from "./palettes.js"

const planGallery=document.getElementById("plan-gallery")
if(location.protocol==="file:"){
  planGallery.href="./viz-lang-Studio.html"
  planGallery.setAttribute("aria-label","viz-lang Studio")
}else if(location.pathname.endsWith(".html")){
  planGallery.href="./examples.html"
}

const syntax = [
  ["Typed pipes", "Rust types, R flow", "Declare columns once. Each step names a transformation that an agent can inspect or change.", "Long pipelines need clear rules for column names, grouping and missing values."],
  ["Chart blocks", "Put the mark first", "Write the coordinate expressions directly inside the shape. Named functions hold calculations you want to reuse.", "Great for short formulas. Larger data transformations need helpers or a separate table step."],
  ["Rust builders", "Compose with methods", "Chain methods on a typed table. Rust users can follow the receiver, each closure and the resulting plot.", "More punctuation and repeated row references. This would need a new method and closure system."],
  ["Graphic layers", "Map once, then layer", "Bind a dataset to visual channels, then add marks with the same mappings. This mirrors the way ggplot2 builds a figure.", "Layer inheritance is concise but an agent needs a reliable way to inspect effective settings."],
]
const groups=[
  ["palette","Color direction","Try a palette, then scroll back to inspect it.",[
    ["coast","Coastal","Indigo, sea glass and burnt orange."],
    ["kiln","Earth","Deep teal, mint and fired clay."],
    ["grove","Botanical","Forest, leaf green and violet."]
  ]],
  ["data","Table design","How should an agent learn the data shape?",[
    ["schema","Typed columns","List fields in the chart signature. Catch schema changes before rendering."],
    ["frame","Named data frames","Define reusable Rust-like row types. More setup, less repeated schema."],
    ["infer","Infer from samples","Read a small file and suggest types. Ask for confirmation on ambiguous fields."]
  ]],
  ["transform","Data preparation","Which part of R is most useful?",[
    ["verbs","Pipes and verbs","Filter rows, derive fields, group and summarize with named steps."],
    ["vector","Vector expressions","Compute across entire columns. Keep length and null behavior explicit."],
    ["crate","Rust for data prep","Let a crate prepare rows. Keep the chart language small."]
  ]],
  ["gaps","Missing values","What should a line do at a null?",[
    ["break","Show a gap","Keep real discontinuities visible. Count omissions in the receipt."],
    ["strict","Stop and explain","Reject the input with the row and column that need attention."],
    ["policy","Require a choice","Make every chart state its missing-data rule. More typing, more explicit intent."]
  ]],
  ["interop","Rust integration","Which workflow should come first?",[
    ["cargo","Inside Cargo","Compile .viz modules beside Rust. Replace one function at a time."],
    ["notebook","Browser workspace","Explore data without recompiling. Only Wasm-ready features are available."],
    ["both","Paired releases","Gate new features on identical Rust and Wasm examples. More release work."]
  ]],
  ["review","Agent review","What should block an edit?",[
    ["laws","Chart contracts","Check types, explicit rules, data dimensions and missing values."],
    ["visual","Image comparisons","Also compare fixed views. Manage noise from fonts and GPU differences."],
    ["proof","Proved transforms","Require proofs for supported numeric kernels. Limit the first scope to scalar integers."]
  ]],
  ["next","First milestone","What should the language excel at first?",[
    ["both","2D and 3D together","Reuse one table for a chart and a rotatable scene. Link selections."],
    ["stats","Statistical charts","Prioritize groups, faceting, uncertainty and publication exports."],
    ["spatial","Scientific 3D","Prioritize high-density surfaces, volumetric data and GPU picking."]
  ]]
]
const defaults={syntax:1,dim:"2",palette:"coast",data:"schema",transform:"verbs",gaps:"policy",interop:"cargo",review:"proof",next:"stats",notes:""}
const storage="viz-lang-design-v1"
let state={...defaults}
try {
  const stored=JSON.parse(localStorage.getItem(storage))
  if(stored){
    if(Number.isInteger(stored.syntax)&&syntax[stored.syntax])state.syntax=stored.syntax
    if(stored.dim==="2"||stored.dim==="3")state.dim=stored.dim
    for(const [id,,,options] of groups)if(options.some(o=>o[0]===stored[id]))state[id]=stored[id]
    if(typeof stored.notes==="string")state.notes=stored.notes
  }
}catch{}
const byId=id=>document.getElementById(id)
const tpl=(node,tag,content,className)=>{
  const el=document.createElement(tag)
  el.className=className||""
  if(content)el.textContent=content
  node.append(el)
  return el
}

function sample(index=state.syntax){
  const d=state.dim==="3"
  const fields=d?"x: f64, y: f64, z: f64":"x: f64, z: f64"
  const mark=d?"surface":"line"
  const pos=d?"x, y, ":"x, "
  const name=d?"terrain":"profile"
  const axes=d?'"East", "North", "cm"':'"East", "cm"'
  return [
`pub chart ${name}(${fields}) {
    missing reject;
    axes ${axes};
    rows
        |> mutate(cm = z * 100.0)
        |> ${mark}(${pos}cm) as "Height";
}`,
`pub chart ${name}(${fields}) {
    missing reject;
    axes ${axes};
    ${mark}(${pos}z * 100.0) as "Height";
}`,
`pub fn ${name}(rows: Table<Sample>) -> Plot {
    rows.map(|p| (${d?"p.x, p.y, ":"p.x, "}p.z * 100.0))
        .${mark}("Height")
        .axes(${axes})
}`,
`pub chart ${name}(rows: Table<Sample>) {
    plot(rows, aes(
        x = x,${d?" y = y,":""}
        ${d?"z":"y"} = z * 100.0
    )) + ${mark}("Height")
       + axes(${axes})
}`
  ][index]
}

const terrain=(x,y)=>1.15*Math.exp(-((x-.85)**2*.92+(y-.32)**2*1.45))+
  .85*Math.exp(-((x+1.14)**2*1.52+(y+.66)**2*1.04))-
  .5*Math.exp(-((x-.52)**2*2+(y+1.48)**2*1.6))
function rows(){
  const values=Array.from({length:41},(_,i)=>(i-20)/8)
  return state.dim==="3" ? values.flatMap(x=>values.map(y=>[x,y,terrain(x,y)])) : values.map(x=>[x,terrain(x,0)])
}
let runtime,plot
function setChoice(id,value){
  state[id]=value
  refresh()
  if(id==="palette")byId("syntax").scrollIntoView({block:"start"})
}
for(const [i,[name]] of syntax.entries()){
  const b=tpl(byId("syntax"),"button")
  b.dataset.index=String(i)
  tpl(b,"small",String.fromCharCode(65+i))
  tpl(b,"span",name)
  tpl(b,"span",null,"check").ariaHidden=true
  b.onclick=()=>setChoice("syntax",i)
}
for(const [id,title,desc,options] of groups){
  const row=tpl(byId("choices"),"section",null,"group")
  row.id="pick-"+id
  const heading=tpl(row,"div")
  tpl(heading,"h3",title);tpl(heading,"p",desc)
  const items=tpl(row,"div",null,"choices")
  for(const [value,name,detail] of options){
    const b=tpl(items,"button")
    b.dataset.option=value;b.dataset.group=id
    const label=tpl(b,"span",null,"label")
    tpl(label,"span",null,"check").ariaHidden=true
    tpl(label,"span",name)
    if(id==="palette"){
      const chips=tpl(b,"span",null,"chips")
      for(const pigment of palettes[value].slice(0,4))tpl(chips,"i").style.background=pigment
    }
    tpl(b,"span",detail,"description")
    b.onclick=()=>setChoice(id,value)
  }
}

function summary(){
  return [["Syntax",syntax[state.syntax][0]],...groups.map(([id,title,,opts])=>[title,opts.find(o=>o[0]===state[id])[1]])]
}
function brief(){
  return ["# My viz-lang design choices","","Build an agent-first visualization language that works alongside Rust, targets Wasm and WebGPU and supports 2D and 3D plots.","",
    ...summary().map(([key,value])=>"- **"+key+"** — "+value),"",
    "## Representative syntax"+(state.syntax>1?" (proposal)":""),
    "","```viz",sample(),"```","","## Notes","",state.notes||"No additional notes.",""].join("\n")
}
function persist(){try{localStorage.setItem(storage,JSON.stringify(state))}catch{}}
function refresh(){
  persist()
  const colors=applyPalette(state.palette)
  const d=state.dim==="3", i=state.syntax
  document.querySelectorAll("[data-index]").forEach(b=>b.setAttribute("aria-pressed",+b.dataset.index===i))
  document.querySelectorAll("[data-group]").forEach(b=>b.setAttribute("aria-pressed",state[b.dataset.group]===b.dataset.option))
  document.querySelectorAll("[data-dim]").forEach(b=>b.setAttribute("aria-pressed",b.dataset.dim===state.dim))
  byId("styleTitle").textContent=syntax[i][1]
  byId("synopsis").textContent=syntax[i][2]
  byId("tradeoff").textContent=syntax[i][3]
  byId("example").replaceChildren()
  for(const t of sample().split(/("(?:[^"]*)"|\b(?:pub|chart|fn|f64|rows|mutate|axes|as|surface|line|aes|plot|Table|Plot)\b|\|>)/g)){
    tpl(byId("example"),"span",t,/^(pub|chart|fn|f64|rows|mutate|axes|as|surface|line|aes|plot|Table|Plot|\|>)$/.test(t)?"kw":"")
  }
  byId("file").textContent=d?"terrain.viz":"profile.viz"
  byId("support").textContent=i<2?"Runs in viz-lang":"Proposed syntax"
  byId("sceneTitle").textContent=d?"Elevation model":"Cross section at y = 0"
  byId("resetCamera").hidden=!d||!plot
  byId("story").textContent=(i<2?"This code runs locally in WebAssembly. ":"The preview runs the equivalent chart block. This syntax is a proposal. ")+
    (d?"Drag to rotate the 41 × 41 model. ":"Hover over the 41 samples. ")+"The input is a mathematical surface in metres. Each version converts height to centimetres."
  byId("summary").textContent=summary().map(([k,v])=>k.padEnd(22)+v).join("\n")
  byId("notes").value=state.notes
  if(plot){
    plot.recolor(colors)
    if(plot.key!==i+":"+state.dim){
      const model=runtime.bind(sample(i<2?i:1),d?"terrain":"profile",rows())
      model.title=d?"Elevation model":"Profile"
      plot.update(model)
      plot.key=i+":"+state.dim
    }
  }
}
document.querySelectorAll("[data-dim]").forEach(b=>b.onclick=()=>setChoice("dim",b.dataset.dim))
byId("notes").oninput=e=>{state.notes=e.target.value;persist()}
byId("look").onclick=()=>byId("visual").scrollIntoView()
byId("jump").onclick=()=>byId("next").scrollIntoView()
byId("resetCamera").onclick=()=>plot?.reset()
byId("clear").onclick=()=>{
  state={...defaults,notes:state.notes}
  refresh()
  byId("feedback").textContent="Restored the recommended choices. Your notes are unchanged."
}
byId("save").onclick=()=>{
  const url=URL.createObjectURL(new Blob([brief()],{type:"text/markdown"}))
  const a=document.createElement("a")
  a.download="viz-lang-choices.md";a.href=url;a.click()
  setTimeout(()=>URL.revokeObjectURL(url),5000)
  byId("feedback").textContent="Saved viz-lang-choices.md."
}
byId("copy").onclick=async()=>{
  try{await navigator.clipboard.writeText(brief());byId("feedback").textContent="Copied your choices."}
  catch{
    const field=document.createElement("textarea")
    field.value=brief();byId("next").append(field);field.select()
    if(document.execCommand("copy")){field.remove();byId("feedback").textContent="Copied your choices."}
    else{byId("feedback").textContent="Select the brief below and copy it."}
  }
}
function plotError(error){
  byId("plotInfo").textContent=error.message
  if(error.code!=="E_WEBGPU"){console.error(error);return}
  delete byId("graph").dataset.renderer
  byId("resetCamera").hidden=true
  plot=undefined
  runtime?.destroy()
}
refresh()
try{
  runtime=await createRuntime(wasmBytes())
  plot=await createView(byId("graph"),runtime,{
    colors:palettes[state.palette],
    onError:plotError,
    onChange({renderer,points}){
      byId("plotInfo").textContent=renderer+" · "+points.toLocaleString("en-US")+" samples"
      byId("graph").dataset.renderer=renderer
    }
  })
  refresh()
}catch(e){plotError(e)}
