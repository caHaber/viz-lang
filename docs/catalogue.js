// The gallery and Studio both consume the compiler's resolved definitions.
// Keep the expensive catalogue query off the initial gallery render.
export function connectCatalogue(compiler){
  const $=id=>document.getElementById(id)
  const panel=$("library"),picker=$("definition"),body=$("definition-body")
  const code=$("definition-source"),info=$("definition-info")
  let entries,entry,selected=0
  const projects=[
    ["direct","pure_volume","volume","Bounded volume control"],
    ["migration","discount","pricing","Membership discount in cents"],
    ["statistics","capped_ms","latency","Latency cap in milliseconds"],
    ["atlas","ascent_height","orbits","Illustrated height in kilometres"],
  ].map(([module,name,file,label])=>({module,name,file,label}))
  const all=()=>[...entries,...projects]
  const key=d=>d.module+"::"+d.name
  async function select(value,updateUrl=false){
    const next=all().find(d=>key(d)===value)
    if(!next)return
    const token=++selected
    picker.value=key(next)
    if(next.file&&!next.linked_source){
      body.hidden=true
      info.textContent="Checking "+next.name+"…"
      try{
        const request=await fetch(new URL("./data/"+next.file+".viz",import.meta.url))
        if(!request.ok)throw Error("Example source unavailable")
        const source=await request.text()
        const check=compiler.check(source)
        const d=check.definitions[next.name]
        const closure=compiler.closure(source,next.name)
        const cases=Object.values(check.laws).reduce((sum,law)=>sum+law.cases,0)
        Object.assign(next,{...d,linked_source:closure.source,fields:compiler.fields(source,next.name),
          import:next.label+" · "+next.file+".viz",targets:["rust","wasm"],cases})
      }catch(e){if(token===selected)info.textContent=e.message;return}
      if(token!==selected)return
    }
    entry=next
    body.hidden=false
    $("definition-import").textContent=entry.import
    code.textContent=entry.linked_source
    const chart=entry.kind==="chart"
    const route=["braid","spiral","interference","surface","scatter"].includes(entry.name)?entry.name:"std_"+entry.name
    const target=chart&&document.querySelector('a[href$="#'+route+'"]')
    const open=$("definition-open")
    open.hidden=!target
    if(target)open.href=target.getAttribute("href")
    else open.removeAttribute("href")
    const metadata=$("definition-meta")
    metadata.textContent=[entry.kind,entry.targets.join(" / "),entry.fields.length+" editable fields"].join(" · ")
    const links=(id,items)=>{
      const container=$(id)
      container.replaceChildren(...items.map(dep=>{
        const button=document.createElement("button")
        button.type="button"
        button.textContent=dep.name
        button.addEventListener("click",()=>{select(key(dep),true);picker.focus({preventScroll:true})})
        return button
      }))
      container.parentElement.hidden=!items.length
    }
    links("definition-calls",entry.file?[]:entries.filter(d=>entry.calls.includes(d.name)))
    links("definition-uses",entry.file?[]:entries.filter(d=>d.calls.includes(entry.name)))
    const demos=chart?[]:Array.from(document.querySelectorAll("main a[data-example]")).filter(a=>entry.file
      ?a.dataset.kernels?.split(" ").includes(entry.name)
      :a.dataset.library?.split(" ").includes(key(entry)))
    $("definition-scenes").hidden=demos.length===0
    $("definition-routes").replaceChildren(...demos.map(demo=>{
      const route=document.createElement("a")
      route.href=demo.getAttribute("href")
      route.textContent=demo.querySelector("h2,h3").textContent+" ↗"
      return route
    }))
    $("definition-probe").hidden=chart
    if(!chart)showProbe(compiler,entry,$)
    $("definition-identity").textContent=entry.id
    $("definition-fields").textContent=entry.fields.map(f=>f.id+" · "+f.label+" ("+f.control+")").join("\n")
    info.textContent=entry.file?(entry.cases?entry.cases+" finite law cases in the project file":"Checked project function"):entries.length+" checked library definitions"
    if(updateUrl){
      const url=new URL(location.href)
      url.searchParams.set("def",picker.value)
      url.hash="library"
      history.replaceState(null,"",url)
    }
  }
  function populate(){
    if(!panel.open||entries)return
    try{
      entries=compiler.library().definitions
      const groups=new Map()
      for(const d of all()){
        if(!groups.has(d.module)){
          const group=document.createElement("optgroup")
          group.label=(d.file?"example::":"std::")+d.module
          picker.append(group)
          groups.set(d.module,group)
        }
        const option=document.createElement("option")
        option.value=key(d)
        option.textContent=key(d)
        groups.get(d.module).append(option)
      }
      const requested=new URL(location.href).searchParams.get("def")
      select(all().some(d=>key(d)===requested)?requested:"charts::spiral")
      picker.disabled=false
    }catch(e){info.textContent=e.message}
  }
  picker.onchange=()=>select(picker.value,true)
  $("definition-save").onclick=()=>{
    const a=document.createElement("a")
    a.download=entry.name+".viz"
    a.href=URL.createObjectURL(new Blob([entry.linked_source],{type:"text/plain"}))
    a.click()
    setTimeout(()=>URL.revokeObjectURL(a.href),1000)
  }
  panel.ontoggle=populate
  const openLocation=()=>{
    if(location.hash==="#library")panel.open=true
    populate()
  }
  window.addEventListener("hashchange",openLocation)
  openLocation()
}

