import {linkedTime} from "./timeline.js"

export function instrumentLinks(){
  const container=document.getElementById("instrumentLinks")
  const time=document.getElementById("flightRecord")
  const summary=document.getElementById("flightRecordDetails")
  const link=document.getElementById("toInstruments")
  const base=location.protocol==="file:"||location.pathname.endsWith(".html")?"./viz-lang-Instruments.html":"/instruments"
  const notes=document.getElementById("toMotion")
  const motion=location.protocol==="file:"||location.pathname.endsWith(".html")?"./viz-lang-Motion.html":"/motion"
  const decimal=(value,digits)=>value.toLocaleString("en-US",{maximumFractionDigits:digits})
  let active
  function hide(){
    active=null
    container.hidden=true
    link.removeAttribute("href")
    notes.hidden=true
    notes.removeAttribute("href")
  }
  function select(index,fraction,inspect){
    const {flight,scene,view}=active
    active.index=index
    time.value=String(index)
    const sample=scene.sample(fraction*scene.duration)
    const [east,north,up]=sample.position
    const elapsed=decimal(sample.t,2)+" s"
    const height=decimal(up,2)+" m above origin"
    time.setAttribute("aria-valuetext",decimal(scene.timeline[index].t,2)+" s, record "+(index+1)+" of "+scene.timeline.length)
    const precision=Math.abs(scene.timeline[index].t-sample.t)>1e-9?" (interpolated)":""
    summary.textContent=elapsed+precision+" · "+(flight.which==="coastal"?
      decimal(sample.airspeed,2)+" m/s airspeed · "+decimal(sample.wind_speed,2)+" m/s wind · "+height:
      decimal(east,2)+" m E · "+decimal(north,2)+" m N · "+height)
    link.href=base+"?t="+fraction+(flight.which==="basin"?"#basin":"")
    notes.hidden=flight.which!=="coastal"
    if(!notes.hidden)notes.href=motion+"?t="+fraction
    link.textContent="Instruments · "+elapsed+" ↗"
    if(inspect){
      active.inspecting=true
      try{if(flight.annotated)view.selectMark(index);else view.inspectMark(index)}finally{active.inspecting=false}
    }
  }
  function show(doc,result,view){
    hide()
    const {sample}=doc
    const flight=sample.flight
    if(!flight||doc.changed||result.source!==sample.source||result.data!==doc.originalData||
       result.arrow||result.preview||result.hidden.size)return
    const scene=flight.scene()
    const rows=scene.timeline
    const fraction=linkedTime()??0
    const target=fraction*scene.duration
    const nearest=rows.reduce((closest,{t},i)=>Math.abs(t-target)<Math.abs(rows[closest].t-target)?i:closest,0)
    active={flight,scene,view}
    time.max=String(rows.length-1)
    container.hidden=false
    select(nearest,flight.annotated?rows[nearest].t/scene.duration:fraction,linkedTime()!=null)
  }
  function pick(hit,pinned=false){
    if(active?.flight.annotated&&!pinned)return
    if(!active||active.inspecting||!hit)return
    const {index}=hit
    const row=active.scene.timeline[index]
    if(row)select(index,row.t/active.scene.duration,false)
  }
  time.addEventListener("input",()=>{
    if(!active)return
    const index=Number(time.value)
    select(index,active.scene.timeline[index].t/active.scene.duration,true)
  })
  return {hide,show,pick}
}
