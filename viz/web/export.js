import {createPlayback} from "./playback.js"

// The native exporter embeds the runtime and an immutable checked input.
const $out=id=>document.getElementById(id)
const colors=applyPalette("coast")
const decode64=decodeBase64Bytes
const packet=JSON.parse(new TextDecoder().decode(decode64("/*PAYLOAD*/")))
const {source,name,rows,categories,kernel,receipt}=packet
const arrow=packet.ipc&&decode64(packet.ipc)
let disconnected=false,exportClosed=false,exportRuntime,exportView,exportPlayback,timelineDirection
const exportStage=$out("stage")
function disposeExport(){
  if(exportClosed)return
  exportClosed=true
  exportPlayback?.destroy()
  $out("exportTimeline").dataset.playing="false"
  exportView?.destroy()
  exportRuntime?.destroy()
}
document.addEventListener("visibilitychange",()=>{
  if(document.hidden)exportPlayback?.pause()
})
window.addEventListener("pagehide",disposeExport)
window.addEventListener("pageshow",event=>{
  if(exportClosed&&event.persisted)location.reload()
})

function showExportTimeline(runtime,view,chart){
  if(!chart.interaction?.timeline)return
  const region=$out("exportTimeline"),range=$out("exportTimelineTime")
  const play=$out("exportTimelinePlay"),reverse=$out("exportTimelineReverse")
  const previous=$out("exportTimelinePrevious"),next=$out("exportTimelineNext")
  const status=$out("exportTimelineStatus")
  const number=new Intl.NumberFormat(undefined,{maximumSignificantDigits:10})
  const label=(index,time)=>"Observation "+(index+1)+" of "+chart.frame_times.length+
    " · "+chart.axes[0]+" "+number.format(time)
  function reflect(){
    const {index,frameCount,playing}=exportPlayback
    region.dataset.playing=String(playing)
    play.textContent=playing&&timelineDirection===1?"Pause":"Play"
    reverse.textContent=playing&&timelineDirection===-1?"Pause backward":"Play backward"
    previous.disabled=index===0
    next.disabled=index===frameCount-1
    play.disabled=!playing&&index===frameCount-1
    reverse.disabled=!playing&&index===0
  }
  function unavailable(error){
    for(const control of [play,reverse,previous,next,range])control.disabled=true
    status.textContent=error.message
  }
  try{
    exportPlayback=createPlayback(runtime,[view],{
      onState:reflect,
      onFrame({index,time,missing}){
        const description=label(index,time)+(missing[0]?" · Missing observation":"")
        range.value=String(index)
        range.setAttribute("aria-valuetext",description)
        status.textContent=description
        reflect()
      },
      onError:unavailable,
    })
  }catch(error){
    unavailable(error)
    region.hidden=false
    return
  }
  function toggle(direction){
    if(document.hidden)return
    if(exportPlayback.playing&&timelineDirection===direction)exportPlayback.pause()
    else{
      timelineDirection=direction
      if(exportPlayback.play(direction))reflect()
    }
  }
  play.onclick=()=>toggle(1)
  reverse.onclick=()=>toggle(-1)
  previous.onclick=()=>exportPlayback.seek(exportPlayback.index-1)
  next.onclick=()=>exportPlayback.seek(exportPlayback.index+1)
  range.oninput=()=>exportPlayback.seek(range.valueAsNumber)
  range.max=String(exportPlayback.frameCount-1)
  range.setAttribute("aria-valuetext",label(0,chart.frame_times[0]))
  status.textContent=label(0,chart.frame_times[0])+" · Selection clear"
  reflect()
  region.hidden=false
}

