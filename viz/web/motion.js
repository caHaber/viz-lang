import {createRuntime,showWebGPUError} from "./engine.js"
import {createView} from "./view.js"
import {applyPalette} from "./palettes.js"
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
  let runtime,flight,rows,current=0,updating=false,playing=false,timer,closed=false

  function pause(){
    clearTimeout(timer)
    playing=false
    main.dataset.playing="false"
    play.textContent=current===rows?.length-1?"Replay":"Play"
  }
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
    pause()
    reduced.removeEventListener("change",policy)
    for(const view of views)view.destroy()
    flight?.destroy()
    runtime?.destroy()
  }
  function policy(){
    if(reduced.matches)pause()
    setText("motionPolicy",reduced.matches?
      "Reduced motion is on. Selecting a reading moves the labels immediately. Play advances one observation at a time.":
      "Playback advances one observation per second. Turn on reduced motion in your system settings for instant changes.")
  }
  function show(index,pin=true){
    const row=rows[index]
    if(!row||updating||closed)return
    const {t,height,airspeed}=row
    updating=true
    try{
      // Never carry an index from one dataset into a different clock.
      for(const view of views){
        if(!pin){view.clearSelection();continue}
        const hit=view.scene.hits.find(h=>h.series===0&&h.value[0]===t)
        if(!hit||!view.selectMark(hit.index,hit.series))throw Error("Cannot locate the matching observation")
      }
      current=index
      time.value=String(index)
      main.dataset.selected=pin?String(index):""
      el("motionBack").disabled=index===0
      el("motionNext").disabled=index===rows.length-1
      if(!playing)play.textContent=index===rows.length-1?"Replay":"Play"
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
    }finally{updating=false}
  }
  function pick(hit){
    if(updating||closed)return
    pause()
    if(!hit){show(current,false);return}
    const i=rows.findIndex(row=>row.t===hit.value[0])
    if(i===-1){failure(Error("The selection has no matching elapsed time"));return}
    show(i)
  }
  function step(index){
    pause()
    show(index)
  }
  function advance(){
    if(!playing||closed)return
    if(current===rows.length-1){pause();return}
    timer=setTimeout(()=>{show(current+1);advance()},1000)
  }
  function toggle(){
    if(closed)return
    if(playing){pause();return}
    if(current===rows.length-1)show(0)
    playing=true
    main.dataset.playing="true"
    play.textContent="Pause"
    advance()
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
    play.onclick=toggle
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
