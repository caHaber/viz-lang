import {createRuntime,showWebGPUError} from "./engine.js"
import {applyPalette} from "./palettes.js"
import {createView} from "./view.js"

const signalInput=/*SIGNAL_INPUT*/null
const signalDefaults=/*SIGNAL_REQUEST*/null

;(async()=>{
  const el=id=>document.getElementById("signal"+id)
  const study=el("Study"),lagControl=el("Lag"),pairControl=el("Pair")
  const notice=el("Notice")
  const format="viz-lang:signal-link@1"
  const palette=applyPalette("coast")
  const seconds=n=>n.toLocaleString("en-US",{maximumFractionDigits:4})+" s"
  const signed=n=>n.toLocaleString("en-US",{maximumFractionDigits:4,signDisplay:"exceptZero"})+" s"
  const amplitude=n=>n.toLocaleString("en-US",{maximumSignificantDigits:6})+" mV"
  const gallery=el("Gallery")
  const adjacent=location.protocol==="file:"||location.pathname.endsWith(".html")
  if(adjacent)gallery.href="./examples.html"
  let runtime,curveView,traceView,receipt,pairIndex,curveHit=null,traceHit=null,queued,frame,stopped=false

  function announce(message){
    notice.textContent=message
    notice.hidden=!message
  }
  function stopPlots(){
    stopped=true
    study.dataset.ready="false"
    if(frame!=null)cancelAnimationFrame(frame)
    frame=null
    curveView?.destroy()
    traceView?.destroy()
    for(const control of ["Lag","Peak","Zero","Pair"])el(control).disabled=true
  }
  function onError(error){
    if(stopped)return
    announce(error.message)
    if(error.code!=="E_WEBGPU")return
    stopPlots()
    for(const id of ["Curve","Aligned"]){
      if(!el(id).querySelector("[data-webgpu-error]"))showWebGPUError(el(id))
    }
  }
  function makeLink(input,lag,pair){
    return {format,input,lag,...(pair==null?{}:{pair})}
  }
  function readLink(url){
    const values=url.searchParams.getAll("signal")
    if(!values.length)return null
    const raw=values[0]
    let record
    try{if(values.length===1&&raw.length<=192)record=JSON.parse(raw)}catch{}
    if(!record||typeof record.input!=="string"||!/^[a-f0-9]{64}$/.test(record.input)||
       !Number.isInteger(record.lag)||Math.abs(record.lag)>signalDefaults.max_lag||
       (record.pair!==undefined&&(!Number.isInteger(record.pair)||record.pair<0||record.pair>=signalInput.rows.length))||
       JSON.stringify(makeLink(record.input,record.lag,record.pair))!==raw)
      throw Error("The saved signal link is invalid.")
    return record
  }
  function linkedURL(){
    const url=new URL(location.href)
    const pair=receipt.overlap[pairIndex]?.reference.ordinal
    url.searchParams.set("signal",JSON.stringify(makeLink(receipt.input,receipt.lag,pair)))
    return url.href
  }
  function saveLocation(){
    history.replaceState(history.state,"",linkedURL())
  }
  function choosePair(index,save=false){
    if(stopped)return
    const pair=receipt.overlap[index]
    if(!pair){
      pairIndex=-1
      pairControl.disabled=true
      pairControl.value="0"
      pairControl.removeAttribute("aria-valuetext")
      el("PairCount").textContent="No pairs"
      el("Reference").textContent=el("Recorded").textContent="—"
      traceView.emphasize([])
      if(save)saveLocation()
      return
    }
    pairIndex=index
    const {reference,recorded}=pair
    pairControl.max=String(receipt.overlap.length-1)
    pairControl.value=String(index)
    pairControl.disabled=receipt.overlap.length<2
    const readout=(value)=>seconds(value.time_s)+" · "+amplitude(value.value)+" · row "+value.ordinal
    const label=(index+1)+" of "+receipt.overlap.length
    el("PairCount").textContent=label
    el("Reference").textContent=readout(reference)
    el("Recorded").textContent=readout(recorded)
    pairControl.setAttribute("aria-valuetext",label+" · Reference "+readout(reference)+" · Recording "+readout(recorded))
    traceView.emphasize([pair.trace_index])
    if(save)saveLocation()
  }
  function paint(next,initial=false,save=false){
    if(initial){
      const edge=next.step_ms*signalDefaults.max_lag/1000
      curveView.update({...next.curve.model,domains:[[-edge,edge],[-1,1]]})
    }
    traceHit=null
    let [lo,hi]=next.trace.value_range
    const pad=(hi-lo)*.1||1
    traceView.update({...next.trace.model,domains:[next.trace.time_range,[lo-pad,hi+pad]]})
    receipt=next
    lagControl.value=String(next.lag)
    lagControl.setAttribute("aria-valuetext",signed(next.delay_s))
    el("Delay").textContent=signed(next.delay_s)
    const shift=next.lag===0?"Recording shown at its original timestamps.":
      "Recording shifted "+seconds(Math.abs(next.delay_s))+(next.lag>0?" earlier.":" later.")
    el("Alignment").textContent=shift+" Strong lines show paired samples."
    const {r,n,reason}=next.correlation
    const describe=reason==="constant_channel"?"One paired channel is constant.":"Too few observed pairs."
    el("Correlation").textContent=(r==null?describe:"Pearson r "+r.toFixed(4))+" · "+n+" observed pairs"
    const ties=el("Ties")
    ties.hidden=next.tied_lags.length<2
    ties.textContent=ties.hidden?"":next.tied_lags.length+" delays tie at the best correlation."
    el("Peak").disabled=next.best_lag==null||next.lag===next.best_lag
    el("Zero").disabled=next.lag===0
    curveView.emphasize([next.lag+signalDefaults.max_lag])
    choosePair(next.pair_index??-1,save)
  }
  function scheduleLag(lag){
    if(stopped||!Number.isInteger(lag))return
    queued=lag
    if(frame!=null)return
    frame=requestAnimationFrame(()=>{
      frame=null
      const next=queued
      if(next===receipt.lag)return
      try{
        paint(runtime.signalLag(signalInput,{...signalDefaults,lag:next,expected_input:receipt.input}),false,true)
        announce("")
      }catch(error){announce(error.message)}
    })
  }
  function pickOnIntent(container,pick){
    container.addEventListener("pointerdown",()=>queueMicrotask(()=>{if(!stopped)pick()}))
    container.addEventListener("keydown",event=>{
      if(stopped||event.key!=="Enter"||event.altKey||event.ctrlKey||event.metaKey)return
      event.preventDefault()
      pick()
    })
  }
  function download(name,text,type){
    const url=URL.createObjectURL(new Blob([text],{type}))
    const link=document.createElement("a")
    link.href=url
    link.download=name
    link.click()
    setTimeout(()=>URL.revokeObjectURL(url),0)
  }
  function saveJson(name,value){
    download(name,JSON.stringify(value,null,2)+"\n","application/json")
  }
  window.addEventListener("pagehide",function close(event){
    if(event.persisted)return
    window.removeEventListener("pagehide",close)
    stopPlots()
    runtime?.destroy()
  })
  try{
    runtime=await createRuntime(wasmBytes(),{compute:"wasm"})
    if(stopped){runtime.destroy();return}
    let first
    let warning=""
    try{
      const link=readLink(new URL(location.href))
      if(link)first=runtime.signalLag(signalInput,{...signalDefaults,lag:link.lag,pair:link.pair,expected_input:link.input})
    }catch(error){
      const url=new URL(location.href)
      url.searchParams.delete("signal")
      history.replaceState(history.state,"",url)
      warning=error.code==="E_STALE"?"The signal input changed. Showing the public fixture.":
        "The saved signal link is invalid. Showing the public fixture."
    }
    first??=runtime.signalLag(signalInput,signalDefaults)
    el("Title").textContent=first.title
    el("Provenance").textContent=first.provenance
    el("Source").textContent=first.source
    const tracePalette=palette.slice()
    const traceTones=["#8A969C","#B39C8C",palette[0],palette[3]]
    first.trace.model.series.forEach((series,i)=>{tracePalette[series.color]=traceTones[i]})
    el("SourceFile").onclick=()=>download("signal-study.viz",first.source,"text/plain")
    el("InputFile").onclick=()=>saveJson("delayed.json",signalInput)
    for(const control of ["SourceFile","InputFile"])el(control).disabled=false
    curveView=await createView(el("Curve"),runtime,{colors:palette,
      onPick:hit=>{curveHit=hit},onError})
    if(stopped){curveView.destroy();return}
    traceView=await createView(el("Aligned"),runtime,{colors:tracePalette,
      onPick:hit=>{traceHit=hit},onError})
    if(stopped){traceView.destroy();return}
    el("Curve").querySelector("canvas[tabindex]").setAttribute("aria-label","Correlation by delay. Use arrows to inspect and Enter to select a delay.")
    el("Aligned").querySelector("canvas[tabindex]").setAttribute("aria-label","Aligned signals. Use the observed pair slider to inspect both original samples.")
    pickOnIntent(el("Curve"),()=>{
      if(curveHit)scheduleLag(curveHit.index-signalDefaults.max_lag)
    })
    pickOnIntent(el("Aligned"),()=>{
      const i=receipt.overlap.findIndex(pair=>pair.trace_index===traceHit?.index)
      if(i>=0)choosePair(i,true)
    })
    paint(first,true)
    lagControl.min=String(-signalDefaults.max_lag)
    lagControl.max=String(signalDefaults.max_lag)
    lagControl.value=String(first.lag)
    lagControl.oninput=()=>scheduleLag(lagControl.valueAsNumber)
    pairControl.oninput=()=>choosePair(pairControl.valueAsNumber,true)
    el("Peak").onclick=()=>scheduleLag(receipt.best_lag)
    el("Zero").onclick=()=>scheduleLag(0)
    el("Share").onclick=async()=>{
      const url=linkedURL()
      try{
        await navigator.clipboard.writeText(url)
        announce("View link copied.")
      }catch{
        el("ShareField").hidden=false
        el("ShareValue").value=url
        el("ShareValue").select()
      }
    }
    el("Download").onclick=()=>{
      try{
        const exact=runtime.signalLag(signalInput,{...signalDefaults,lag:receipt.lag,
          pair:receipt.overlap[pairIndex]?.reference.ordinal,expected_input:receipt.input})
        saveJson("signal-request.json",exact.request)
      }catch(error){announce(error.message)}
    }
    await Promise.all([curveView.ready(),traceView.ready()])
    if(stopped)return
    for(const control of ["Lag","Share","Download"])el(control).disabled=false
    announce(warning)
    study.dataset.ready="true"
  }catch(error){
    onError(error)
    if(!stopped)stopPlots()
  }
})()
