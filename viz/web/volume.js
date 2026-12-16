import {parseVolumeView,volumeProfileName,volumeViewHref} from "./studio-volume.js"
import {createRuntime} from "./engine.js"
import {decodeVolume,sampleVoxel,volumeContourPlane,volumeContourReplay,volumeFileBytes,volumeSlice,volumeSurfaceDefaults,volumeTransfer,voxelCoordinates} from "./volume-data.js"
import {createVolumeGpu,createVolumeSlice,volumeRaster} from "./volume-render.js"
import {createVolumeColumnControls} from "./volume-column.js"

;(()=>{
  const fieldSource=/*VOLUME_FIELD*/""
  const independentData=/*VOLUME_SAMPLE*/{}
  const $=name=>document.getElementById("volume"+name)
  const dataSelect=$("Dataset"),gpuCanvas=$("Canvas"),sliceCanvas=$("SliceCanvas"),fallback=$("Fallback")
  const sliceRenderers=[createVolumeSlice(sliceCanvas),createVolumeSlice(fallback)]
  const axes=["X","Y","Z"]
  const contourFilename="volume-contours-request.json"
  const integer=value=>value.toLocaleString("en-US")
  const number=value=>{
    const magnitude=Math.abs(value)
    if(magnitude>=1e9||(magnitude>0&&magnitude<1e-4))return Number(value.toPrecision(6)).toExponential()
    return value.toLocaleString("en-US",{maximumSignificantDigits:6})
  }
  const bytes=value=>integer(value)+" B"
  const clamp=(value,lo,hi)=>Math.max(lo,Math.min(hi,value))

  const gallery=$("Gallery")
  if(location.protocol==="file:"){gallery.href="./viz-lang-Studio.html";gallery.textContent="Studio"}
  else if(location.pathname.endsWith(".html"))gallery.href="./index.html"

  let volume,localInput,strataInput,gpu,frame,rendering=false,sliceDirty=false,gpuDirty=false,closed=false
  let sliceStats,frameStats,uploadStats,lastTraffic,lastPreview,settleTimer
  let style="ray_march",surfaceError="",surfaceCount,inspectionTask
  let moving=false
  let contourPlane,contourWanted,contourResult,contourBusy=false,contourLevel
  let contourWork={requests:0,completions:0,discarded:0}
  const touches=new Map()
  let request=0,generation=0,uploaded=-1,gpuError="",drawVersion=0
  let gpuJobs=Promise.resolve()
  let axis=2,index=0,selection,zoom=1.85,yaw=.5,pitch=.28,lastRoute

  const column=createVolumeColumnControls({find:$,number,schedule,profileName:volumeProfileName,
    source:()=>volume&&selection?{volume,axis,voxel:volumeSlice(volume,axis,index).voxel(...selection),
      gpu:uploaded===generation?gpu:null}:null,
    move(voxel){setSlice(axis,voxel[axis],voxel)}
  })
  const runtime=createRuntime(wasmBytes())
  // Start with the Canvas slice. Keep it available while a texture uploads.
  showBackend(false,"Preparing the dataset.")
  const graphics=runtime.then(rt=>createVolumeGpu(gpuCanvas,rt,reason=>{
    if(!closed)showBackend(false,reason,true)
  })).then(renderer=>{
    if(closed){renderer.destroy();return null}
    gpu=renderer
    return renderer
  }).catch(error=>{
    if(!closed)showBackend(false,error.message,true)
    return null
  })

  function status(text,error=false){
    $("Status").textContent=text
    $("Status").dataset.error=String(error)
  }
  function showBackend(active,reason,failed=false){
    const previous=document.activeElement
    let nextFocus
    if(active){
      if(previous===fallback)nextFocus=sliceCanvas
    }else if(previous===$("Clip"))nextFocus=$("Slice")
    else if(previous===gpuCanvas||previous===sliceCanvas||$("Camera").contains(previous)||$("Mesh").contains(previous))
      nextFocus=fallback
    if(failed){
      lastTraffic=gpu?.traffic()??lastTraffic
      gpu?.destroy()
      gpu=undefined
      uploaded=-1
      gpuError=reason
    }
    $("App").dataset.fallback=String(!active)
    $("Stage").dataset.backend=active?"webgpu":"canvas"
    $("Stage").dataset.ready="false"
    gpuCanvas.hidden=!active
    fallback.hidden=active
    sliceCanvas.hidden=!active
    $("Camera").hidden=!active
    $("CameraHelp").hidden=!active
    $("SliceHelp").hidden=active
    $("Clip").disabled=!active
    $("Clip").parentElement.hidden=!active
    showStyle(active)
    $("Backend").title=reason||""
    $("RenderLabel").textContent=active?"Queue-complete draw":"CPU slice draw"
    $("RenderTime").textContent="—"
    $("Resolution").textContent=active?"Preparing settled frame":"Orthogonal CPU slice"
    $("Stage").dataset.resolutionMode=active?"pending":"cpu"
    stopMotion()
    ready(false)
    update(active?"redraw":"slice")
    nextFocus?.focus()
  }
  function showStyle(active){
    const surface=style==="surface"
    $("Stage").dataset.style=style
    $("Density").setAttribute("aria-pressed",String(!surface))
    $("Surface").setAttribute("aria-pressed",String(surface))
    $("Density").disabled=!volume
    $("Surface").disabled=!volume||!!surfaceError
    $("Surface").title=surfaceError
    $("Level").hidden=!surface
    $("Contour").disabled=surface
    $("TransferLabel").textContent=surface?"Level and appearance":"Transfer function"
    $("ThresholdLabel").textContent=surface?"Surface level":"Minimum visible value"
    $("Backend").textContent=!active?"Canvas 2D · CPU slice":surface?"WebGPU · surface nets":"WebGPU · 3D texture"
    $("Mesh").hidden=!surface||!active
    $("StyleNote").hidden=!surface
    $("StyleNote").textContent=active?
      "The slice traces the same Float32 level as the surface. A clipped edge stays open.":
      "This slice traces the selected level. The lit 3D surface requires WebGPU."
    $("InspectSurface").disabled=!active||!surface||!!inspectionTask||$("Export").disabled
  }
  function setLevel(level){
    contourLevel=style==="surface"?Math.fround(level):level
    $("ContourLevel").value=String(contourLevel)
    if(style==="surface"){
      const [low,high]=volume.range
      $("Threshold").value=String(high>low?Math.round(1000*(contourLevel-low)/(high-low)):0)
    }
  }
  function setStyle(next,level){
    style=next
    if(style==="surface"){
      const [low,high]=volume.range
      $("Contour").checked=true
      $("ContourControls").hidden=false
      setLevel(level!=null&&level>=low&&level<=high?level:sliderTransfer().threshold)
    }
    surfaceCount=undefined
    $("QuadCount").textContent=""
    showStyle(!!gpu&&uploaded===generation)
  }
  function selectStyle(next){
    if(!volume||style===next)return
    stopMotion()
    setStyle(next,$("Contour").checked?contourLevel:undefined)
    route(volume.which)
    update("redraw")
  }
  $("Density").onclick=()=>selectStyle("ray_march")
  $("Surface").onclick=()=>selectStyle("surface")
  $("InspectSurface").onclick=async()=>{
    if(inspectionTask||$("InspectSurface").disabled||!gpu||style!=="surface")return
    const task=inspectionTask={},current=generation,version=drawVersion
    $("InspectSurface").disabled=true
    try{
      const result=await gpu.inspectSurface()
      if(!result||closed||current!==generation||version!==drawVersion||style!=="surface")return
      surfaceCount={...result,level:contourLevel}
      $("QuadCount").textContent=integer(result.quads)+" quads before clipping"
    }catch(error){
      if(current===generation&&version===drawVersion)status(error.message,true)
    }finally{
      if(inspectionTask===task)inspectionTask=undefined
      if(!closed){
        updateTraffic()
        $("InspectSurface").disabled=!gpu||style!=="surface"||$("Export").disabled
      }
    }
  }
  function metadata(){
    const label=volume.data_kind==="synthetic"?"Synthetic scalar field":
      volume.data_kind==="observed"?"Reported observations":"Data kind unspecified"
    $("Kind").textContent=label
    $("Title").textContent=volume.title
    $("Provenance").textContent=volume.provenance
    const rows=[
      ["Frame","Local Cartesian XYZ · Z up"],
      ["Grid",volume.dimensions.join(" × ")+" samples"],
      ["Spacing",volume.spacing.map(number).join(" × ")+" "+volume.spatial_units],
      ...volume.extent.map(([lo,hi],i)=>[axes[i]+" sample centres",number(lo)+" to "+number(hi)+" "+volume.spatial_units]),
      ["Sample order","X fastest · Float32 LE"],
      ["Value units",volume.value_units],
      ["Grid identity",volume.recipe.plan.grid],
      ...(volume.which==="plume"&&fieldSource?[["Checked definition",fieldSource]]:[]),
      ["Provenance",volume.provenance],
    ]
    $("Metadata").replaceChildren(...rows.flatMap(([key,value])=>{
      const term=document.createElement("dt"),description=document.createElement("dd")
      term.textContent=key;description.textContent=value
      return [term,description]
    }))
    $("Bytes").textContent=bytes(volume.values.byteLength)
    $("Ingested").textContent=bytes(volume.ingestedBytes)
    $("Readback").textContent="0 B"
    $("Minimum").textContent=number(volume.range[0])+" "+volume.value_units
    $("Maximum").textContent=number(volume.range[1])+" "+volume.value_units
  }
  function sliderTransfer(){
    return volumeTransfer(volume.range,Number($("Threshold").value)/1000,Number($("Opacity").value)/100)
  }
  function transfer(){
    const values=sliderTransfer()
    if(style==="surface")values.threshold=contourLevel
    return values
  }
  function viewState(active){
    return {yaw,pitch,zoom,...transfer(),clip:active&&$("Clip").checked?[axis,index]:null}
  }
  function ready(value){
    $("Stage").dataset.ready=String(value)
    $("Export").disabled=!value
    $("Native").disabled=!value
    $("InspectSurface").disabled=!value||!gpu||uploaded!==generation||style!=="surface"||!!inspectionTask
    $("Share").disabled=!value||volume?.which==="local"
  }
  function clearShare(){
    $("SharedView").hidden=true
    $("ViewAddress").value=""
    $("ShareStatus").textContent=""
  }
  function route(which,retain=false){
    const url=new URL(location.href)
    url.hash="#"+which+(style==="surface"&&which!=="local"?"-surface":"")
    if(!retain||which==="local")url.searchParams.delete("view")
    if(url.href!==location.href)history.replaceState(null,"",url)
    lastRoute=location.href
  }
  function shareState(){
    return {format:"viz-volume-view@1",scene:volume.which,grid:volume.recipe.plan.grid,camera:[yaw,pitch,zoom],
      threshold:Number($("Threshold").value),opacity:Number($("Opacity").value),clip:$("Clip").checked,
      voxel:volumeSlice(volume,axis,index).voxel(...selection),axis,
      ...(style==="surface"?{style}:{}),...(contourWanted?{contour:contourWanted.level}:{})}
  }
  function updateProfileLink(){
    const link=$("StudioProfile"),chart=volumeProfileName(volume?.which)
    link.hidden=!chart
    if(!chart){link.removeAttribute("href");return}
    const base=location.protocol==="file:"||location.pathname.endsWith(".html")?"./viz-lang-Studio.html":"/studio"
    link.href=volumeViewHref(base,shareState(),chart)
    link.textContent="Open "+axes[axis]+" profile in Studio ↗"
  }
  $("Share").onclick=async()=>{
    if(!volume||$("Share").disabled)return
    const file=location.protocol==="file:"
    const base=file?"./viz-lang-Volume.html":location.origin+location.pathname
    const path=volumeViewHref(base,shareState(),volume.which)
    const address=$("ViewAddress")
    address.value=path
    $("SharedView").hidden=false
    $("ShareStatus").textContent=file?"Replay path for adjacent standalone files.":"Share this link to reopen the checked view."
    try{
      await navigator.clipboard.writeText(path)
      if(address.value===path)$("ShareStatus").textContent=file?"Standalone replay path copied.":"View link copied."
    }catch{
      if(address.value===path){address.focus();address.select()}
    }
  }
  function updateTraffic(){
    const counts=gpu?.traffic()??lastTraffic
    $("GpuSubmits").textContent=counts?integer(counts.completed_submits)+" complete / "+integer(counts.submits):"0"
    $("GpuUniforms").textContent=counts?bytes(counts.uniform_upload_bytes):"0 B"
    $("SurfaceAllocation").hidden=!counts?.surface_bytes
    $("SurfaceWork").hidden=!counts?.surface_draws
    $("SurfaceBytes").textContent=bytes(counts?.surface_bytes??0)
    $("SurfacePasses").textContent=integer(counts?.surface_extractions??0)+" / "+integer(counts?.surface_draws??0)
    $("Readback").textContent=bytes(counts?.surface_inspection_bytes??0)
  }
  function setSlice(nextAxis,nextIndex,voxel){
    const bounded=clamp(nextIndex,0,volume.dimensions[nextAxis]-1)
    const movingClip=$("Clip").checked&&(nextAxis!==axis||bounded!==index)
    axis=nextAxis
    index=bounded
    const slice=volumeSlice(volume,axis,index)
    selection=voxel?slice.pixel(voxel):selection??[Math.floor(slice.width/2),Math.floor(slice.height/2)]
    $("Axis").value=String(axis)
    $("Slice").max=String(volume.dimensions[axis]-1)
    $("Slice").value=String(index)
    update(movingClip?"interaction":"slice")
  }
  function selectVoxel(which,next){
    if(!volume||(!next&&which===undefined))return
    const slice=volumeSlice(volume,axis,index)
    const point=selection||[0,0]
    selection=next||[clamp(point[0]+which[0],0,slice.width-1),clamp(point[1]+which[1],0,slice.height-1)]
    update()
  }
  function currentContourPlane(){
    if(contourPlane?.axis!==axis||contourPlane?.index!==index){
      contourPlane={axis,index,plane:volumeContourPlane(volume,axis,index)}
    }
    return contourPlane.plane
  }
  function contourStatus(state,message){
    const status=$("ContourStatus")
    if(status.textContent!==message)status.textContent=message
    status.dataset.state=state
  }
  function contourReplay(){
    return contourWanted&&contourWanted.key===contourResult?.key?contourResult.replay??null:null
  }
  function showContourReplay(){
    const replay=contourReplay()
    $("ContourDownload").disabled=!replay
    $("ContourCommand").hidden=!replay
    $("ContourCommand").value=replay?"viz volume-contours "+replay.input+" "+contourFilename:""
    $("ContourReplayNote").hidden=!replay||volume.which!=="local"
    $("ContourReplaySummary").textContent=replay?
      axes[replay.request.axis]+" slice "+integer(replay.request.index)+" · "+
      number(replay.coordinate)+" "+replay.spatial_units+" · Level "+replay.request.level+" "+replay.value_units:
      "The request becomes available when the current CPU contour is checked."
  }
  function showContourResult(result){
    showContourReplay()
    const count=result.checked.segments.length
    if(count){
      contourStatus("ready",integer(count)+" segments · "+axes[axis]+" = "+
        number(volume.origin[axis]+index*volume.spacing[axis])+" "+volume.spatial_units)
    }else contourStatus("empty","No contour crosses this slice at "+number(result.checked.level)+" "+volume.value_units+".")
  }
  function refreshContour(){
    const level=$("Contour").checked?contourLevel:undefined
    if(level===undefined){
      if(contourWanted){
        contourWanted=undefined
        showContourReplay()
      }
      return
    }
    const key=generation+":"+axis+":"+index+":"+level
    if(contourWanted?.key===key)return
    contourWanted={key,axis,index,level}
    if(contourResult?.key===key&&contourResult.checked)showContourResult(contourResult)
    else{
      if(contourResult?.key===key)contourResult=undefined
      showContourReplay()
      contourStatus("pending","Checking contour…")
    }
  }
  async function checkContour(){
    const next=contourWanted
    if(!next||contourBusy||contourResult?.key===next.key)return
    const work=contourWork
    contourBusy=true
    try{
      const rt=await runtime
      if(closed||next!==contourWanted)return
      const {values,range,...plane}=currentContourPlane()
      const start=performance.now()
      work.requests++
      const checked=await rt.contours({...plane,level:next.level},values)
      const ms=performance.now()-start
      work.completions++
      if(closed||next!==contourWanted){work.discarded++;return}
      const replay=await volumeContourReplay(volume,volume.recipe.plan.grid,volume.which,next.axis,next.index,checked)
      if(closed||next!==contourWanted){work.discarded++;return}
      contourResult={key:next.key,checked,ms,bytes:values.byteLength,replay}
      showContourResult(contourResult)
    }catch(error){
      if(!closed&&next===contourWanted){
        contourResult={key:next.key,error:error.message}
        contourStatus("error",error.message)
      }
    }finally{
      contourBusy=false
      if(!closed&&contourWanted&&contourWanted.key!==contourResult?.key)schedule()
      if(!closed&&next===contourWanted){sliceDirty=true;schedule()}
    }
  }
  function chooseContourLevel(level){
    if(style==="surface"&&(Math.fround(level)<volume.range[0]||Math.fround(level)>volume.range[1])){
      $("ContourLevel").value=String(contourLevel)
      contourStatus("error","Choose a surface level inside the grid range, in "+volume.value_units+".")
      return
    }
    const changed=style==="surface"&&contourLevel!==Math.fround(level)
    setLevel(level)
    update(changed?"redraw":"slice")
  }
  function midpointContour(){
    const [low,high]=currentContourPlane().range
    return low+(high-low)/2
  }
  function commitContourLevel(){
    const control=$("ContourLevel")
    if(!Number.isFinite(control.valueAsNumber)||!control.validity.valid){
      control.value=String(contourLevel)
      contourStatus("error","Enter a finite level within ±10¹⁸ "+volume.value_units+".")
      return
    }
    chooseContourLevel(control.valueAsNumber)
    if($("ContourStatus").dataset.state!=="error"&&contourResult?.key===contourWanted?.key&&contourResult?.checked)showContourResult(contourResult)
  }
  function setContourEnabled(){
    const enabled=$("Contour").checked
    $("ContourControls").hidden=!enabled
    if(enabled)chooseContourLevel(contourLevel??midpointContour())
    else update()
  }
  function update(change="slice"){
    if(!volume)return
    clearShare()
    refreshContour()
    const control=transfer()
    const position=volume.origin[axis]+volume.spacing[axis]*index
    $("SlicePosition").textContent=axes[axis]+" "+number(position)+" "+volume.spatial_units
    $("Slice").setAttribute("aria-valuetext",axes[axis]+" index "+index+", "+number(position)+" "+volume.spatial_units)
    $("ThresholdValue").textContent=number(control.threshold)+" "+volume.value_units
    $("Threshold").setAttribute("aria-valuetext",$("ThresholdValue").textContent)
    $("Level").textContent=$("ThresholdValue").textContent
    if(surfaceCount&&!Object.is(surfaceCount.level,control.threshold)){
      surfaceCount=undefined
      $("QuadCount").textContent=""
    }
    $("OpacityValue").textContent=Math.round(control.opacity*100)+"%"
    const indices=volumeSlice(volume,axis,index).voxel(...selection)
    const coords=voxelCoordinates(volume,indices).map((value,i)=>axes[i]+" "+number(value))
    const value=sampleVoxel(volume,...indices)
    $("Voxel").textContent=number(value)+" "+volume.value_units+" · "+coords.join(", ")+" "+volume.spatial_units
    sliceDirty=true
    if(change==="interaction")interact()
    else{
      updateProfileLink()
      if(change==="redraw")queueDraw()
      else schedule()
    }
  }
  function schedule(){
    if(frame||closed)return
    frame=requestAnimationFrame(()=>{
      frame=0
      if(!volume)return
      const active=gpu&&uploaded===generation
      const view=viewState(active)
      void checkContour()
      column.update()
      if(sliceDirty){
        sliceDirty=false
        const contour=contourWanted?.key===contourResult?.key?contourResult?.checked:undefined
        const data=sliceRenderers[active?0:1].draw(volume,axis,index,view,selection,contour)
        sliceStats={...data,draws:(sliceStats?.draws??0)+1}
        $("CpuTime").textContent=number(data.ms)+" ms"
        if(!active){
          $("RenderTime").textContent=number(data.ms)+" ms"
          updateTraffic()
          ready(true)
        }
      }
      if(!active||!gpuDirty||rendering)return
      gpuDirty=false
      rendering=true
      const current=generation,version=drawVersion,renderer=gpu,interactive=moving
      const inspect=volumeSlice(volume,axis,index).voxel(...selection)
      const requestedStyle=style
      renderer.draw(volume.recipe,view,inspect,interactive,requestedStyle).then(stats=>{
        if(stats&&current===generation&&gpu===renderer&&uploaded===current){
          const size=[stats.width,stats.height]
          const mode=interactive?"interactive":"settled"
          if(interactive)lastPreview=size
          else if(version===drawVersion&&!moving)frameStats={...stats,view}
          $("Stage").dataset.resolutionMode=mode
          $("Resolution").textContent=(interactive?"Interactive":"Settled")+" · "+size.join(" × ")
          $("RenderTime").textContent=number(stats.ms)+" ms"
          updateTraffic()
          if(!interactive&&version===drawVersion&&!moving)ready(true)
        }
      }).catch(error=>{
        if(closed||current!==generation||gpu!==renderer)return
        if(error.code==="E_VOLUME_SURFACE"){
          if(requestedStyle!==style||version!==drawVersion)return
          surfaceError=error.message
          selectStyle("ray_march")
          status("Level surface unavailable. Showing the density view. "+surfaceError,true)
        }else showBackend(false,error.message,true)
      }).finally(()=>{
        rendering=false
        if(gpuDirty)schedule()
      })
    })
  }

  function stopMotion(){
    clearTimeout(settleTimer)
    settleTimer=undefined
    moving=false
  }
  function settle(){
    if(!moving||touches.size)return
    stopMotion()
    queueDraw()
  }
  function interact(){
    clearShare()
    updateProfileLink()
    if(gpu&&uploaded===generation){
      moving=true
      clearTimeout(settleTimer)
      settleTimer=setTimeout(settle,160)
      queueDraw()
    }else schedule()
  }
  function queueDraw(){
    gpuDirty=true
    drawVersion++
    ready(false)
    schedule()
  }
  function install(recipe,which,ingestedBytes,linked=[],preset=false){
    const previous=volume
    const current=++generation
    const values=recipe.takeValues()
    volume={...recipe.metadata,values,range:recipe.plan.range,ingestedBytes,recipe,which}
    previous?.recipe.destroy()
    column.reset()
    style="ray_march"
    surfaceError=""
    surfaceCount=undefined
    $("QuadCount").textContent=""
    frameStats=sliceStats=uploadStats=lastPreview=undefined
    delete $("App").dataset.needsFile
    contourPlane=contourWanted=contourResult=contourLevel=selection=undefined
    contourWork={requests:0,completions:0,discarded:0}
    $("Contour").checked=false
    $("ContourControls").hidden=true
    $("ContourLevel").value=""
    $("ContourUnit").textContent="("+volume.value_units+")"
    contourStatus("off","")
    $("ContourReplay").open=false
    showContourReplay()
    metadata()
    dataSelect.value=which
    let view,bad=""
    try{
      if(linked.length) {
        if(linked.length!==1)throw Error("View link must supply a single view.")
        view=parseVolumeView(linked[0],which,recipe.plan.grid,volume.dimensions)
        if(view.style==="surface"&&(view.contour<volume.range[0]||view.contour>volume.range[1]))
          throw Error("The linked surface level is outside this grid.")
      }
    }catch(error){bad=error.message;view=undefined}
    $("Controls").disabled=false
    $("Threshold").value=which==="plume"?"160":"300"
    $("Opacity").value="80"
    $("Clip").checked=false
    yaw=.5;pitch=.28;zoom=1.85
    stopMotion()
    touches.clear()
    const defaults=preset&&!view&&!bad?volumeSurfaceDefaults(which,volume):null
    const normal=view?.axis??defaults?.axis??2
    const voxel=view?.voxel??defaults?.voxel
    setSlice(normal,voxel?.[normal]??Math.round((volume.dimensions[2]-1)*(which==="plume"?.8:.62)),voxel)
    if(view){
      ;[yaw,pitch,zoom]=view.camera
      $("Threshold").value=String(view.threshold)
      $("Opacity").value=String(view.opacity)
      $("Clip").checked=view.clip
      if(view.contour!==undefined){
        $("Contour").checked=true
        $("ContourControls").hidden=false
        setLevel(view.contour)
      }
      if(view.style==="surface")setStyle(view.style,view.contour)
    }else if(defaults){
      ;({yaw,pitch,zoom}=defaults.view)
      $("Opacity").value=String(Math.round(defaults.view.opacity*100))
      setStyle("surface",defaults.view.threshold)
    }
    route(which,!!view)
    showBackend(false,gpuError||"The checked CPU slice is available.")
    $("Upload").textContent="0 B"
    updateTraffic()
    status(bad||integer(values.length)+" checked samples"+(which==="local"?". This file stays in this tab. Use the original JSON to reopen it.":view?". Shared view restored on the checked grid.":""),!!bad)
    gpuJobs=gpuJobs.then(async()=>{
      const renderer=await graphics
      const active=()=>!closed&&renderer===gpu&&current===generation
      if(!renderer||!active())return
      try{
        const info=await renderer.upload(recipe,values,active)
        if(!info||!active())return
        uploadStats=info
        uploaded=current
        $("Upload").textContent=bytes(info.bytes)+" · "+number(info.ms)+" ms"
        showBackend(true)
      }catch(error){
        if(active()){
          showBackend(false,error.message)
          status("The checked CPU slice is available. WebGPU upload failed. "+error.message,true)
        }
      }
    })
  }

  function fileRequired(){
    generation++
    stopMotion()
    touches.clear()
    volume?.recipe.destroy()
    column.reset()
    volume=contourWanted=contourResult=contourPlane=undefined
    showContourReplay()
    updateProfileLink()
    uploaded=-1
    $("App").dataset.needsFile="true"
    route("local")
    clearShare()
    ready(false)
    dataSelect.querySelector('[value="local"]').hidden=false
    dataSelect.value="local"
    $("Kind").textContent="Local scalar field"
    $("Title").textContent="Open a local volume"
    $("Provenance").textContent=""
    $("Metadata").replaceChildren()
    fallback.getContext("2d").clearRect(0,0,fallback.width,fallback.height)
    showBackend(false,"Open the original local JSON to render this scene.")
    $("Controls").disabled=true
    status("This link does not contain a dataset. Choose the original volume JSON to reopen it.")
  }
  function showLoadError(id,error){
    if(id!==request||closed)return
    if(volume)dataSelect.value=volume.which
    status(error.message,true)
  }
  async function choose(which,linked,preset){
    const id=++request
    status("Loading volume…")
    if(which==="local"&&!localInput){fileRequired();return}
    try{
      const rt=await runtime
      if(id!==request||closed)return
      if(which==="strata")strataInput??=decodeVolume(independentData)
      const input=which==="local"?localInput:strataInput
      const recipe=which==="plume"?rt.thermalVolume():await rt.volumeGrid(input.metadata,input.values)
      if(id!==request||closed){recipe.destroy();return}
      install(recipe,which,which==="plume"?0:input.ingestedBytes,linked,preset)
    }catch(error){showLoadError(id,error)}
  }
  dataSelect.onchange=()=>choose(dataSelect.value)
  $("File").onchange=async event=>{
    const [file]=event.target.files
    event.target.value=""
    if(!file)return
    const id=++request
    try{
      if(file.size>volumeFileBytes)throw Error("The volume file exceeds the supported sample budget.")
      const input=decodeVolume(JSON.parse(await file.text()),file.size)
      const rt=await runtime
      if(id!==request||closed)return
      const recipe=await rt.volumeGrid(input.metadata,input.values)
      if(id!==request||closed){recipe.destroy();return}
      localInput=input
      dataSelect.querySelector('[value="local"]').hidden=false
      install(recipe,"local",input.ingestedBytes)
    }catch(error){showLoadError(id,error)}
  }
  function receipt(){
    if(!volume||$("Export").disabled)return null
    const active=Boolean(gpu&&uploaded===generation&&frameStats)
    const view=active?frameStats.view:viewState(false)
    const {recipe}=volume
    const inspect=volumeSlice(volume,axis,index).voxel(...selection)
    // Inspection changes the receipt identity even when the visible GPU frame is unchanged.
    const native=recipe.frame(active?frameStats.plan.size:volumeRaster($("Stage"),false,style),view,inspect,style)
    const {plan,identity}=native
    const contour=contourWanted?.key===contourResult?.key?contourResult:undefined
    return {format:"viz-volume-receipt@1",grid_id:plan.grid,field_id:recipe.field_id??null,checker:recipe.checker,
      request:{viewport:plan.size,view,inspect,...(style==="surface"?{style}:{}),expected_identity:identity},slice:{axis,index},plan,
      contour:contourReplay(),
      column:column.receipt(),
      input:{sample_bytes:volume.values.byteLength,ingested_bytes:volume.ingestedBytes},
      observed:{renderer:active?"webgpu":"canvas2d",cpu_slice:{...sliceStats},
        contours:{enabled:!!contourWanted,...contourWork,
          ...(contourWanted?{level:contourWanted.level,value_units:volume.value_units}:{}),
          ...(contour?.checked?{identity:contour.checked.identity,segments:contour.checked.segments.length,
            checked_ms:contour.ms,input_bytes:contour.bytes}:{}),
          ...(contour?.error?{error:contour.error}:{})},
        ...(style==="surface"?{surface_inspection:active&&surfaceCount?{...surfaceCount}:null}:{}),
        webgpu:{session:gpu?.traffic()??lastTraffic??null,texture_upload:active?uploadStats:null,
          interactive_resolution:lastPreview??null,
          settled_resolution:active?frameStats.plan.size:null,
          queue_complete_draw:active?{ms:frameStats.ms,size:frameStats.plan.size}:null},
        automatic_readback_bytes:0}}
  }
  function downloadJson(filename,data){
    const url=URL.createObjectURL(new Blob([JSON.stringify(data,null,2)+"\n"],{type:"application/json"}))
    const link=document.createElement("a")
    link.href=url
    link.download=filename
    link.click()
    setTimeout(()=>URL.revokeObjectURL(url),1000)
  }
  $("Export").onclick=()=>{
    const report=receipt()
    if(report)downloadJson("volume-receipt.json",report)
  }
  $("Native").onclick=()=>{
    const report=receipt()
    if(report)downloadJson("volume-request.json",report.request)
  }
  $("ContourDownload").onclick=()=>{
    const replay=contourReplay()
    if(replay)downloadJson(contourFilename,replay.request)
  }
  window.vizVolume={receipt}
  addEventListener("pagehide",event=>{
    if(event.persisted)return
    column.destroy()
    closed=true
    stopMotion()
    volume?.recipe.destroy()
    gpu?.destroy()
    void runtime.then(rt=>rt.destroy(),()=>{})
  })
  function chooseRoute(){
    if(location.href===lastRoute)return
    const hash=location.hash.slice(1)
    const preset=["plume-surface","strata-surface"].includes(hash)
    const which=preset?hash.slice(0,-8):hash
    const linked=!which||["plume","strata"].includes(which)?new URLSearchParams(location.search).getAll("view"):[]
    choose(which==="strata"||which==="local"?which:"plume",linked,preset)
  }
  window.addEventListener("hashchange",chooseRoute)
  window.addEventListener("popstate",chooseRoute)

  $("Axis").onchange=()=>{
    const next=Number($("Axis").value)
    const voxel=volumeSlice(volume,axis,index).voxel(...selection)
    setSlice(next,voxel[next],voxel)
  }
  $("Contour").onchange=setContourEnabled
  $("ContourLevel").onchange=commitContourLevel
  $("ContourLevel").onkeydown=event=>{
    if(event.key!=="Enter"||event.altKey||event.ctrlKey||event.metaKey)return
    event.preventDefault()
    commitContourLevel()
  }
  $("ContourMidpoint").onclick=()=>chooseContourLevel(midpointContour())
  $("ContourVoxel").onclick=()=>chooseContourLevel(sampleVoxel(volume,...volumeSlice(volume,axis,index).voxel(...selection)))
  $("Slice").oninput=()=>setSlice(axis,Number($("Slice").value))
  $("Threshold").oninput=()=>{
    if(style==="surface")setLevel(sliderTransfer().threshold)
    update("interaction")
  }
  for(const id of ["Opacity","Clip"])$(id).oninput=()=>update("interaction")
  ;[sliceCanvas,fallback].forEach((canvas,i)=>{
    canvas.onclick=event=>{
      const pick=sliceRenderers[i].pick(event)
      if(pick)selectVoxel(undefined,pick)
    }
    canvas.onkeydown=event=>{
      if(event.altKey||event.ctrlKey||event.metaKey||!event.key.startsWith("Arrow"))return
      event.preventDefault()
      selectVoxel([(event.key==="ArrowRight")-(event.key==="ArrowLeft"),
        (event.key==="ArrowDown")-(event.key==="ArrowUp")])
    }
  })

  function orbit(dx,dy){
    yaw=(yaw+dx)%(Math.PI*2)
    pitch=clamp(pitch+dy,-1.45,1.45)
    interact()
  }
  function zoomBy(factor){
    zoom=clamp(zoom*factor,.72,2.2)
    interact()
  }
  function reset(){
    yaw=.5;pitch=.28;zoom=1.85
    interact()
  }
  $("Reset").onclick=reset
  $("ZoomIn").onclick=()=>zoomBy(1.18)
  $("ZoomOut").onclick=()=>zoomBy(1/1.18)
  function gap(){
    const [a,b]=[...touches.values()]
    return Math.max(1,Math.hypot(a[0]-b[0],a[1]-b[1]))
  }
  gpuCanvas.onpointerdown=event=>{
    if(event.button!==0||touches.size>=2)return
    gpuCanvas.focus({preventScroll:true})
    gpuCanvas.setPointerCapture(event.pointerId)
    touches.set(event.pointerId,[event.clientX,event.clientY])
  }
  gpuCanvas.onpointermove=event=>{
    const before=touches.get(event.pointerId)
    if(!before)return
    const oldGap=touches.size===2?gap():0
    touches.set(event.pointerId,[event.clientX,event.clientY])
    if(oldGap)zoomBy(gap()/oldGap)
    else orbit((event.clientX-before[0])*.009,(event.clientY-before[1])*.008)
  }
  gpuCanvas.onpointerup=gpuCanvas.onpointercancel=gpuCanvas.onlostpointercapture=event=>{
    if(touches.delete(event.pointerId)&&!touches.size)settle()
  }
  gpuCanvas.onkeydown=event=>{
    if(event.altKey||event.metaKey||event.ctrlKey)return
    const key=event.key
    if(key==="Home")reset()
    else if(key==="+"||key==="=")zoomBy(1.18)
    else if(key==="-")zoomBy(1/1.18)
    else if(key.startsWith("Arrow"))orbit(.12*((key==="ArrowRight")-(key==="ArrowLeft")),
      .12*((key==="ArrowDown")-(key==="ArrowUp")))
    else return
    event.preventDefault()
  }
  new ResizeObserver(()=>{sliceDirty=true;queueDraw()}).observe($("Stage"))
  chooseRoute()
})()
