import {createRuntime} from "./engine.js"
import {applyPalette} from "./palettes.js"
import {createFractionControls} from "./fraction.js"
import {createProjectionControls} from "./projection-density.js"
import {streamRidgeLinks} from "./studio-ridge.js"
import {createStreamReference,streamReferenceGrid} from "./stream-reference.js"
import {createView} from "./view.js"

;(()=>{
  const source=/*STREAM_SOURCE*/""
  const embedded=/*STREAM_ARROW*/""
  const $=name=>document.getElementById("stream-"+name)
  const status=$("status")
  const sliders=[$("min"),$("max")]
  const footprintControls=["east","north","width","height"]
  const sourceColumns=49
  const totalRows=sourceColumns**2
  const filePage=location.protocol==="file:"
  const base=new URL(location.pathname.endsWith("/stream/")?"../":"./",location.href)
  const dataUrl=new URL("data/normalized.arrows",base)
  const request=new URLSearchParams(location.search)
  const cpuOnly=request.get("renderer")==="canvas"
  const sourceReplay=request.get("study")==="source-row"
  const transects=streamRidgeLinks()
  const sourceLookup=sourceReplay||transects.requested
  const referenceLink=new URL(location.href)
  referenceLink.searchParams.set("renderer","canvas")
  referenceLink.searchParams.set("study","source-row")
  $("source-reference-link").href=referenceLink.href
  const replayOrdinal=101
  const replayMinimum="0.60"
  const number=new Intl.NumberFormat("en-US")
  const bytes=value=>typeof value==="number"?number.format(value)+" B":"—"
  const count=value=>typeof value==="number"?number.format(value):"—"
  let current
  let ridgeReplayed=false
  const fractionControls=createFractionControls({
    changed(){if(live(current)&&current.kind==="gpu")renderMetrics(current)},
  })
  const densityControls=createProjectionControls({
    plot:$("chart-host"),
    fractions:fractionControls,
    changed(){if(live(current)&&current.kind==="gpu")renderMetrics(current)},
    onError(error){$("interaction").textContent=error.message},
  })
  const colors=applyPalette("coast")
  const sourceWrapper=$("source-index")
  const sourceOrdinal=$("source-ordinal")
  const sourceFormat=new Intl.NumberFormat("en-US",{maximumSignificantDigits:6})
  $("source-replay").hidden=!sourceReplay
  for(const [kind,index] of [["filtered",6],["retained",0],["brushed",3]])
    sourceWrapper.style.setProperty("--source-"+kind,colors[index])
  const loopback=["localhost","127.0.0.1","[::1]"].includes(location.hostname)
  const galleryUrl=filePage?"./viz-lang-Studio.html":loopback?"/examples":"./index.html"
  for(const id of ["wordmark","gallery"])$(id).href=galleryUrl
  $("download-arrow").href=filePage&&embedded?"data:application/vnd.apache.arrow.stream;base64,"+embedded:dataUrl.href
  $("code").textContent=source
  $("view-source").addEventListener("click",()=>$("source").querySelector("details").open=true)
  const sourceUrl=URL.createObjectURL(new Blob([source],{type:"text/plain;charset=utf-8"}))
  $("download-source").href=sourceUrl

  function embeddedStream(){
    if(!embedded)throw new Error("The standalone sample does not include the Arrow asset.")
    let next=0,offset=0,pending=new Uint8Array()
    return new ReadableStream({
      type:"bytes",
      pull(controller){
        if(offset===pending.length){
          const encoded=embedded.slice(next,next+4096)
          next+=encoded.length
          pending=Uint8Array.from(atob(encoded),c=>c.charCodeAt(0))
          offset=0
        }
        const request=controller.byobRequest
        const end=request?Math.min(pending.length,offset+request.view.byteLength):pending.length
        const chunk=pending.subarray(offset,end)
        offset=end
        if(request){request.view.set(chunk);request.respond(chunk.length)}
        else controller.enqueue(chunk.slice())
        if(next===embedded.length&&offset===pending.length)controller.close()
      },
    })
  }

  async function openArrow(signal){
    if(filePage)return embeddedStream()
    const response=await fetch(dataUrl,{signal})
    if(!response.ok||!response.body)throw new Error("The Arrow sample could not be loaded ("+response.status+").")
    return response.body
  }

  async function cpuInput(signal){
    const reader=(await openArrow(signal)).getReader()
    const storage=new Uint8Array(64*1024)
    let size=0,complete=false
    try{
      while(true){
        signal.throwIfAborted()
        const {done,value}=await reader.read()
        if(done){complete=true;return storage.subarray(0,size)}
        if(size+value.byteLength>storage.byteLength)throw new Error("The CPU ridge sample exceeds 64 KiB.")
        storage.set(value,size)
        size+=value.byteLength
      }
    }finally{
      if(!complete)await reader.cancel().catch(()=>{})
      reader.releaseLock()
    }
  }

  function setStatus(mode,ready,text){
    status.dataset.mode=mode
    status.dataset.ready=String(ready)
    status.textContent=text
  }

  function dispose(s){
    if(!s||s.disposed)return
    s.disposed=true
    s.abort.abort()
    s.view?.destroy()
    s.graph?.destroy()
    s.base?.resident?.destroy()
    s.runtime?.destroy()
  }

  function live(s){return current===s&&!s.abort.signal.aborted}
  function verifyLive(s){
    if(!live(s))throw new DOMException("Ridge view was replaced.","AbortError")
  }

  function adopt(s,value,release){
    if(!live(s)){release(value);verifyLive(s)}
    return value
  }

  function updateSlider(changed){
    if(+sliders[0].value>+sliders[1].value){
      const other=changed===sliders[0]?sliders[1]:sliders[0]
      other.value=changed.value
    }
    for(const slider of sliders){
      const display=Number(slider.value).toFixed(2)
      $(slider===sliders[0]?"min-value":"max-value").textContent=display+" m"
      slider.setAttribute("aria-valuetext",display+" metres")
    }
    return sliders.map(slider=>Number(slider.value))
  }

  function footprintSelection([low,high]){
    const [east,north,width,height]=footprintControls.map(id=>{
      const input=$(id)
      const value=Number(input.value)
      const position=id==="east"||id==="north"
      const physical=(position?-3:0)+6*value/100
      const text=physical.toFixed(2)+" km"
      $(id+"-value").textContent=text
      input.setAttribute("aria-valuetext",text)
      return value
    })
    const shape=$("shape").value
    transects.setFootprint({shape,east,north,width,height,min_cm:Math.round(low*100),max_cm:Math.round(high*100)})
    const preview=$("footprint-preview")
    Object.assign(preview.style,{
      left:east+"%",top:(100-north)+"%",width:width+"%",height:height+"%",
      borderRadius:shape==="ellipse"?"50%":"0",
    })
    const world=value=>Math.fround(-3+6*value/100)
    const range={shape,min:[world(east-width/2),world(north-height/2),low],
      max:[world(east+width/2),world(north+height/2),high]}
    const label=axis=>range.min[axis].toFixed(2)+" to "+range.max[axis].toFixed(2)+" km"
    $("footprint-coordinates").textContent="E "+label(0)+" · N "+label(1)
    $("footprint-precision").textContent=shape==="ellipse"
      ?"North up. Ellipse snaps to 1/1024 km and includes boundary ties."
      :"North up. The closed rectangle includes boundary ties."
    return range
  }
  function paintSourceSpan(){
    const element=$("source-span")
    const caption=$("source-span-caption")
    const span=transects.interval
    element.hidden=caption.hidden=!span
    if(!span)return
    const {axis,indices:[a,b],cut}=span
    const start=slot=>slot/sourceColumns*100+"%"
    const extent=start(b-a+1)
    Object.assign(element.style,{
      left:start(axis===0?a:cut),top:start(axis===0?cut:a),
      width:axis===0?extent:start(1),height:axis===0?start(1):extent,
    })
    const label=axis===0?"E":"N",fixed=axis===0?"N":"E"
    const coordinate=i=>Number((-3+i*.125).toFixed(3))
    caption.textContent="Measured interval · "+label+" "+coordinate(a)+" to "+coordinate(b)+
      " km · "+fixed+" "+coordinate(cut)+" km"
  }
  function attachRidge(s){
    s.ridgeMatched=transects.attach(s.inputProfile)
    if(s.ridgeMatched){
      s.sourceOrdinal=transects.ordinal??s.sourceOrdinal
      if(!ridgeReplayed){
        const f=transects.initialFootprint
        if(f){
          for(const id of ["shape",...footprintControls])$(id).value=String(f[id])
          sliders[0].value=String(f.min_cm/100)
          sliders[1].value=String(f.max_cm/100)
        }
        transects.restoreInterval()
        if(transects.interval)sourceWrapper.open=true
        ridgeReplayed=true
      }
    }else if(ridgeReplayed&&transects.initialFootprint){
      resetFootprint()
      sliders.forEach((slider,i)=>{slider.value=i===0?slider.min:slider.max})
      transects.clearInterval()
      ridgeReplayed=false
    }
    paintSourceSpan()
  }
  function clearSourceInspection(s){
    const previous=s.sourceInspection
    s.sourceInspection=null
    s.sourceVersion++
    $("source-status").textContent=""
    if(previous)refreshReport(s)
  }

  function highlightSource(s,ordinal){
    if(!sourceReady(s))return
    if(s.kind==="gpu"){
      if(s.graph.focusSourceRow(ordinal))s.view.requestRedraw()
    }else{
      s.sourceFocused=ordinal!==null
      if(!s.empty)s.view.emphasize(s.sourceFocused?[ordinal]:[])
    }
  }

  function moveSource(s,ordinal,announce=false){
    if(!live(s))return
    if(s.sourceOrdinal!==ordinal){
      clearSourceInspection(s)
      s.sourceOrdinal=ordinal
    }
    const column=ordinal%sourceColumns,row=Math.floor(ordinal/sourceColumns)
    highlightSource(s,ordinal)
    const crosshair=$("source-crosshair")
    crosshair.hidden=false
    crosshair.style.setProperty("--source-x",(column+.5)/sourceColumns*100+"%")
    crosshair.style.setProperty("--source-y",(row+.5)/sourceColumns*100+"%")
    sourceOrdinal.value=String(ordinal)
    transects.setOrdinal(ordinal)
    if(announce)$("source-navigation").textContent="Projection ordinal "+number.format(ordinal)
  }

  function sourceFromPointer(canvas,event){
    const {left,top,width,height}=canvas.getBoundingClientRect()
    if(width<=0||height<=0)return null
    const x=Math.floor((event.clientX-left)/width*sourceColumns)
    const y=Math.floor((event.clientY-top)/height*sourceColumns)
    return x>=0&&x<sourceColumns&&y>=0&&y<sourceColumns?y*sourceColumns+x:null
  }

  function mountSourceGrid(s){
    const canvas=document.createElement("canvas")
    canvas.id="stream-source-canvas"
    canvas.width=canvas.height=sourceColumns
    canvas.tabIndex=0
    canvas.setAttribute("role","img")
    canvas.setAttribute("aria-label",s.kind==="cpu"?"CPU reference source grid, east right and north down":
      "Source grid, east right and north down")
    canvas.setAttribute("aria-describedby","stream-source-help stream-source-keys")
    canvas.onpointermove=event=>{
      if(event.pointerType!=="mouse"||event.buttons)return
      const ordinal=sourceFromPointer(canvas,event)
      if(ordinal!=null)moveSource(s,ordinal)
    }
    canvas.onclick=event=>{
      const ordinal=sourceFromPointer(canvas,event)
      if(ordinal==null)return
      canvas.focus({preventScroll:true})
      moveSource(s,ordinal,true)
      void inspectSource(s)
    }
    canvas.onfocus=()=>moveSource(s,s.sourceOrdinal,true)
    canvas.onkeydown=event=>{
      if(!live(s)||event.altKey||event.ctrlKey||event.metaKey)return
      const column=s.sourceOrdinal%sourceColumns,row=Math.floor(s.sourceOrdinal/sourceColumns)
      const bound=index=>Math.min(sourceColumns-1,Math.max(0,index))
      if(event.key==="Escape"){
        event.preventDefault()
        highlightSource(s,null)
        clearSourceInspection(s)
        $("source-crosshair").hidden=true
        $("source-navigation").textContent="Source focus cleared"
        return
      }
      if(event.key==="Enter"){
        moveSource(s,s.sourceOrdinal,true)
        event.preventDefault()
        void inspectSource(s)
        return
      }
      const delta={
        ArrowLeft:[-1,0],ArrowRight:[1,0],ArrowUp:[0,-1],ArrowDown:[0,1],
      }[event.key]
      if(!delta&&event.key!=="Home"&&event.key!=="End")return
      event.preventDefault()
      const ordinal=event.key==="Home"?0:event.key==="End"?totalRows-1:
        bound(row+delta[1])*sourceColumns+bound(column+delta[0])
      moveSource(s,ordinal,true)
    }
    $("source-canvas-host").replaceChildren(canvas)
    moveSource(s,s.sourceOrdinal)
    return canvas
  }

  function sourceReady(s){
    return live(s)&&(s.kind==="gpu"?!!s.sourceGrid:!!s.paintSourceGrid)
  }

  function readSourceControl(s){
    if(!sourceReady(s))return false
    if(!sourceOrdinal.validity.valid||!Number.isInteger(sourceOrdinal.valueAsNumber)||
        sourceOrdinal.valueAsNumber<0||sourceOrdinal.valueAsNumber>=totalRows){
      $("source-status").textContent="Choose a projection ordinal from 0 to "+count(totalRows-1)+"."
      return false
    }
    moveSource(s,sourceOrdinal.valueAsNumber,true)
    return true
  }

  async function inspectSource(s){
    if(!sourceReady(s)||s.applying||s.sourcePending)return
    if(s.kind==="cpu"){
      inspectReferenceSource(s)
      return
    }
    const ordinal=s.sourceOrdinal,version=s.sourceVersion,range=s.graph.residency().revision
    const relevant=()=>live(s)&&version===s.sourceVersion&&range===s.graph.residency().revision
    s.sourcePending=true
    $("source-status").textContent="Reading ordinal "+count(ordinal)+"…"
    programControls(s)
    try{
      const data=await s.graph.inspectSourceRow(ordinal,{point:true})
      if(!data||!relevant()||data.revision!==range||data.ordinal!==ordinal)return
      const {slot,point}=data
      s.sourceInspection={...data,bytes:point?20:4}
      const position=point?" · E "+sourceFormat.format(point[0])+" km, N "+sourceFormat.format(point[1])+" km, elevation "+sourceFormat.format(point[2])+" m":""
      $("source-status").textContent=slot===null?
        "Ordinal "+count(ordinal)+" · filtered out · 4 B read":
        "Ordinal "+count(ordinal)+" · slot "+count(slot)+position+" · "+bytes(s.sourceInspection.bytes)+" read"
    }catch(error){
      if(relevant())$("source-status").textContent=error.message
    }finally{
      s.sourcePending=false
      if(live(s)){
        $("read-inspect").textContent=bytes(s.graph.residency().explicitInspectionBytes)
        refreshReport(s)
        programControls(s)
      }
    }
  }
  function inspectReferenceSource(s){
    const data=s.reference.inspect(s.chart,s.sourceOrdinal)
    const [east,north,elevation]=data.point.map(value=>sourceFormat.format(value))
    s.sourceInspection={backend:"cpu",revision:s.rangeVersion,...data,bytes:0}
    $("source-status").textContent="Ordinal "+count(data.ordinal)+" · "+(data.retained?"retained":"filtered out")+
      " · E "+east+" km, N "+north+" km, elevation "+elevation+" m · CPU reference"
    refreshReport(s)
  }

  function programControls(s){
    const usable=live(s)&&!!s.kind
    const busy=usable&&s.applying
    densityControls.attach(usable&&s.kind==="gpu"?s.view:null,!!busy)
    fractionControls.attach(s?.runtime,s?.view,usable&&s.kind==="gpu"?s.chart:null,!!busy)
    $("range").disabled=!usable
    $("footprint").disabled=!usable
    $("reset-range").disabled=!usable
    $("reset-footprint").disabled=!usable
    $("reset-view").disabled=!usable||s.empty===true
    $("cumulative").disabled=!usable||s.kind!=="gpu"||busy||!s.chart?.resident?.distribution?.recipe
    $("cumulative").setAttribute("aria-pressed",String(s?.view?.distribution==="cumulative"))
    const recipe=usable&&s.kind==="gpu"&&s.chart?.resident?.distribution?.equalTailRecipe
    $("equal-tail").hidden=$("inspect-markers").hidden=!recipe
    $("equal-tail").disabled=!recipe||busy
    $("equal-tail").setAttribute("aria-pressed",String(!!s?.view?.equalTail))
    $("inspect-markers").disabled=!recipe||busy||!s.view.equalTail||s.markerPending===true
    if(recipe)$("inspect-markers").title="Read "+bytes(recipe.summaryBytes)+" from the GPU"
    $("clear").disabled=!usable||s.kind!=="gpu"||busy
    $("inspect").disabled=!usable||s.kind!=="gpu"||busy||s.inspectionPending===true
    $("brush-count").hidden=usable&&s.kind==="cpu"
    const grid=sourceReady(s)
    $("source-tools").hidden=!grid
    $("source-unavailable").hidden=grid
    $("source-reference-link").hidden=!usable||s.kind!=="cpu"||sourceLookup||!s.ridgeMatched
    $("source-mode").hidden=!grid||s.kind!=="cpu"
    $("source-brushed-key").hidden=usable&&s.kind==="cpu"
    $("source-retained-label").textContent=usable&&s.kind==="cpu"?"Retained":"Outside brush"
    $("source-keys").textContent=usable&&s.kind==="cpu"
      ?"Use arrow keys to move between cells. Click, tap or press Enter to look up the row in the checked CPU sample. Escape clears the highlight."
      :"Hover or use the arrow keys to highlight a retained row in all three plots. Click, tap or press Enter to read it. Escape clears the highlight."
    $("source-inspect").disabled=!grid||busy||s.sourcePending===true
    if(sourceReplay){
      const fullFootprint=$("shape").value==="box"&&footprintControls.every((id,i)=>$(id).value===(i<2?"50":"100"))
      const replayRange=fullFootprint&&Number(sliders[1].value)===Number(sliders[1].max)
      for(const [id,min] of [["include",sliders[0].min],["exclude",replayMinimum]]){
        const button=$("replay-"+id)
        button.disabled=!usable||busy
        button.setAttribute("aria-pressed",String(replayRange&&Number(sliders[0].value)===Number(min)))
      }
      $("replay-grid").hidden=!grid
    }
  }

  function residencyReport(s){
    const schema="viz-lang:stream-lab-residency@1"
    if(s?.kind!=="gpu"){
      return {schema,backend:s?.kind??null,reason:s?.fallbackReason??null,
        revisions:null,storage:null,activity:null,inspection:null,equalTailInspection:null,
        sourceInspection:s?.sourceInspection??null,densityInspection:null,presentation:null}
    }
    const graph=s.graph.residency()
    const plan=s.graph.plan()
    const draw=s.chart.resident.interaction
    const histogramChart=fractionControls.report
    const comparison=histogramChart?.peer?.activity
    const input=s.stream.storage
    const group=(name,owner,bytes)=>({name,owner,bytes})
    const stage=(name,buffers)=>({name,buffers,bytes:buffers.reduce((total,item)=>total+item.bytes,0)})
    const packed=group("Packed Arrow input","Stream uploader",input.packedInputBytes)
    const projection=group("Projected positions","Source chart",input.projectedBytes)
    const leased=group("Projected positions","Source chart and workspace lease",input.projectedBytes)
    const sourceAux=[
      group("Source domain","Source chart",input.sourceDomainBytes),
      group("Source histogram","Source chart",input.sourceHistogramBytes),
    ]
    const workspace=Object.entries(plan.workspaceBytes).map(([name,bytes])=>group(name,"Compaction workspace",bytes))
    const view=group("Linked uniform","Linked view",draw.uniform_buffer_bytes)
    const liveWorkspace=Object.entries(graph.workspaceBuffers)
      .map(([name,bytes])=>group(name,"Compaction workspace",bytes))
    const live=stage("Visible range",[
      group("Projected positions","Workspace lease",graph.leasedProjectionBytes),...liveWorkspace,view,
      ...(graph.cumulativeBytes?[group("Cumulative bins","Linked view",graph.cumulativeBytes)]:[]),
      ...(histogramChart?[
        group("Histogram chart storage","Checked scatter",histogramChart.activity.storageBytes),
        group("Histogram chart settings","Checked scatter",histogramChart.activity.settingsBytes),
        ...(histogramChart.activity.selectorBytes?[
          group("Density line selector","Checked scatter",histogramChart.activity.selectorBytes)]:[]),
      ]:[]),
      ...(comparison?[
        group("Comparison chart storage","Comparison scatter",comparison.storageBytes),
        group("Comparison chart settings","Comparison scatter",comparison.settingsBytes),
        group("Comparison selector","Comparison scatter",comparison.selectorBytes),
      ]:[]),
      ...(graph.densityBytes?[group("Projection density","Linked view",graph.densityBytes)]:[]),
      ...(graph.equalTailBytes?[group("Equal-tail marker summary","Linked view",graph.equalTailBytes)]:[]),
    ])
    const stages=[
      stage("Packed uploads",[packed]),
      stage("Projection and source state",[packed,projection,...sourceAux]),
      stage("Ready source chart",[projection,...sourceAux]),
      stage("Workspace and source overlap",[leased,...sourceAux,...workspace]),
      live,
    ]
    const counters={renderSubmissions:draw.render_submissions,histogramDispatches:draw.histogram_dispatches,
      fullHistogramDispatches:draw.full_histogram_dispatches,brushDispatches:draw.brush_dispatches,
      histogramClearBytes:draw.histogram_clear_bytes,
      densityDispatches:draw.density_dispatches,densityBrushDispatches:draw.density_brush_dispatches,
      densityDraws:draw.density_draws,densityClearBytes:draw.density_clear_bytes,
      densityInspectionBytes:draw.density_inspection_bytes,
      cumulativeDispatches:draw.cumulative_dispatches,equalTailDispatches:draw.equal_tail_dispatches??0,
      uniformWrites:draw.uniform_writes,uniformUploadBytes:draw.uniform_upload_bytes}
    const current=Object.fromEntries(Object.entries(counters).map(([key,value])=>[key,value-(draw.revision_start[key]??0)]))
    const inspection=s.inspection?.range===graph.revision&&s.inspection?.brush===s.viewVersion?s.inspection:null
    const sourceInspection=s.sourceInspection?.revision===graph.revision?s.sourceInspection:null
    return {schema,backend:"WebGPU",
      revisions:{range:graph.revision,histogramSubmitted:graph.histogramRevision,
        rangeQueueComplete:s.settledRangeRevision??null,brush:s.viewVersion},
      storage:{liveLogicalBytes:live.bytes,peakLogicalBytes:Math.max(...stages.map(stage=>stage.bytes)),stages,
        explicitStagingLiveBytes:graph.inspectionStagingLiveBytes,explicitStagingPeakBytes:graph.inspectionStagingPeakBytes,
        driverAllocatedBytes:null},
      activity:{
        stream:{ipcSha256:s.inputProfile.ipc_sha256,uploadBytes:s.stream.uploadBytes,firstUploadBytes:s.stream.firstUploadBytes,
          uploadSubmissions:s.stream.uploadSubmissions,projectionSubmissions:s.stream.projectionSubmissions},
        selection:{submissions:graph.selectionSubmissions,uploadBytes:graph.selectionUploadBytes},
        ...(histogramChart?.activity.selectorBytes?{densityLine:{
          selectorWrites:histogramChart.activity.selectorWrites,
          selectorUploadBytes:histogramChart.activity.selectorUploadBytes,
          additionalSubmissions:histogramChart.activity.additionalSubmissions}}:{}),
        ...(comparison?{comparisonLine:{
          selectorWrites:comparison.selectorWrites,selectorUploadBytes:comparison.selectorUploadBytes,
          additionalSubmissions:comparison.additionalSubmissions}}:{}),
        sourceGrid:{draws:graph.sourceGridDraws,settingsUploadBytes:graph.sourceGridSettingsUploadBytes,
          focusOrdinal:graph.sourceFocusOrdinal,focusDraws:graph.sourceFocusDraws,
          focusWrites:graph.sourceFocusWrites,focusUploadBytes:graph.sourceFocusUploadBytes},
        view:{...counters,currentRange:current,lastUniformUploadBytes:draw.last_uniform_upload_bytes,
          distribution:draw.distribution,cumulativeBytes:graph.cumulativeBytes,
          linkedHistogram:plan.linkedHistogram,
          projection:s.view.projection,densityBytes:graph.densityBytes,
          equalTail:draw.equal_tail===true,equalTailBytes:graph.equalTailBytes??0,
          equalTailSummaryBytes:s.chart.resident.distribution?.equalTailRecipe?.summaryBytes??0},
        readback:{automaticBytes:graph.automaticReadbackBytes,explicitInspectionBytes:graph.explicitInspectionBytes,
          explicitMetadataBytes:graph.explicitMetadataBytes,inspectionSubmissions:graph.inspectionSubmissions,
          mapsRequested:graph.mapsRequested,mapsCompleted:graph.mapsCompleted},
      },
      selection:graph.selection?{...graph.selection,projectionAxes:plan.projectionAxes,
        precision:graph.selection.shape==="ellipse"?plan.ellipse:"closed f32 box"}:null,
      inspection,equalTailInspection:s.markerInspection??null,sourceInspection,
      histogramChart,
      densityInspection:densityControls.inspection,
      presentation:draw.presentation?{...draw.presentation,includedInLogicalStorage:false,
        histogramChart:histogramChart?{colorBytes:histogramChart.activity.colorBytes,includedInLogicalStorage:false}:null,
        ...(comparison?{comparisonChart:{colorBytes:comparison.colorBytes,includedInLogicalStorage:false}}:{}),
        sourceGrid:plan.sourceGrid?{...plan.sourceGrid,includedInLogicalStorage:false}:null}:null,
    }
  }

  function refreshReport(s){
    if(!$("residency-report").open)return
    $("report-json").textContent=JSON.stringify(residencyReport(s),null,2)
  }

  function renderMetrics(s){
    const input=s.inputProfile
    const gpu=s.kind==="gpu"
    const compaction=s.chart.execution.compaction
    $("loaded").textContent=count(totalRows)
    $("batches").textContent=count(input.batches)
    $("upload").textContent=gpu?bytes(s.stream.uploadBytes):"CPU"
    $("resident").textContent=gpu?bytes(residencyReport(s).storage.liveLogicalBytes):"CPU"
    $("range-upload").textContent=gpu?bytes(compaction.selectionUploadBytes):"CPU filter"
    $("readback").textContent=gpu?bytes(compaction.automaticReadbackBytes):"CPU"
    $("read-inspect").textContent=gpu?bytes(s.chart.execution.transfers.inspection):"—"
    $("ipc").textContent=bytes(input.bytes)
    $("chunk").textContent=gpu?bytes(s.stream.maxChunkBytes):"—"
    $("batch").textContent=gpu?bytes(s.stream.maxUploadBatchBytes):"—"
    $("provenance").textContent=input.metadata?.source||"Synthetic folded ridge"
    refreshReport(s)
  }

  function clearMarkerInspection(s){
    if(s){s.markerVersion=(s.markerVersion??0)+1;s.markerPending=false;s.markerInspection=null}
    $("marker-report").hidden=true
  }
  function clearCounts(range){
    clearMarkerInspection(current)
    densityControls.invalidate()
    fractionControls.invalidate()
    programControls(current)
    if(range)$("compacted").textContent="—"
    $("brushed").textContent="—"
    $("inspection-note").textContent="Inspect counts to request 16 bytes from the GPU."
  }

  function viewChanged(s){
    if(!live(s)||s.kind!=="gpu"||!s.view)return
    const {brush,slice}=s.view.focus
    const key=[...brush,...slice].join(",")
    if(s.focusKey!==key){
      s.focusKey=key
      s.viewVersion++
      clearCounts(false)
    }
    refreshReport(s)
  }

  function paintReference(s,chart){
    const slots=s.reference.slots(chart)
    const n=slots.filter(Boolean).length
    s.chart=chart
    s.empty=n===0
    $("empty").hidden=!s.empty
    $("compacted").textContent=count(n)
    if(n)s.view.update(chart,true)
    s.mount.inert=s.empty
    if(s.paintSourceGrid){
      s.paintSourceGrid(slots)
      if(s.sourceFocused)highlightSource(s,s.sourceOrdinal)
    }
  }

  async function loadGpu(s){
    s.runtime=adopt(s,await createRuntime(wasmBytes()),runtime=>runtime.destroy())
    s.view=adopt(s,await createView(s.mount,s.runtime,{
      renderer:"webgpu",labels:false,colors,onChange:()=>viewChanged(s),
      onProjectionCell:densityControls.onProjectionCell,
      onProjectionCellPicking:densityControls.onProjectionCellPicking,
      onBrush(){if(live(s)){densityControls.invalidate();fractionControls.invalidate();refreshReport(s)}},
      onError:error=>{if(live(s)&&s.kind==="gpu")void load("cpu",error.message)},
    }),view=>view.destroy())
    const input=await openArrow(s.abort.signal)
    const chart=await s.runtime.prepareArrowStream(source,"streamed_ridge",input,{
      rows:totalRows,signal:s.abort.signal,sha256:true,
    })
    s.base=adopt(s,chart,item=>item.resident.destroy())
    s.inputProfile=chart.execution.input
    attachRidge(s)
    s.stream=chart.execution.stream
    const sourceCanvas=mountSourceGrid(s)
    s.graph=adopt(s,await s.runtime.prepareLinkedCompaction(chart,{sourceGrid:{canvas:sourceCanvas,columns:sourceColumns}}),
      graph=>graph.destroy())
    s.sourceGrid=s.graph.plan().sourceGrid
    s.chart=await s.graph.select(footprintSelection(updateSlider(sliders[0])))
    verifyLive(s)
    if(sourceLookup&&s.ridgeMatched)s.graph.focusSourceRow(s.sourceOrdinal)
    // The workspace owns a lease on the projected positions. The input and
    // original linked resources can be released before the first display.
    s.base.resident.destroy()
    s.base=null
    s.view.update(s.chart)
    await s.view.ready()
    verifyLive(s)
    if(s.view.renderer!=="WebGPU")throw new Error("The browser could not display the resident WebGPU plot.")
    const focus=s.view.focus
    s.focusKey=[...focus.brush,...focus.slice].join(",")
    s.kind="gpu"
    clearCounts(true)
    densityControls.openFromURL()
    await fractionControls.openFromURL()
    verifyLive(s)
    if(s.view.projection==="density"){
      await s.view.ready()
      verifyLive(s)
    }
    s.settledRangeRevision=s.graph.residency().revision
    $("backend").textContent="WebGPU · linked resident view"
    describeDistribution(s)
    renderMetrics(s)
    $("ready-time").textContent=count(Math.round(performance.now()-s.started))+" ms"
    setStatus("gpu",true,"Stream complete · "+count(s.inputProfile.batches)+" record batches · linked view ready")
  }

  async function loadCpu(s,reason){
    s.runtime=adopt(s,await createRuntime(wasmBytes(),{compute:"wasm"}),runtime=>runtime.destroy())
    s.input=await cpuInput(s.abort.signal)
    verifyLive(s)
    s.inputProfile=await s.runtime.inspectArrow(s.input,{sha256:true})
    verifyLive(s)
    attachRidge(s)
    s.reference=createStreamReference(s.runtime,source,s.input,totalRows)
    const chart=await s.reference.chart(footprintSelection(updateSlider(sliders[0])))
    verifyLive(s)
    if(sourceLookup&&s.ridgeMatched)await s.reference.prepareLookup(chart)
    verifyLive(s)
    s.view=adopt(s,await createView(s.mount,s.runtime,{renderer:"canvas",colors}),view=>view.destroy())
    s.kind="cpu"
    s.fallbackReason=reason||null
    paintReference(s,chart)
    if(sourceLookup&&s.ridgeMatched){
      const canvas=mountSourceGrid(s)
      s.paintSourceGrid=streamReferenceGrid(canvas,{filtered:colors[6],retained:colors[0]})
      s.paintSourceGrid(s.reference.slots(chart))
      moveSource(s,s.sourceOrdinal)
      inspectReferenceSource(s)
    }
    await s.view.ready()
    verifyLive(s)
    fractionControls.attach(s.runtime,s.view,null)
    fractionControls.openFromURL()
    $("backend").textContent="CPU reference · orbit view"
    $("source-unavailable").textContent="The device source grid requires WebGPU. Elevation and footprint filters still work in the CPU reference."
    $("interaction").textContent="Drag or press arrow keys to orbit. Use + or − to zoom. The elevation controls filter the checked CPU chart."
    $("inspection-note").textContent="Linked brushing and GPU inspections are available in the WebGPU view."
    renderMetrics(s)
    $("ready-time").textContent=count(Math.round(performance.now()-s.started))+" ms"
    setStatus("cpu",true,reason?"CPU reference ready · "+reason:"CPU reference ready")
  }

  async function load(mode=cpuOnly||!navigator.gpu?"cpu":"gpu",reason=cpuOnly?"CPU view requested.":!navigator.gpu?"WebGPU is unavailable.":""){
    const old=current
    const mount=document.createElement("div")
    mount.className="stream-plot-mount"
    const s={mount,abort:new AbortController(),viewVersion:0,rangeVersion:0,
      sourceOrdinal:sourceReplay?replayOrdinal:0,sourceVersion:0,started:performance.now()}
    current=s
    transects.reset()
    paintSourceSpan()
    clearMarkerInspection(s)
    dispose(old)
    clearSourceInspection(s)
    $("source-canvas-host").replaceChildren()
    $("source-navigation").textContent=""
    $("source-unavailable").textContent="Preparing the source grid…"
    $("chart-host").replaceChildren(mount)
    $("empty").hidden=true
    $("backend").textContent=mode==="gpu"?"Preparing WebGPU":"Preparing the CPU reference"
    for(const id of ["loaded","compacted","brushed","batches","upload","resident","range-upload","readback","read-inspect","ipc","chunk","batch","ready-time"])
      $(id).textContent="—"
    $("inspection-note").textContent=mode==="gpu"?"Inspect counts to request 16 bytes from the GPU.":""
    programControls(s)
    refreshReport(s)
    setStatus("loading",false,"Opening the Arrow source…")
    try{
      if(mode==="gpu")await loadGpu(s)
      else await loadCpu(s,reason)
      programControls(s)
    }catch(error){
      if(!live(s))return
      if(mode==="gpu"){await load("cpu",error.message);return}
      dispose(s)
      programControls(s)
      $("backend").textContent="Ridge unavailable"
      setStatus("error",false,error.message)
    }
  }

  async function drain(s){
    s.applying=true
    programControls(s)
    try{
      while(live(s)&&s.pending){
        const range=s.pending
        s.pending=null
        setStatus(s.kind,false,"Applying the elevation range…")
        if(s.kind==="gpu"){
          await s.graph.select(range)
          verifyLive(s)
          clearCounts(true)
          s.view.redraw()
        }else{
          const chart=await s.reference.chart(range)
          verifyLive(s)
          paintReference(s,chart)
        }
        await s.view.ready()
        verifyLive(s)
        if(s.kind==="gpu")s.settledRangeRevision=s.graph.residency().revision
        else if(s.replayInspection&&!s.pending){
          const {ordinal,sourceVersion,rangeVersion}=s.replayInspection
          s.replayInspection=null
          if(s.sourceOrdinal===ordinal&&s.sourceVersion===sourceVersion&&s.rangeVersion===rangeVersion)
            inspectReferenceSource(s)
        }
        refreshReport(s)
        if(!s.pending)setStatus(s.kind,true,s.kind==="gpu"?"Range applied · device buffers reused":"Range applied · CPU reference")
      }
    }catch(error){
      if(live(s)&&s.kind==="gpu")await load("cpu",error.message)
      else if(live(s))setStatus(s.kind,false,error.message)
    }finally{
      s.applying=false
      if(live(s))programControls(s)
    }
  }

  function applyRange(changed){
    const range=footprintSelection(updateSlider(changed))
    const s=current
    if(!s?.kind||!live(s))return
    s.pending=range
    s.rangeVersion++
    densityControls.invalidate()
    fractionControls.invalidate()
    clearMarkerInspection(s)
    clearSourceInspection(s)
    if(!s.applying)void drain(s)
  }

  async function inspect(){
    const s=current
    if(!s||s.kind!=="gpu"||s.applying||s.inspectionPending)return
    s.inspectionPending=true
    const rangeVersion=s.rangeVersion,viewVersion=s.viewVersion
    programControls(s)
    try{
      const selection=await s.view.selection()
      if(!live(s)||selection===null)return
      const failures=await s.graph.projectionErrors()
      if(!live(s))return
      $("read-inspect").textContent=bytes(s.chart.execution.transfers.inspection)
      if(rangeVersion!==s.rangeVersion||viewVersion!==s.viewVersion)return
      s.inspection={range:s.graph.residency().revision,brush:viewVersion,
        linkedRows:selection.total,brushedRows:selection.selected,projectionErrors:failures}
      $("compacted").textContent=count(selection.total)
      $("brushed").textContent=count(selection.selected)
      $("inspection-note").textContent=failures
        ? count(failures)+" failed projection guards."
        : "Counts inspected · 16 bytes transferred."
    }catch(error){
      if(live(s))$("inspection-note").textContent=error.message
    }finally{
      s.inspectionPending=false
      if(live(s)){
        $("read-inspect").textContent=bytes(s.chart.execution.transfers.inspection)
        refreshReport(s)
        programControls(s)
      }
    }
  }

  $("residency-report").addEventListener("toggle",()=>refreshReport(current))
  $("download-report").addEventListener("click",()=>{
    const documentText=JSON.stringify(residencyReport(current),null,2)+"\n"
    const url=URL.createObjectURL(new Blob([documentText],{type:"application/json"}))
    const anchor=document.createElement("a")
    anchor.download="stream-residency.json"
    anchor.href=url
    anchor.click()
    setTimeout(()=>URL.revokeObjectURL(url),0)
  })

  sliders.forEach(slider=>slider.addEventListener("input",()=>applyRange(slider)))
  for(const id of ["shape",...footprintControls])$(id).addEventListener("input",()=>applyRange(sliders[0]))
  function resetFootprint(){
    $("shape").value="box"
    footprintControls.forEach((id,i)=>{$(id).value=i<2?"50":"100"})
  }
  function replaySource(exclude){
    const s=current
    if(!live(s)||!s.kind||s.applying)return
    resetFootprint()
    sliders[0].value=exclude?replayMinimum:sliders[0].min
    sliders[1].value=sliders[1].max
    if(sourceReady(s))moveSource(s,replayOrdinal,true)
    applyRange(sliders[0])
    if(s.kind==="cpu")s.replayInspection={ordinal:s.sourceOrdinal,sourceVersion:s.sourceVersion,rangeVersion:s.rangeVersion}
  }
  $("replay-include").addEventListener("click",()=>replaySource(false))
  $("replay-exclude").addEventListener("click",()=>replaySource(true))
  $("replay-grid").addEventListener("click",()=>{sourceWrapper.open=true})
  $("reset-footprint").addEventListener("click",()=>{
    resetFootprint()
    applyRange(sliders[0])
  })
  $("reset-range").addEventListener("click",()=>{
    sliders[0].value=sliders[0].min
    sliders[1].value=sliders[1].max
    applyRange(sliders[0])
  })
  $("reset-view").addEventListener("click",()=>current?.view?.reset())
  function describeDistribution(s){
    const cumulative=s.view.distribution==="cumulative"
    $("cumulative").setAttribute("aria-pressed",String(cumulative))
    $("interaction").textContent=(cumulative?
      "Cumulative bars show all and brushed counts through each elevation bin, both scaled by the full count. ":
      "Drag to orbit or brush either companion plot. ")+
      "Use O for orbit, P for map brush or S for elevation slice. Arrows move the selection and Shift + arrows resize it."
  }
  $("cumulative").addEventListener("click",()=>{
    const s=current
    if(!live(s)||s.kind!=="gpu"||s.applying)return
    try{
      s.view.setDistribution(s.view.distribution==="cumulative"?"histogram":"cumulative")
      describeDistribution(s)
      renderMetrics(s)
    }catch(error){$("interaction").textContent=error.message}
  })
  $("equal-tail").addEventListener("click",()=>{
    const s=current
    if(!live(s)||s.kind!=="gpu"||s.applying)return
    try{
      s.view.setEqualTail(!s.view.equalTail)
      clearMarkerInspection(s)
      programControls(s)
      renderMetrics(s)
    }catch(error){$("interaction").textContent=error.message}
  })
  $("inspect-markers").addEventListener("click",async()=>{
    const s=current
    if(!live(s)||s.kind!=="gpu"||s.applying||s.markerPending)return
    const revision=s.markerVersion
    const summaryBytes=s.chart.resident.distribution.equalTailRecipe.summaryBytes
    s.markerPending=true
    programControls(s)
    const currentInspection=()=>live(s)&&revision===s.markerVersion
    try{
      const data=await s.view.inspectEqualTail()
      if(!currentInspection()||!data)return
      for(const group of ["all","selected"]){
        const result=data[group]
        $("marker-"+group+"-count").textContent=count(result.count)
        for(const rank of ["p10","p50","p90"])
          $("marker-"+group+"-"+rank).textContent=result[rank]===null?"—":count(result[rank]+1)
      }
      s.markerInspection={range:s.graph.residency().revision,brush:s.viewVersion,bytes:summaryBytes,...data}
      $("marker-report").hidden=false
      $("marker-status").textContent="Elevation percentile bins · "+bytes(summaryBytes)+" read."
    }catch(error){
      if(currentInspection())$("interaction").textContent=error.message
    }finally{
      if(live(s)){
        if(currentInspection())s.markerPending=false
        programControls(s)
        renderMetrics(s)
      }
    }
  })
  sourceOrdinal.addEventListener("change",()=>readSourceControl(current))
  sourceOrdinal.addEventListener("keydown",event=>{
    if(event.key!=="Enter"||event.altKey||event.ctrlKey||event.metaKey)return
    event.preventDefault()
    if(readSourceControl(current))void inspectSource(current)
  })
  $("source-inspect").addEventListener("click",()=>{
    if(readSourceControl(current))void inspectSource(current)
  })
  $("clear").addEventListener("click",()=>current?.view?.clearSelection())
  $("inspect").addEventListener("click",inspect)
  $("reload").addEventListener("click",()=>void load())
  window.addEventListener("pagehide",event=>{
    if(!event.persisted){dispose(current);URL.revokeObjectURL(sourceUrl)}
  })
  void load()
})()
