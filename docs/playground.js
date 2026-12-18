// The playground checks, runs and compiles with the bundled Wasm compiler.
// It never draws: charts render only through WebGPU in the examples.
const $=id=>document.getElementById(id)
const programs=JSON.parse($("programs").textContent)
const byId=new Map(programs.map(program=>[program.id,program]))
let runtime,report,scalar,current,chosen

for(const program of programs){
  const option=document.createElement("option")
  option.value=program.id
  option.textContent=program.label
  $("program").append(option)
}

function message(error){
  const where=error.location?" at line "+error.location[0]+", column "+error.location[1]:""
  const definition=error.definition?" in "+error.definition:""
  return [error.code,error.message+definition+where,error.hint].filter(Boolean).join(" · ")
}
function status(text,failed=false){
  $("status").textContent=text
  $("status").dataset.error=failed
}

// One JSON value per parameter, so a new definition starts with valid input.
const blank={F64:"0.0",I64:"0",Bool:"false",String:'""'}
function template(definition){
  return "["+definition.parameters.map(p=>blank[p.ty]??"null").join(", ")+"]"
}

function load(id,push){
  current=byId.get(id)??programs[0]
  $("program").value=current.id
  $("source").value=current.source
  $("file-name").textContent=current.file
  $("rows").value=current.data??""
  // A program from the tutorial or the Learn page links back to its section.
  const section=current.step?["./tutorial.html#"+current.step,"Tutorial step"]:
    current.learn?["./learn.html#"+current.learn,"Learn section"]:null
  $("tutorial-link").hidden=!section
  if(section)[$("tutorial-link").href,$("tutorial-link").textContent]=section
  const url=new URL(location.href)
  url.searchParams.set("program",current.id)
  if(push&&url.href!==location.href)history.replaceState(null,"",url)
  chosen=undefined
  if(runtime)check(current.select)
}

function check(select){
  if(!runtime)return
  const previous=select??$("definition").value
  // Results and the saved module belong to the source that produced them.
  $("result-panel").hidden=$("compile-panel").hidden=true
  scalar=undefined
  $("save").disabled=true
  try{
    const start=performance.now()
    report=runtime.compiler.check($("source").value)
    const ms=performance.now()-start
    const definitions=Object.entries(report.definitions)
    const laws=Object.entries(report.laws??{}).map(([name,law])=>name+" ("+law.cases+" cases)")
    status("Checked "+definitions.length+" definition"+(definitions.length===1?"":"s")+
      (laws.length?" and law "+laws.join(", "):"")+" in "+ms.toFixed(1)+" ms")
    $("definitions").replaceChildren(...definitions.map(([name,d])=>{
      const item=document.createElement("li")
      const kind=document.createElement("span")
      kind.textContent=d.kind+" "
      item.append(kind,name+" "+d.signature)
      return item
    }))
    const runnable=definitions.filter(([,d])=>d.kind!=="law")
    $("definition").replaceChildren(...runnable.map(([name,d])=>new Option(d.kind+" "+name,name)))
    if(runnable.some(([name])=>name===previous))$("definition").value=previous
    $("checked").hidden=$("run-form").hidden=!runnable.length
    $("run").disabled=$("compile").disabled=!runnable.length
    choose(select!==undefined)
  }catch(error){
    report=undefined
    status(message(error),true)
    $("checked").hidden=$("run-form").hidden=true
    $("run").disabled=$("compile").disabled=true
  }
}

// Keep typed arguments across checks of the same definition.
function choose(fresh){
  const name=$("definition").value,definition=report?.definitions[name]
  if(!definition)return
  const chart=definition.kind==="chart"
  $("rows-label").hidden=!chart
  $("arguments-label").hidden=chart
  if(!chart&&(fresh||name!==chosen))
    $("arguments").value=fresh&&name===current.select&&current.args?current.args:template(definition)
  chosen=name
}