function exportSelect(mark){
  if(!exportPlayback||exportPlayback.applying)return
  if(mark)exportPlayback.seek(mark.index)
  else{
    exportPlayback.pause()
    const status=$out("exportTimelineStatus")
    status.textContent=$out("exportTimelineTime").getAttribute("aria-valuetext")+" · Selection clear"
  }
}
const showError=e=>{
  if(e.code==="E_WEBGPU"){
    disconnected=true
    disposeExport()
    $out("exportTimeline").hidden=true
    $out("save").disabled=true
    $out("camera").hidden=true
    $out("compare").hidden=true
    $out("feedback").textContent=""
    delete $out("renderer").dataset.renderer
    $out("renderer").textContent="WebGPU unavailable"
  }
  $out("plot-error").textContent=[e.code,e.message].filter(Boolean).join(" · ")
}
async function showExport(){
  const bytes=decode64("/*WASM*/")
  const runtime=await createRuntime(bytes,{receipts:receipt?[receipt]:[],
    modules:packet.gpu_module?[{id:packet.abi.kernel,bytes:decode64(packet.gpu_module)}]:[]})
  if(exportClosed){runtime.destroy();return}
  exportRuntime=runtime
  let chart
  $out("source").textContent=source
  $out("checks").textContent=JSON.stringify({receipt,abi:packet.abi,build:packet.build},null,2)
  if(kernel){$out("wgsl").hidden=false;$out("shader").textContent=kernel}
  const view=await createView(exportStage,runtime,{colors,onSelect:exportSelect,onError:showError})
  if(exportClosed){view.destroy();return}
  exportView=view
  const bind=(rt,options={})=>arrow?rt.prepareArrow(source,name,arrow,categories,options):rt.prepare(source,name,rows,categories,options)
  chart=await bind(runtime,{resident:true})
  if(exportClosed){chart.resident?.destroy();return}
  if(chart.execution.id!==packet.id)throw new Error("The bundled chart does not match its build")
  view.update(chart)
  await view.ready()
  if(disconnected||exportClosed)return
  const execution=chart.execution
  document.title=(chart.title||name)+" · viz-lang"
  $out("title").textContent=chart.title||name
  $out("renderer").textContent=view.renderer+" rendering"
  $out("renderer").dataset.renderer=view.renderer
  $out("kind").textContent=[chart.kind,execution.rows.toLocaleString("en-US")+" input rows",
    execution.groups.length?execution.groups.length+" groups":"",
    execution.dropped?execution.dropped+" dropped":""].filter(Boolean).join("  ·  ")
  for(const s of chart.series){
    const label=document.createElement("span")
    const dot=document.createElement("i")
    dot.style.background=colors[s.color]
    label.append(dot,s.name)
    $out("legend").append(label)
  }
  $out("feedback").textContent=chart.interaction?.select?
    "Tap a mark or use the arrow keys and Enter to pin it. Escape clears the pin.":
    view.scene.spatial?"Drag to rotate. Use Shift + arrows to inspect points.":"Hover, tap or use arrow keys to inspect points."
  showExportTimeline(runtime,view,chart)
  // A same-mark tap or key press may leave the pin unchanged and issue no
  // onSelect event. It still takes control of playback away from the timer.
  if(exportPlayback){
    exportStage.addEventListener("keydown",event=>{
      if(["Escape","Enter"," "].includes(event.key)&&!event.ctrlKey&&!event.metaKey&&!event.altKey)
        exportPlayback.pause()
    },true)
    exportStage.addEventListener("click",()=>exportPlayback.pause())
  }
  $out("camera").hidden=!view.scene.spatial
  $out("home").onclick=view.reset
  $out("minus").onclick=()=>view.zoom(.86)
  $out("plus").onclick=()=>view.zoom(1.16)
  $out("save").disabled=false
  $out("save").onclick=async()=>{
    try{
      const a=document.createElement("a")
      a.href=URL.createObjectURL(await view.png())
      a.download=name+".png"
      a.click()
      setTimeout(()=>URL.revokeObjectURL(a.href),5000)
    }catch(e){showError(e)}
  }
  const gpu=execution.target==="WebGPU compute"
  $out("summary").textContent=gpu?
    (execution.approximate?"WebGPU · approximate f32":"WebGPU · guarded i32"):"Wasm · reference arithmetic"
  const note=[]
  if(execution.resident)note.push("GPU layout used zero coordinate readback. Axis labels requested "+execution.transfers.metadata+" bytes.")
  if(packet.build.revision)note.push("Checked database revision "+packet.build.revision+".")
  if(execution.proved.length){
    note.push("Z3 proved the viz-lang contract for "+execution.proved.join(", ")+". The GPU checks integer ranges at runtime.")
  }
  if(execution.approximate)note.push("The shader rounds coordinates to single precision. Compare with the original f64 calculation below.")
  if(execution.reason)note.push(execution.reason.replace(/[.]$/,"")+".")
  if(!note.length)note.push("The compiler checked the column types and expressions before the chart ran.")
  $out("evidence").textContent=note.join(" ")
  $out("compare").hidden=!gpu
  $out("compare").onclick=async()=>{
    $out("compare").disabled=true
    let cpu
    try{
      cpu=await createRuntime(bytes,{compute:"wasm"})
      const reference=await bind(cpu)
      // Full readback is an explicit review request, never part of drawing.
      const observed=chart.resident?await bind(runtime):chart
      if(observed.execution.target!=="WebGPU compute")throw new Error("GPU comparison unavailable")
      const audit=observed.execution.transfers.readback
      let max=0,mismatches=0,points=0
      observed.series.forEach((s,i)=>s.points.forEach((point,j)=>{
        const expected=reference.series[i].points[j]
        if((point===null)!==(expected===null)){mismatches++;return}
        if(point){
          points++
          for(let k=0;k<3;k++)max=Math.max(max,Math.abs(point[k]-expected[k]))
        }
      }))
      $out("comparison").textContent=mismatches?mismatches+" inconsistent gaps or filters":
        !max?"All "+points+" plotted points and all omissions match Wasm exactly.":
        points+" points · Largest absolute coordinate difference "+max.toExponential(4)
      if(chart.resident)$out("comparison").textContent+=" Comparison read "+audit.toLocaleString("en-US")+" bytes."
    }catch(e){showError(e)}finally{cpu?.destroy();$out("compare").disabled=false}
  }
  $out("checks").textContent=JSON.stringify({execution,receipt,abi:packet.abi,build:packet.build},null,2)
}
showExport().catch(error=>{
  if(!exportClosed||error.code==="E_WEBGPU")showError(error)
  if(!exportClosed)disposeExport()
})
