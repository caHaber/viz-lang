import {createPlayback} from "./playback.js"

export function studioTimeline(plot){
  const by=id=>document.getElementById(id)
  const panel=by("studioTimeline"),clock=by("studioTimelineClock")
  const range=by("studioTimelineTime"),status=by("studioTimelineStatus")
  const previous=by("studioTimelinePrevious"),next=by("studioTimelineNext")
  const forward=by("studioTimelinePlay"),reverse=by("studioTimelineReverse")
  const controls=[range,previous,next,forward,reverse]
  const number=new Intl.NumberFormat(undefined,{maximumSignificantDigits:10})
  let playback,direction

  function hide(){
    playback?.destroy()
    playback=null
    panel.hidden=true
    panel.dataset.playing="false"
    delete panel.dataset.frame
    clock.textContent=status.textContent=""
  }

  function reflect(){
    const {index,frameCount,playing}=playback
    panel.dataset.frame=String(index)
    panel.dataset.playing=String(playing)
    previous.disabled=index===0
    next.disabled=index===frameCount-1
    forward.disabled=!playing&&index===frameCount-1
    reverse.disabled=!playing&&index===0
    forward.textContent=playing&&direction===1?"Pause":"Play"
    reverse.textContent=playing&&direction===-1?"Pause backward":"Play backward"
  }

  function unavailable(error){
    for(const control of controls)control.disabled=true
    status.textContent=error.message
  }

  function show(runtime,view){
    hide()
    const chart=view?.model
    if(!chart?.interaction?.timeline)return
    const text=(index,time)=>"Observation "+(index+1)+" of "+chart.frame_times.length+
      " · "+chart.axes[0]+" "+number.format(time)
    panel.hidden=false
    try{
      playback=createPlayback(runtime,[view],{
        onFrame({index,time,missing}){
          const label=text(index,time)+(missing[0]?" · Missing observation":"")
          range.value=String(index)
          range.setAttribute("aria-valuetext",label)
          status.textContent=label
          reflect()
        },
        onState:reflect,
        onError:unavailable,
      })
    }catch(error){unavailable(error);return}
    direction=1
    range.max=String(playback.frameCount-1)
    range.value="0"
    range.disabled=false
    const first=text(0,chart.frame_times[0])
    range.setAttribute("aria-valuetext",first)
    status.textContent=first+" · Selection clear"
    clock.textContent=number.format(playback.periodMs)+" ms per observation"
    reflect()
    const selected=view.selectedMark
    if(selected?.series===0)playback.seek(selected.index)
  }

  function pick(mark){
    if(!playback||playback.applying)return
    if(mark)playback.seek(mark.index)
    else{
      playback.pause()
      status.textContent=range.getAttribute("aria-valuetext")+" · Selection clear"
    }
  }

  function toggle(nextDirection){
    if(!playback||document.hidden)return
    if(playback.playing&&direction===nextDirection)playback.pause()
    else{
      direction=nextDirection
      // onState only reports playing changes, even when direction changes.
      if(playback.play(direction))reflect()
    }
  }
  forward.onclick=()=>toggle(1)
  reverse.onclick=()=>toggle(-1)
  previous.onclick=()=>playback?.seek(playback.index-1)
  next.onclick=()=>playback?.seek(playback.index+1)
  range.oninput=()=>playback?.seek(range.valueAsNumber)
  document.addEventListener("visibilitychange",()=>{
    if(document.hidden)playback?.pause()
  })
  window.addEventListener("pagehide",()=>playback?.pause())
  // Same-mark activation does not emit onSelect but still interrupts playback.
  plot.addEventListener("keydown",event=>{
    if(["Enter"," ","Escape"].includes(event.key)&&!event.ctrlKey&&!event.metaKey&&!event.altKey)
      playback?.pause()
  },true)
  plot.addEventListener("click",()=>playback?.pause())
  return {hide,show,pick}
}