// JSON.parse rounds integers past 2^53, so an i64 argument is read from its
// own text. Arguments are scalars, one top-level token each.
function argumentTokens(text){
  const tokens=[]
  let depth=0
  for(const [token] of text.matchAll(/"(?:[^"\\]|\\.)*"|[-+.\w]+|[[\]{}]/g)){
    if(token==="["||token==="{")depth++
    else if(token==="]"||token==="}")depth--
    else if(depth===1)tokens.push(token)
  }
  return tokens
}

function scalarArgument(value,token,type){
  if(type==="I64")return BigInt(token)
  if(type==="Bool")return value?1:0
  return value
}

// The interpreter prints its result as JSON text, so the WebAssembly line uses
// the same form: true for a nonzero bool, -0.0 kept, and exponents outside
// 1e-5 to 1e16.
function resultText(value,type){
  if(type==="Bool")return String(value!==0)
  if(type!=="F64")return String(value)
  if(!Number.isFinite(value))return "null"
  if(value===0)return Object.is(value,-0)?"-0.0":"0.0"
  const size=Math.abs(value)
  if(size<1e-5||size>=1e16)return value.toExponential()
  const text=String(value)
  return text.includes(".")?text:text+".0"
}

async function run(){
  const name=$("definition").value,definition=report?.definitions[name]
  if(!definition)return
  const source=$("source").value
  $("result-panel").hidden=false
  $("series").hidden=$("stages").hidden=true
  try{
    if(definition.kind==="chart"){
      const rows=JSON.parse($("rows").value||"[]")
      showChart(await prepareChart(source,name,rows))
      return
    }
    const args=$("arguments").value
    const value=runtime.compiler.evaluate(source,name,args).result
    let line="Interpreter  "+value
    try{
      const {module}=runtime.compiler.compile(source,name,"wasm")
      const parsed=JSON.parse(args),tokens=argumentTokens(args)
      const typed=definition.parameters.map((p,i)=>scalarArgument(parsed[i],tokens[i],p.ty))
      try{line+="\nWebAssembly  "+resultText(new WebAssembly.Instance(module).exports[name](...typed),definition.returns)}
      catch{line+="\nWebAssembly  trapped"}
    }catch{}
    $("result").textContent=line
    status(name+" returned "+value)
  }catch(error){
    $("result").textContent=error instanceof SyntaxError?"The input is not valid JSON: "+error.message:message(error)
    status("Run failed",true)
  }
}

// The playground runs no device. A chart whose performance contract or link
// block needs one is refused on the Wasm path with E_PERFORMANCE, so it is
// shown as the compiler's bounded CPU reference, labelled as such.
async function prepareChart(source,name,rows){
  try{return await runtime.prepare(source,name,rows)}
  catch(error){
    if(error.code!=="E_PERFORMANCE")throw error
    const {chart,...reference}=runtime.referenceSample(source,name,rows)
    if(reference.purpose!=="reference_inspection"||reference.device_plan_executed!==false)throw error
    return {...chart,execution:{name,rows:reference.rows,target:"Wasm CPU reference",precision:reference.precision,
      note:["Needs WebGPU.","No device plan ran."]}}
  }
}