// The compiler supplies parameter names, types and contracts. Only the
// starting examples are curated here. Edits remain entirely in this page.
const examples={
  gpu_lowering:[2,false,false,true,false],numeric_guard:[2,0,2],numeric_class:[2,0,1],
  padded_domain_endpoint:[20,2,true],cartesian_domain_endpoint:[20,20,true],spatial_domain_endpoint:[20,20,true],
  minimum_pair:[-3,7],maximum_pair:[-3,7],
  timeline_frame:[3750,1000,10],ease_linear:[0.25],ease_smoothstep:[0.25],
  sample_sd_from_norm:[6,5,false],sample_se_from_norm:[6,5,false],
  type7_interpolate:[-2,6,.25,true],axis_fraction:[3,0,8],histogram_slot:[.3,0,1,10],spatial_tick_step:[2.7,1],
  linked_density_gain:[.5,.75],linked_decile_rank:[17,5],linked_unit_disk_q10:[512,512],linked_unit_fraction:[2,8],linked_bin:[.375,8],linked_selected:[.25,.5,.75,.1,.1,.9,.9,.2,.8],
  cartesian_tick_step:[2.1,1,false],cartesian_tick_multiple:[.1,2.5],
  clamp_i64:[147,0,100],histogram_bin_i64:[100,0,100,10],
  z_score:[21,18,2],standard_error:[6,36],unit_interval:[3,0,12],
  lerp:[10,30,.25],radius:[3,4],radius3:[2,3,6],saturate:[1.2],
  braid_height:[.125,.25,.05],braid_radius:[.125,.25,.05],
  wave_turn:[.25],polar_x:[.125,2],polar_y:[.125,2],radial_wave:[.5,.25],
  spiral_phase:[.75,.25,.1],spiral_lift:[.75,.25,.1],interference_height:[.4,.25],
  gyre_u:[.4,.6,1.5],gyre_v:[.4,.6,1.5],cell_u:[.6,.75,0],cell_v:[.6,.75,0],
  flow_advance_axis:[.98,.2,.25,1],
  pearson_from_centered:[3,4,9],
  level_crossing:[-2,6,1],surface_lighting:[.7,.2,.4],
  isoline_fraction:[-3,5,1],isoline_determinant:[3,-1,3,-1,0],
  thermal_plume:[-.12,.06,.61],pure_volume:[128],discount:[1299,true],capped_ms:[1870],ascent_height:[.5]
}
function showProbe(compiler,entry,$){
  const {linked_source:source,name}=entry
  const list=$("argument-list"),result=$("definition-result")
  const form=$("definition-probe")
  list.replaceChildren()
  form.onsubmit=e=>e.preventDefault()
  const display=(text,failed=false)=>{
    result.dataset.error=String(failed)
    result.textContent=text
  }
  const error=e=>display([e.code,e.message].filter(Boolean).join(" · "),true)
  try{
    const compiled=compiler.compile(source,name,"wasm")
    if(compiled.id!==entry.id)throw Error("The function changed during compilation")
    const invoke=new WebAssembly.Instance(compiled.module).exports[name]
    const args=compiled.parameters.map(({name:label,ty},i)=>{
      const row=document.createElement("label")
      row.textContent=label+" · "+ty.toLowerCase()
      const control=document.createElement(ty==="Bool"?"select":"input")
      if(ty==="Bool")for(const value of ["false","true"])control.add(new Option(value,value))
      else{control.inputMode=ty==="I64"?"numeric":"decimal";control.autocomplete="off"}
      control.value=String(examples[name]?.[i]??(ty==="Bool"?false:1))
      control.name=label
      control.required=true
      control.oninput=()=>display("Run both to compare the edited arguments.")
      row.append(control)
      list.append(row)
      return ()=>{
        const text=control.value.trim()
        if(ty==="Bool")return text==="true"
        if(ty==="I64"){
          if(!/^[+-]?\d{1,20}$/.test(text))throw Error(label+" needs a signed integer")
          const v=BigInt(text)
          if(BigInt.asIntN(64,v)!==v)throw Error(label+" exceeds the signed 64-bit range")
          return v
        }
        const v=Number(text)
        if(!text||!Number.isFinite(v)||!/^[-+0-9.eE]+$/.test(text))throw Error(label+" needs a finite number")
        return v
      }
    })
    function run(){
      try{
        const values=args.map(get=>get())
        const json="["+values.map(value=>Object.is(value,-0)?"-0.0":String(value)).join(",")+"]"
        const interpreted=compiler.evaluate(source,name,json)
        const expected=compiled.returns==="I64"?BigInt(interpreted.result):JSON.parse(interpreted.result)
        const raw=invoke(...values)
        const actual=compiled.returns==="Bool"?Boolean(raw):raw
        if(!Object.is(expected,actual))throw Error("Results differ · interpreter "+expected+" · Wasm "+actual)
        display(String(actual)+" · interpreter and Wasm agree")
      }catch(e){error(e)}
    }
    form.onsubmit=e=>{e.preventDefault();run()}
    run()
  }catch(e){error(e)}
}
