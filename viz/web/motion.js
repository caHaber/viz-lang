import {createRuntime,showWebGPUError} from "./engine.js"
import {createView} from "./view.js"
import {applyPalette} from "./palettes.js"
import {createPlayback} from "./playback.js"
import {linkedTime} from "./timeline.js"
import {publicFlightScenes,flightObservations} from "./instruments-scene.js"

// This page hosts two independent, checked WebGPU views. The durable key
// is elapsed seconds, even when the two marks have different screen positions.
async function motionStudy(){
  const el=id=>document.getElementById(id)
  const main=el("motionStudy"),status=el("motionStatus"),play=el("motionPlay"),time=el("motionTime")
  const views=[],reduced=matchMedia("(prefers-reduced-motion: reduce)")
  const source=/*MOTION_SOURCE*/""
  const colors=applyPalette("coast")
  const file=location.protocol==="file:"||location.pathname.endsWith(".html")
  const studio=file?"./viz-lang-Studio.html":"/studio"
  const instruments=file?"./viz-lang-Instruments.html":"/instruments"
  const format=new Intl.NumberFormat("en-US",{maximumFractionDigits:2,minimumFractionDigits:2})
  const setText=(id,value)=>{el(id).textContent=value}
  let runtime,flight,rows,playback,current=0,updating=false,closed=false,direction=1
  const reverse=el("motionReverse")

  function playing(active){
    main.dataset.playing=String(active)
    play.textContent=active?"Pause":(direction===1?current===rows?.length-1:!current)?"Replay":"Play"
  }
  function pause(){playback?.pause()}
  function failure(error){
    if(closed)return
    dispose()
    if(error.code==="E_WEBGPU"){
      for(const id of ["heightPlot","airspeedPlot"]){
        if(!el(id).querySelector("[data-webgpu-error]"))showWebGPUError(el(id))
      }
    }
    status.hidden=false
    status.textContent=error.message
    main.dataset.ready="false"
    for(const control of main.querySelectorAll("button,input"))control.disabled=true
  }
  function dispose(){
    if(closed)return
    closed=true
    playback?.destroy()
    playing(false)
    reduced.removeEventListener("change",policy)
    for(const view of views)view.destroy()
    flight?.destroy()
    runtime?.destroy()
  }
  function policy(){
    if(reduced.matches)pause()
    setText("motionPolicy",reduced.matches?
      "Reduced motion is on. Selecting a reading moves the labels immediately. Play still follows the checked observation clock.":
      "Both charts share a checked playback clock. Each observation lasts "+playback.periodMs.toLocaleString("en-US")+" ms. Choose Reverse to step through the log from later to earlier.")
  }
  function present({index,time:observed}){
    if(closed)return
    const {t,height,airspeed}=rows[index]
    if(t!==observed)throw Error("The observed time differs from the checked flight clock")
    current=index
    time.value=String(index)
    main.dataset.selected=String(index)
    el("motionBack").disabled=index===0
    el("motionNext").disabled=index===rows.length-1
    if(!playback.playing)playing(false)
    const ordinal=(index+1)+" / "+rows.length
    setText("motionOrdinal",ordinal)
    setText("motionElapsed",t+" s")
    setText("motionHeight",format.format(height))
    setText("motionAirspeed",format.format(airspeed))
    time.setAttribute("aria-valuetext",ordinal+", "+t+" seconds, "+format.format(height)+" metres, "+format.format(airspeed)+" metres per second")
    const query="?t="+(t/flight.duration)
    el("heightStudio").href=studio+query+"#coastal_height"
    el("airspeedStudio").href=studio+query+"#coastal_airspeed"
    el("motionInstruments").href=instruments+query
    el("motionInstruments").textContent="Instruments at "+t+" s ↗"
    el("motionLink").href=query
  }
  function pick(hit){
    if(closed||updating||!playback||playback.applying)return
    pause()
    if(hit){
      if(rows[hit.index]?.t!==hit.value[0])return failure(Error("The selection has no matching elapsed time"))
      return step(hit.index)
    }
    updating=true
    try{
      for(const view of views)view.clearSelection()
      main.dataset.selected=""
    }finally{updating=false}
  }
  function step(index){playback.seek(index)}
  function toggle(){
    if(closed||!playback)return
    if(playback.playing){pause();return}
    if(direction===1&&current===rows.length-1)step(0)
    if(direction===-1&&current===0)step(rows.length-1)
    playback.play(direction)
  }
  addEventListener("pagehide",e=>{if(e.persisted)pause();else dispose()})
  document.addEventListener("visibilitychange",()=>{if(document.hidden)pause()})
  try{
    setText("motionCode",source)
    runtime=await createRuntime(wasmBytes(),{compute:"wasm"})
    if(closed){runtime.destroy();return}
    flight=runtime.flightScene(publicFlightScenes().coastal)
    rows=flightObservations(flight)
    const peak=(field,sign=1)=>rows.reduce((best,row,i)=>sign*(row[field]-rows[best][field])>0?i:best,0)
    const highest=peak("height"),lowest=peak("height",-1),fastest=peak("airspeed")
    for(const [field,anchors] of [["height",[highest,lowest]],["airspeed",[fastest]]]){
      const data=rows.map(row=>[row.t,row[field]])
      const chart=runtime.bind(source,"coastal_"+field,data)
      const {animation,callouts}=chart.interaction
      // Catch shifted annotations if the synthetic source is revised.
      const fixed=callouts.filter(c=>c.anchor.kind==="mark").map(c=>c.anchor.index)
      if(anchors.length!==fixed.length||anchors.some((index,i)=>index!==fixed[i]))
        throw Error("The checked annotation does not match the flight record")
      runtime.selectionEase(animation.easing,0)
      const view=await createView(el(field+"Plot"),runtime,{colors,onSelect:pick,onError:failure})
      if(closed){view.destroy();return}
      views.push(view)
      view.update(chart)
    }
    setText("motionFinding","The highest observation is at "+rows[highest].t+" s. Peak airspeed follows "+
      (rows[fastest].t-rows[highest].t)+" seconds later.")
    const {source:credit,license}=JSON.parse(flight.raw).provenance
    setText("motionSource",credit+" "+license+". Height is measured above a fictional local origin in an east, north, up frame.")
    el("toHighest").onclick=()=>step(highest)
    el("toLowest").onclick=()=>step(lowest)
    el("toFastest").onclick=()=>step(fastest)
    el("motionBack").onclick=()=>step(current-1)
    el("motionNext").onclick=()=>step(current+1)
    time.max=String(rows.length-1)
    time.oninput=()=>step(Number(time.value))
    playback=createPlayback(runtime,views,{onFrame:present,onState:playing,onError:failure})
    play.onclick=toggle
    reverse.onclick=()=>{
      direction=-direction
      reverse.setAttribute("aria-pressed",String(direction===-1))
      if(playback.playing)playback.play(direction)
      playing(playback.playing)
    }
    reduced.addEventListener("change",policy)
    policy()
    const target=(linkedTime()??0.5)*flight.duration
    const initial=rows.reduce((best,{t},i)=>Math.abs(t-target)<Math.abs(rows[best].t-target)?i:best,0)
    step(initial)
    status.hidden=true
    main.dataset.ready="true"
  }catch(error){failure(error)}
}
motionStudy()