function showChart(prepared){
  const series=prepared.series??[]
  // A null point is a break in the line, such as a missing reading.
  const lines=series.map(s=>{
    const plotted=s.points.filter(Boolean).length,gaps=s.points.length-plotted
    return s.name+"  "+plotted+" point"+(plotted===1?"":"s")+(gaps?", "+gaps+" gap"+(gaps===1?"":"s"):"")
  })
  const execution=prepared.execution??{}
  $("result").textContent=[
    "Chart        "+(prepared.title??execution.name),
    "Input rows   "+(execution.rows??"?"),
    // The reference inspection does not report dropped rows.
    ...execution.dropped===undefined?[]:["Dropped      "+execution.dropped],
    "Target       "+execution.target+" · "+execution.precision,
    ...lines.map(line=>"Series       "+line),
    // Note lines stay short enough for the result pane on a 390 px phone.
    ...(execution.note??[]).map((line,i)=>(i?"             ":"Note         ")+line),
  ].join("\n")
  const axes=prepared.axes??[]
  const tables=series.map(s=>{
    const table=document.createElement("table")
    const caption=table.createCaption()
    caption.textContent=s.name
    const head=table.createTHead().insertRow()
    // Every point carries three channels. An unlabelled channel that is zero
    // throughout, such as the third one of a line, holds no data.
    const width=s.points.find(Boolean)?.length??2
    const shown=[...Array(width).keys()].filter(i=>i<2||axes[i]||s.points.some(point=>point&&point[i]!==0))
    for(const i of shown){
      const th=document.createElement("th")
      th.scope="col"
      th.textContent=axes[i]||(prepared.kind==="interval"&&i===2?"±":["x","y","z"][i]??"channel "+(i+1))
      head.append(th)
    }
    const body=table.createTBody()
    for(const point of s.points.slice(0,50)){
      const row=body.insertRow()
      if(!point){
        const cell=row.insertCell()
        cell.colSpan=shown.length
        cell.textContent="gap"
        continue
      }
      for(const i of shown){
        const value=point[i],category=i===0&&prepared.categories?.[value]
        row.insertCell().textContent=category||(typeof value==="number"?String(+value.toPrecision(6)):String(value))
      }
    }
    const wrap=document.createElement("div")
    wrap.className="table-wrap"
    wrap.tabIndex=0
    wrap.append(table)
    return wrap
  })
  $("series").replaceChildren(...tables)
  $("series").hidden=!tables.length
  $("stages").replaceChildren(...(execution.stages??[]).map(stage=>{
    const item=document.createElement("li")
    item.textContent=stage.operation+" · "+stage.backend+" · "+stage.precision
    return item
  }))
  $("stages").hidden=!execution.stages?.length
  status("Computed "+series.length+" series on the WebAssembly reference path")
}

function compile(){
  const name=$("definition").value,definition=report?.definitions[name]
  if(!definition)return
  const source=$("source").value
  $("compile-panel").hidden=false
  const parts=[]
  scalar=undefined
  $("save").disabled=true
  $("shader").hidden=true
  if(definition.kind!=="chart"){
    try{
      scalar=runtime.compiler.compile(source,name,"wasm").bytes
      parts.push(scalar.length+" B scalar WebAssembly")
      $("save").disabled=false
    }catch(error){parts.push("WebAssembly: "+message(error))}
  }
  if(definition.kind!=="fn"){
    try{
      const gpu=runtime.compiler.compile(source,name,"webgpu")
      $("shader").textContent=gpu.wgsl
      $("shader").hidden=false
      parts.push(gpu.bytes.length+" B WebGPU module with "+gpu.wgsl.split("\n").length+" lines of WGSL")
    }catch(error){parts.push("WebGPU: "+message(error))}
  }else parts.push("WebGPU modules are generated for kernels and charts")
  $("stats").textContent=parts.join(" · ")
}

$("program").onchange=()=>load($("program").value,true)
$("check").onclick=()=>check()
$("run").onclick=run
$("compile").onclick=compile
$("definition").onchange=()=>choose(false)
$("run-form").onsubmit=event=>{event.preventDefault();run()}
$("source").addEventListener("keydown",event=>{
  if(event.key==="Enter"&&(event.ctrlKey||event.metaKey)){
    event.preventDefault()
    check()
  }
})
$("save").onclick=()=>{
  if(!scalar)return
  const a=document.createElement("a")
  a.href=URL.createObjectURL(new Blob([scalar],{type:"application/wasm"}))
  a.download=$("definition").value+".wasm"
  a.click()
  setTimeout(()=>URL.revokeObjectURL(a.href),500)
}

load(new URLSearchParams(location.search).get("program"))
import("./engine.js")
  .then(({createRuntime})=>createRuntime(undefined,{compute:"wasm"}))
  .then(instance=>{runtime=instance;check(current.select)})
  .catch(error=>status("The compiler could not load: "+error.message,true))
