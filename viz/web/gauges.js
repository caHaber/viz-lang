import {createRuntime,showWebGPUError} from "./engine.js"
import {createView} from "./view.js"
import {applyPalette} from "./palettes.js"

async function gaugeStudy(){
  const source=/*GAUGES_SOURCE*/""
  const original=/*GAUGES_DATA*/null
  const el=id=>document.getElementById(id)
  const main=el("gaugesStudy"),controls=el("gaugesControls"),clock=el("gaugesAt")
  const start=el("gaugesStart"),end=el("gaugesEnd"),notice=el("gaugesError")
  const times=el("gaugesTimes"),apply=el("gaugesApply")
  const invalidTimes="Choose two increasing times from 06:30 to 08:00. The previous comparison is still displayed."
  const sides=["left","right"]
  const curves=sides.map((side,index)=>{
    const {chart,rows}=original[side]
    return {chart,side,rows,name:index?"Inner lagoon":"North Jetty",view:null,
      slots:new Map(rows.map(([t],index)=>[t,index])),plot:el(chart+"Plot"),budget:el(chart+"Budget")}
  })
  const colors=applyPalette("coast")
  const time=value=>{
    const absolute=390+value
    const two=n=>String(n).padStart(2,"0")
    return two(Math.floor(absolute/60))+":"+two(absolute%60)
  }
  const minutes=input=>input.valueAsNumber/60000-390
  const reportValue=(number,unit)=>number+" "+unit
  const clockText=minute=>time(minute)+" · minute "+minute
  const set=(id,value)=>{el(id).textContent=value}
  const file=location.protocol==="file:"
  if(file||location.pathname.endsWith(".html")){
    el("gaugesWindow").href="./viz-lang-Studio.html#tide_window"
    el("gaugesDay").href="./viz-lang-Studio.html#tide_watch"
  }
  if(file){
    el("gaugesGallery").href="./viz-lang-Studio.html"
    el("gaugesGallery").textContent="Studio"
  }else if(location.pathname.endsWith(".html"))el("gaugesGallery").href="./examples.html"
  let runtime,latest,closed=false,updating=false,revision=0
  let at=Number(clock.value),completion=Promise.resolve()

  function dispose(){
    if(closed)return
    closed=true
    revision++
    main.dataset.ready="false"
    main.setAttribute("aria-busy","false")
    controls.disabled=true
    for(const item of curves)item.view?.destroy()
    runtime?.destroy()
  }
  function failure(error){
    if(closed)return
    dispose()
    if(error.code==="E_WEBGPU"){
      main.dataset.unavailable=""
      for(const {plot} of curves)
        if(!plot.querySelector("[data-webgpu-error]"))showWebGPUError(plot,error)
      el("gaugesStatus").hidden=true
    }else{
      set("gaugesStatus",error.message)
      el("gaugesStatus").hidden=false
    }
  }
  window.addEventListener("pagehide",e=>{if(!e.persisted)dispose()})
  function message(text){
    notice.hidden=!text
    notice.textContent=text
  }

  // The selected interval is a presentation edit, submitted with the same
  // hashes as Studio. Preserve the original data and unmodified definitions.
  function guidedSource(interval){
    let edited=source
    for(const {chart} of curves){
      const fields=runtime.compiler.fields(edited,chart)
      const changes=[]
      for(const [index,property] of ["start","end"].entries()){
        const id="interaction/guide/0/"+property
        const field=fields.find(f=>f.id===id)
        if(!field)throw Error("Missing editable interval for "+chart)
        if(field.value!==interval[index])changes.push({id,hash:field.hash,value:interval[index]})
      }
      if(changes.length)edited=runtime.compiler.preview(edited,chart,changes).source
    }
    return edited
  }
  function share(){
    const url=new URL(location.href)
    for(const [param,value] of Object.entries({from:latest.request.interval[0],to:latest.request.interval[1],
      jetty:latest.request.left.budget,lagoon:latest.request.right.budget,minute:at})){
      url.searchParams.set(param,String(value))
    }
    el("gaugesReplay").href=url.href
    if(!file&&location.href!==url.href)history.replaceState(history.state,"",url)
  }
  function select(minute){
    if(closed||!latest||updating)return
    updating=true
    try{
      at=minute
      if(at!==null)clock.value=String(at)
      clock.setAttribute("aria-valuetext",at===null?"Selection cleared":clockText(at))
      set("gaugesClock",at===null?"—":time(at))
      main.dataset.minute=at===null?"":String(at)
      el("gaugesBack").disabled=Number(clock.value)===0
      el("gaugesNext").disabled=Number(clock.value)===90
      for(const {chart,view,slots,rows,visible,name} of curves){
        const ordinal=slots.get(at),plotted=visible.get(at)
        const value=rows[ordinal]?.[1]
        let label
        if(value==null||plotted===undefined){
          view.clearSelection()
          if(at===null)label="Select a minute"
          else if(ordinal===undefined)label="No scheduled sample"
          else if(value===null)label="Gauge offline"
          else label=value.toFixed(3)+" m · omitted from plot"
        }else{
          if(!view.selectMark(plotted,0))throw Error("Missing retained observation at "+time(at))
          label=value.toFixed(3)+" m · on plot"
        }
        set(chart+"Reading",name+" · "+label)
      }
      share()
    }catch(error){failure(error)}
    finally{updating=false}
  }
  function pick(mark){
    if(!updating&&latest)select(mark?mark.value[0]:null)
  }
  function report(result,overview){
    const [a,b]=result.interval
    set("gaugesShared",result.shared_observed_duration)
    set("gaugesElapsed","of "+reportValue(result.shared_elapsed_duration,"min"))
    set("gaugesRange",time(a)+"–"+time(b)+" · local time")
    const edges=[]
    for(const {side,chart,rows,name} of curves){
      const info=result[side],full=overview[side]
      const shown=full.display.filter(point=>point.value!==null).length
      set(chart+"Support",info.observed_duration+" min covered · "+info.observed_samples+
        " readings · "+info.gap_slots+(info.gap_slots===1?" missing slot":" missing slots"))
      set(chart+"Display",shown+" of "+full.observed_samples+" readings visible across the full record")
      for(const [lo,hi] of info.supporting_edges)
        edges.push(name+" "+time(rows[lo][0])+"–"+time(rows[hi][0]))
    }
    set("gaugesEdges",edges.length?"Boundary coverage comes from these observed pairs. "+edges.join(" · "):
      "No observed pair was cut by an interval boundary.")
    const duration=result.shared_observed_duration
    set("gaugesExplanation",duration===0?"No stretch inside the shaded window has continuous readings from both gauges.":
      "Inside the shaded window the records overlap for "+duration+(duration===1?" minute.":" minutes.")+
      " Change either plot limit to see how many readings can be omitted without changing that duration.")
    el("gaugesRuns").hidden=!overview.shared_runs.length
    const intervals=el("gaugesIntervals")
    // These jumps always refer to the complete schedules. Keep focus on the
    // same control across range and budget edits.
    if(!intervals.childElementCount)for(const [from,to] of overview.shared_runs){
      const jump=document.createElement("button")
      jump.type="button"
      jump.dataset.range=from+","+to
      jump.textContent=time(from)+"–"+time(to)+" · "+(to-from)+" min"
      jump.onclick=()=>{
        setRange(from,to)
        at=from
        redraw()
      }
      intervals.append(jump)
    }
    for(const jump of intervals.children)
      jump.setAttribute("aria-pressed",String(jump.dataset.range===result.interval.join(",")))
    for(const button of controls.querySelectorAll("[data-window]"))
      button.setAttribute("aria-pressed",String(button.dataset.window===result.interval.join(",")))
    set("gaugesCode",latest.source)
  }

  const typed=()=>[minutes(start),minutes(end)]
  const validInterval=interval=>interval.every(Number.isInteger)&&interval[0]>=0&&
    interval[1]<=90&&interval[0]<interval[1]
  function redraw(){
    return applyInterval(typed(),start.validity.valid&&end.validity.valid)
  }
  // Typed times are a pending edit until Apply or Enter submits them. A time
  // field reports a change after each segment, so committing on change would
  // replace the comparison with a half-typed window.
  function review(){
    const interval=typed()
    const valid=start.validity.valid&&end.validity.valid&&validInterval(interval)
    if(!valid)message(invalidTimes)
    else if(notice.textContent===invalidTimes)message("")
    apply.disabled=!valid||!!latest&&interval.every((value,i)=>value===latest.request.interval[i])
  }
  function onGuideBrush({range,endpoint,label}){
    if(!latest||label!=="Interval"||(endpoint!=="start"&&endpoint!=="end")||
       !Array.isArray(range)||range.length!==2)return false
    const other=endpoint==="start"?1:0
    if(range[other]!==latest.request.interval[other])return false
    return applyInterval(range)
  }
  function applyInterval(interval,valid=true,syncTimes=true){
    if(closed)return false
    if(!valid||!validInterval(interval)){
      message(invalidTimes)
      return false
    }
    const request={interval:[...interval]}
    for(const item of curves)request[item.side]={...original[item.side],budget:Number(item.budget.value)}
    let program,answer,overview,models
    try{
      program=guidedSource(request.interval)
      answer=runtime.alignTime(program,request)
      // Keep the two axes fixed for comparison. Only the overview is sampled
      // for display. The window measurement always uses original slots.
      overview=runtime.alignTime(program,{left:request.left,right:request.right})
      models=curves.map(({side,chart,rows})=>{
        const display=overview[side].display
        const selected=display.map(({ordinal,time,value})=>{
          const row=rows[ordinal]
          if(row[0]!==time||row[1]!==value)throw Error("The display differs from the source reading")
          return row
        })
        return {...runtime.bind(program,chart,selected),domains:[[0,90],[1.7,2.6]]}
      })
    }catch(error){
      if(!latest||error.code==="E_WEBGPU")failure(error)
      else message(error.message+" The previous comparison is still displayed.")
      return false
    }
    const serial=++revision
    const active=document.activeElement
    const focus=active?.dataset.guideBrush
    const focusedPlot=focus&&curves.find(({plot})=>plot.contains(active))?.plot
    message("")
    main.dataset.ready="false"
    main.setAttribute("aria-busy","true")
    updating=true
    try{
      // Commit both checked models and their source in the callback's stack.
      for(const [i,item] of curves.entries()){
        item.visible=new Map(overview[item.side].display.map((p,j)=>[p.time,j]))
        item.view.update(models[i])
      }
      latest={source:program,request,result:answer}
      if(syncTimes)setRange(...request.interval)
      review()
      report(answer,overview)
    }catch(error){
      failure(error)
      return false
    }finally{updating=false}
    select(at)
    completion=Promise.all(curves.map(({view})=>view.ready())).then(()=>{
      if(closed||revision!==serial)return
      el("gaugesStatus").hidden=true
      main.dataset.ready="true"
      main.setAttribute("aria-busy","false")
      controls.disabled=false
      if(focusedPlot&&document.activeElement===document.body)
        focusedPlot.querySelector(`[data-guide-brush="${focus}"]`)?.focus({preventScroll:true})
    }).catch(error=>{
      if(serial===revision)failure(error)
    })
    return !closed
  }
  function setRange(a,b){
    start.value=time(a)
    end.value=time(b)
  }
  function restore(){
    const url=new URL(location.href),q=url.searchParams
    const read=(key,initial)=>{
      if(!q.has(key))return initial
      if(q.getAll(key).length!==1||!/^(0|[1-9]\d?)$/.test(q.get(key)))return NaN
      return Number(q.get(key))
    }
    const a=read("from",20),b=read("to",60)
    const minute=q.get("minute")==="null"&&q.getAll("minute").length===1?null:read("minute",20)
    const limits=curves.map(c=>read(c.chart,original[c.side].budget))
    if(a>=0&&a<b&&b<=90&&(minute===null||minute>=0&&minute<=90)&&
      curves.every((c,i)=>Array.from(c.budget.options).some(option=>Number(option.value)===limits[i]))){
      setRange(a,b)
      curves.forEach((c,i)=>{c.budget.value=String(limits[i])})
      at=minute
      return true
    }
    return false
  }
  function save(name,text,type){
    const link=document.createElement("a")
    link.download=name
    link.href=URL.createObjectURL(new Blob([text],{type}))
    link.click()
    setTimeout(()=>URL.revokeObjectURL(link.href),1000)
  }
  try{
    runtime=await createRuntime(wasmBytes(),{compute:"wasm"})
    if(closed){runtime.destroy();return}
    for(const [i,item] of curves.entries()){
      const tone=colors.slice()
      if(i===1)tone[0]="#00695e"
      const view=await createView(item.plot,runtime,{colors:tone,onSelect:pick,onGuideBrush,onError:failure})
      if(closed){view.destroy();return}
      item.view=view
      // A plot limit redraws the displayed window and keeps any typed times pending.
      item.budget.onchange=()=>latest&&applyInterval(latest.request.interval,true,false)
    }
    start.oninput=end.oninput=start.onchange=end.onchange=review
    times.onsubmit=event=>{
      event.preventDefault()
      redraw()
    }
    for(const button of controls.querySelectorAll("[data-window]"))button.onclick=()=>{
      setRange(...button.dataset.window.split(",").map(Number))
      redraw()
    }
    clock.oninput=()=>select(clock.valueAsNumber)
    el("gaugesBack").onclick=()=>select(clock.valueAsNumber-1)
    el("gaugesNext").onclick=()=>select(clock.valueAsNumber+1)
    el("gaugesSource").onclick=()=>save("gauges.viz",latest.source,"text/plain")
    el("gaugesData").onclick=()=>save("gauges.json",JSON.stringify(latest.request,null,2)+"\n","application/json")
    el("gaugesReport").onclick=()=>save("coverage.json",JSON.stringify(latest.result,null,2)+"\n","application/json")
    const restored=restore()
    if(redraw())await completion
    if(!closed&&!restored)message("This link contains an invalid comparison. The original interval is shown.")
  }catch(error){failure(error)}
}
gaugeStudy()
