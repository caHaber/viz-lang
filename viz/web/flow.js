import {createRuntime,showWebGPUError} from "./engine.js"
import {flowBox,flowDt,flowLimit,flowTrailSlots} from "./flow-data.js"
import {createFlowGpu} from "./flow-render.js"
import {parseFlowReplay,flowSeedRecipe,flowReplaySeedCount,flowProfileRequest,flowTrackHref,flowReplayHref} from "./studio-flow.js"

;(()=>{
  const source=/*FLOW_SOURCE*/""
  const get=name=>document.getElementById("flow"+name)
  const overlay=get("Overlay"),stage=get("Stage")
  const gpuCanvas=get("Gpu")
  const runtime=createRuntime(wasmBytes())
  const reducedMotion=matchMedia("(prefers-reduced-motion: reduce)")
  const cache=new Map()
  const gallery=get("Gallery")
  if(location.protocol==="file:"){gallery.textContent="Studio";gallery.href="./viz-lang-Studio.html"}
  else if(location.pathname.endsWith(".html"))gallery.href="./examples.html"
  const controls=["Play","Step","Reset","Release","Phase","Seed","X","Y"].map(get)
  const status=message=>{get("Status").textContent=message}
  const previewSteps=60,seedCount=flowReplaySeedCount
  let job=Promise.resolve(),generation=0,rendering=false,animation=0,playing=false,overlayReady=false
  let field="gyre",renderer,ctx,checked,seeds,target,phase=0,tick=0,lastMs=NaN,frames=0
  let cursor=[.45,.55],selected=0,reference,inspectedSeed,fieldId,lastRoute,runtimeApi,seedHash
  const label=(value,digits=3)=>Number(value).toFixed(digits)
  const coords=point=>point?point.map(value=>label(value)).join(", "):"—"
  const initial=()=>inspectedSeed
  const backend=()=>renderer?"webgpu":undefined
  const synchronize=()=>{
    get("Play").textContent=playing?"Pause":"Play"
    get("Play").setAttribute("aria-pressed",String(playing))
    get("PhaseValue").textContent=label(get("Phase").value,2)+" s"
    get("Time").textContent=renderer?"t = "+label(phase+tick*flowDt)+" s":"—"
    get("SeedValue").textContent=String(selected+1)
    const exportable=!!renderer&&!!fieldId&&!playing&&stage.dataset.ready==="true"
    get("Share").disabled=get("Export").disabled=get("Track").disabled=!exportable
  }
  function clearShare(){
    get("SharedReplay").hidden=true
    get("ReplayAddress").value=""
    get("ShareStatus").textContent=""
  }
  function route(which,retain=false){
    const url=new URL(location.href)
    url.hash=which==="cell"?"#cell":""
    if(!retain)url.searchParams.delete("view")
    if(url.href!==location.href)history.replaceState(null,"",url)
    lastRoute=location.href
  }
  function replay(){
    return {format:"viz-flow-replay@1",field,id:fieldId,phase,steps:tick,release:target??null,seed:selected,seed_sha256:seedHash}
  }
  function report(){
    if(!renderer||get("Export").disabled||!reference)return null
    const seed=flowSeedRecipe(target)
    const request=tick>0?{seed,history:flowTrailSlots,viewport:[640,320],steps:tick,start_s:phase,dt_s:flowDt,
      selected_seed:selected,expected_seed_sha256:seedHash}:null
    return {format:"viz-flow-receipt@1",replay:replay(),request,seed_sha256:seedHash,units:{position:"m",time:"s",speed:"m/s"},
      frame:"local Cartesian, X right, Y up",components:[flowFields[field].u,flowFields[field].v],
      workload:{dt_s:flowDt,domain:[[0,2],[0,1]],seed_recipe:seed,rendered_particles:renderer.count},
      reference:{precision:"f64",seed:initial(),point:reference.point,midpoint_speed:reference.speed,path:reference.path},
      observed:{renderer:backend(),...renderer.stats,automatic_readback_bytes:0}}
  }
  get("Export").onclick=()=>{
    const receipt=report()
    if(!receipt)return
    const url=URL.createObjectURL(new Blob([JSON.stringify(receipt,null,2)+"\n"],{type:"application/json"}))
    const link=document.createElement("a")
    link.href=url
    link.download="flow-replay.json"
    link.click()
    setTimeout(()=>URL.revokeObjectURL(url),1000)
  }
  get("Share").onclick=async()=>{
    if(get("Share").disabled)return
    const file=location.protocol==="file:"
    const base=file?"./viz-lang-Flow.html":location.origin+location.pathname
    const address=get("ReplayAddress")
    const path=flowReplayHref(base,replay())
    address.value=path
    get("SharedReplay").hidden=false
    get("ShareStatus").textContent=file?"Replay path for adjacent standalone files.":"Share this link to reopen the paused release."
    try{
      await navigator.clipboard.writeText(path)
      if(address.value===path)get("ShareStatus").textContent=file?"Standalone replay path copied.":"Replay link copied."
    }catch{
      if(address.value===path){address.focus();address.select()}
    }
  }
  get("Track").onclick=()=>{
    if(get("Track").disabled)return
    try{
      const state=replay()
      const profile=runtimeApi.flowProfile(flowProfileRequest(state))
      const base=location.protocol==="file:"||location.pathname.endsWith(".html")?"./viz-lang-Studio.html":"/studio"
      location.assign(flowTrackHref(base,state,profile.identity))
    }catch(error){
      status(error.message)
    }
  }
  function drawOverlay(){
    if(!ctx||!renderer||!overlayReady)return
    const {width,height}=overlay.getBoundingClientRect()
    if(!width||!height)return
    const dpr=Math.min(2,devicePixelRatio)
    overlay.width=Math.round(width*dpr)
    overlay.height=Math.round(height*dpr)
    ctx.setTransform(dpr,0,0,dpr,0,0)
    const box=flowBox(width,height)
    const px=x=>box.x+x*box.width/2,py=y=>box.y+(1-y)*box.height
    ctx.strokeStyle="#a3cfcc38";ctx.fillStyle="#b5d5d4";ctx.font="11px system-ui"
    ctx.lineWidth=1;ctx.beginPath()
    for(let i=0;i<=4;i++){
      const x=i/2
      ctx.moveTo(px(x),py(0));ctx.lineTo(px(x),py(1))
      ctx.textAlign="center";ctx.fillText(String(x),px(x),py(0)+16)
    }
    for(let i=0;i<=2;i++){
      const y=i/2
      ctx.moveTo(px(0),py(y));ctx.lineTo(px(2),py(y))
      ctx.textAlign="right";ctx.fillText(String(y),px(0)-5,py(y)+4)
    }
    ctx.stroke()
    ctx.textAlign="right";ctx.fillText("x (m)",px(2),py(1)-8)
    ctx.textAlign="left";ctx.fillText("y (m)",px(0),py(1)-8)
    if(reference){
      ctx.strokeStyle="#fff2c6";ctx.lineWidth=2;ctx.beginPath()
      for(const [i,[x,y]] of reference.path.entries()){
        if(i===0)ctx.moveTo(px(x),py(y));else ctx.lineTo(px(x),py(y))
      }
      ctx.stroke()
      ctx.fillStyle="#fff2c6";ctx.beginPath()
      ctx.arc(px(reference.point[0]),py(reference.point[1]),3.5,0,2*Math.PI);ctx.fill()
    }
    const [x,y]=cursor
    ctx.strokeStyle="#99e8dc";ctx.lineWidth=1.5;ctx.beginPath()
    ctx.moveTo(px(x)-7,py(y));ctx.lineTo(px(x)+7,py(y))
    ctx.moveTo(px(x),py(y)-7);ctx.lineTo(px(x),py(y)+7);ctx.stroke()
  }
  function inspectSeed(){
    const seed=initial()
    if(seed&&tick){
      const sampled=checked.advance([seed],0,tick,phase)
      const last=sampled.length-3
      const path=tick<flowTrailSlots?[seed]:[]
      for(let offset=Math.max(0,tick-flowTrailSlots)*3;offset<sampled.length;offset+=3){
        path.push([sampled[offset],sampled[offset+1]])
      }
      reference={point:[sampled[last],sampled[last+1]],speed:sampled[last+2],path}
    }else{
      reference=seed?{point:seed,speed:0,path:[seed]}:undefined
    }
    get("Start").textContent=coords(seed)
    get("Position").textContent=coords(reference?.point)
    const speed=reference&&Math.hypot(...checked.velocity(...reference.point,phase+tick*flowDt))
    get("Speed").textContent=reference?label(speed):"—"
    synchronize()
    drawOverlay()
  }
  function announceSeed(){
    if(playing||stage.dataset.ready!=="true"||!reference)return
    get("SeedAnnouncement").textContent="Seed "+label(selected+1,0)+". Position "+
      get("Position").textContent+" metres. Speed "+get("Speed").textContent+" metres per second."
  }
  function metrics(){
    const stats=renderer.stats
    get("Metrics").textContent=renderer.count+" particles · "+stats.storageBytes.toLocaleString()+" B resident storage · "+
      stats.uniformBytes+" B uniform allocation · "+stats.seedUpload.toLocaleString()+" B cumulative seed upload · "+
      stats.uniformUpload.toLocaleString()+" B cumulative uniform writes · 0 B automatic readback · "+
      stats.inspection+" B explicit device inspection · "+label(lastMs,1)+" ms last encode and queue completion."
  }
  async function draw(steps,token){
    if(token!==generation||!renderer)return
    const count=Math.min(steps,flowLimit-tick)
    stage.dataset.ready="false"
    synchronize()
    if(count)clearShare()
    const active=renderer
    let elapsed
    try{elapsed=await active.draw(tick,count,phase)}
    catch(error){failWebGPU(token,error.message);return}
    if(token!==generation||renderer!==active)return
    lastMs=elapsed
    tick+=count
    if(tick>=flowLimit){
      setPlaying(false)
      status("Reached the 30 s release window. Reset or release a new cluster to continue.")
    }
    frames++
    overlayReady=true
    inspectSeed()
    metrics()
    stage.dataset.ready="true"
    synchronize()
  }
  function schedule(operation){
    const token=generation
    job=job.then(operation).catch(error=>{
      if(token!==generation)return
      setPlaying(false)
      status(error.message)
    })
    return job
  }
  function refreshSeed(){
    inspectedSeed=Array.from(seeds.subarray(2*selected,2*selected+2))
    get("SeedContext").textContent=selected<renderer.count?
      "Checked Wasm trajectory":"Checked Wasm trajectory · outside the "+renderer.count+" rendered seeds"
  }
  async function reset(to,warm,token,prepared){
    if(token!==generation||!renderer)return
    target=to
    tick=0
    phase=Number(get("Phase").value)
    clearShare()
    const checkedSeeds=prepared??runtimeApi.flowSeeds(flowSeedRecipe(target))
    seeds=checkedSeeds.points
    seedHash=checkedSeeds.sha256
    const clocks=Float32Array.from(runtimeApi.flowClock(phase,flowDt,flowLimit).steps.flat())
    renderer.reset(seeds.subarray(0,2*renderer.count),clocks)
    refreshSeed()
    await draw(warm,token)
  }
  function setPlaying(value){
    playing=Boolean(value&&renderer&&tick<flowLimit)
    if(playing)clearShare()
    if(!playing&&animation){cancelAnimationFrame(animation);animation=0}
    if(playing&&!animation&&!rendering)animation=requestAnimationFrame(advance)
    synchronize()
  }
  function advance(){
    animation=0
    if(!playing||rendering)return
    const token=generation
    rendering=true
    schedule(()=>playing?draw(2,token):undefined).finally(()=>{
      rendering=false
      if(playing&&!animation)animation=requestAnimationFrame(advance)
    })
  }
  function install(next){
    renderer=next
    if(!stage.contains(gpuCanvas))stage.replaceChildren(gpuCanvas,overlay)
    ctx=overlay.getContext("2d")
    if(!ctx)throw Error("Flow annotations are unavailable.")
    stage.dataset.backend="webgpu"
    gpuCanvas.hidden=false
    get("Seed").max=String(seedCount)
    get("Seed").value=String(selected+1)
    get("Mode").textContent="WebGPU · "+renderer.count.toLocaleString()+" resident particles"
  }
  function failWebGPU(token,reason){
    if(token!==generation)return
    const moveFocus=document.activeElement===overlay
    generation++
    setPlaying(false)
    renderer?.destroy()
    renderer=ctx=reference=inspectedSeed=fieldId=seeds=seedHash=undefined
    overlayReady=false
    lastMs=NaN
    clearShare()
    overlay.inert=true
    delete stage.dataset.backend
    stage.dataset.ready="false"
    controls.forEach(control=>{control.disabled=true})
    get("Mode").textContent="WebGPU unavailable"
    get("Contract").textContent=""
    get("Metrics").textContent=""
    get("SeedAnnouncement").textContent=""
    get("SeedContext").textContent=""
    for(const id of ["Start","Position","Speed"])get(id).textContent="—"
    status("")
    showWebGPUError(stage,reason)
    synchronize()
    if(moveFocus)get("Field").focus({preventScroll:true})
  }
  async function compile(rt,which){
    if(!cache.has(which)){
      const {u,v}=flowFields[which]
      const names=[u,v]
      const kernels=await Promise.all(names.map(name=>rt.std.wasm.compile(source,name)))
      const velocity=(x,y,t)=>kernels.map(kernel=>kernel.invoke(x,y,t))
      const program=rt.flowField(source,{u,v})
      const advance=(positions,start_tick,steps,phase)=>rt.flowCanvas({
        positions,start_tick,steps,phase,field:which,expected_field:program.id,
      })
      cache.set(which,{velocity,advance,program})
    }
    return cache.get(which)
  }
  function choose(which,linked=[]){
    const token=++generation
    const info=flowFields[which]
    field=which
    fieldId=undefined
    clearShare()
    setPlaying(false)
    stage.dataset.ready="false"
    overlayReady=false
    overlay.inert=true
    controls.forEach(control=>{control.disabled=true})
    get("Field").value=which
    get("Title").textContent=info.title
    get("Provenance").textContent=info.provenance
    get("Phase").value="0"
    get("Mode").textContent="Compiling the checked field…"
    status("")
    schedule(async()=>{
      if(token!==generation)return
      renderer?.destroy()
      renderer=undefined
      const rt=runtimeApi??=await runtime
      if(token!==generation)return
      if(!navigator.gpu){failWebGPU(token,"WebGPU is unavailable here.");return}
      checked=await compile(rt,which)
      if(token!==generation)return
      const {program}=checked
      fieldId=program.id
      let restored,prepared,invalid=""
      try{
        if(linked.length){
          if(linked.length!==1)throw Error("Replay link must supply a single view.")
          const candidate=parseFlowReplay(linked[0],which,fieldId,flowLimit)
          const input=rt.flowSeeds(flowSeedRecipe(candidate.release))
          if(input.sha256!==candidate.seed_sha256)throw Error("Replay seed fingerprint differs from the checked release.")
          restored=candidate
          prepared=input
        }
      }catch(error){invalid=error.message}
      route(which,!!restored)
      selected=restored?.seed??0
      get("Phase").value=String(restored?.phase??0)
      const releasePoint=restored?.release??undefined
      target=releasePoint
      const warm=restored?.steps??previewSteps
      try{
        const next=await createFlowGpu(gpuCanvas,rt,program,seedCount,reason=>failWebGPU(token,reason))
        if(token!==generation){next.destroy();return}
        get("Contract").textContent="Checked device plan "+program.id+
          " · "+program.precision+" · checked coordinate advance "+program.advance.id+
          " · selected seed inspection replays checked Wasm in f64."
        install(next)
        mark(...(releasePoint??[.45,.55]))
        await reset(releasePoint,warm,token,prepared)
        if(token!==generation)return
        overlay.inert=false
        controls.forEach(control=>{control.disabled=false})
      }catch(error){
        failWebGPU(token,error.message)
        return
      }
      if(token===generation&&(invalid||restored))status(invalid||"Paused replay restored.")
    })
  }

  function mark(x,y){
    if(![x,y].every(Number.isFinite))return false
    cursor=[Math.max(0,Math.min(2,x)),Math.max(0,Math.min(1,y))]
    get("X").value=label(cursor[0],2)
    get("Y").value=label(cursor[1],2)
    drawOverlay()
    return true
  }
  function release(point){
    if(!renderer)return
    setPlaying(false)
    const token=generation
    selected=0
    get("Seed").value="1"
    schedule(async()=>{
      await reset(point,0,token)
      if(token===generation)status("Released at "+coords(point)+" m.")
    })
  }
  function togglePlaying(){
    const pause=playing
    setPlaying(!playing)
    if(pause){
      const token=generation
      schedule(()=>{if(token===generation)announceSeed()})
    }
  }
  get("Play").addEventListener("click",togglePlaying)
  get("Step").addEventListener("click",()=>{
    setPlaying(false)
    const token=generation
    schedule(async()=>{
      await draw(1,token)
      if(token===generation)announceSeed()
    })
  })
  get("Reset").addEventListener("click",()=>{
    setPlaying(false)
    const token=generation
    status("")
    schedule(()=>reset(undefined,previewSteps,token))
  })
  get("Field").addEventListener("change",event=>choose(event.target.value))
  get("Phase").addEventListener("input",synchronize)
  get("Phase").addEventListener("change",()=>{
    setPlaying(false)
    const token=generation
    schedule(()=>reset(target,0,token))
  })
  get("Seed").addEventListener("input",event=>{
    if(!renderer||!seeds)return
    selected=Number(event.target.value)-1
    clearShare()
    refreshSeed()
    inspectSeed()
    announceSeed()
  })
  get("Release").addEventListener("click",()=>{
    if(!renderer)return
    const x=get("X").valueAsNumber,y=get("Y").valueAsNumber
    if(!(x>=0&&x<=2&&y>=0&&y<=1)){
      status("Enter X between 0 and 2 m and Y between 0 and 1 m.")
      return
    }
    mark(x,y)
    release(cursor)
  })
  overlay.addEventListener("click",event=>{
    if(!renderer||overlay.inert||event.detail===0)return
    const rect=overlay.getBoundingClientRect()
    const box=flowBox(rect.width,rect.height)
    const x=(event.clientX-rect.left-box.x)*2/box.width
    const y=1-(event.clientY-rect.top-box.y)/box.height
    if(x<0||x>2||y<0||y>1)return
    mark(x,y);release(cursor)
  })
  overlay.addEventListener("keydown",event=>{
    if(!renderer||overlay.inert||event.altKey||event.ctrlKey||event.metaKey)return
    const vectors={ArrowLeft:[-1,0],ArrowRight:[1,0],ArrowUp:[0,1],ArrowDown:[0,-1]}
    const direction=vectors[event.key]
    if(direction){
      event.preventDefault()
      const step=event.shiftKey ? 0.1 : 0.025
      mark(cursor[0]+direction[0]*step,cursor[1]+direction[1]*step)
      status("Release marker at "+coords(cursor)+" m.")
    }else if(event.key==="Enter"){
      event.preventDefault()
      release(cursor)
    }else if(event.key===" "){
      event.preventDefault()
      togglePlaying()
    }
  })
  function chooseRoute(){
    if(location.href===lastRoute)return
    const {hash,search}=location
    choose(hash==="#cell"?"cell":"gyre",!hash||hash==="#cell"?new URLSearchParams(search).getAll("view"):[])
  }
  addEventListener("hashchange",chooseRoute)
  addEventListener("popstate",chooseRoute)
  reducedMotion.addEventListener("change",event=>{if(event.matches)setPlaying(false)})
  document.addEventListener("visibilitychange",()=>{if(document.hidden)setPlaying(false)})
  new ResizeObserver(()=>{
    drawOverlay()
    if(renderer&&!playing){
      const token=generation
      schedule(()=>draw(0,token))
    }
  }).observe(stage)
  get("Source").textContent=source
  window.vizFlow={
    receipt:report,
    get snapshot(){return {field,phase,tick,playing,target,selected,seed:initial(),reference,backend:renderer&&backend(),
      count:renderer?.count,stats:renderer&&{...renderer.stats},lastMs,frames}},
    inspectDevice(index,age){
      const active=renderer
      if(!active?.inspect)return Promise.reject(Error("WebGPU is unavailable."))
      return job.then(()=>{
        if(renderer!==active)throw Error("Flow view changed before inspection.")
        return active.inspect(index,age)
      }).then(result=>{
        if(renderer!==active)throw Error("Flow view changed before inspection.")
        return result
      }).finally(()=>{if(renderer===active)metrics()})
    },
    inspectGuard(){
      const active=renderer
      if(!active?.inspectGuard)return Promise.reject(Error("WebGPU is unavailable."))
      return job.then(()=>{
        if(renderer!==active)throw Error("Flow view changed before inspection.")
        return active.inspectGuard()
      }).then(result=>{
        if(renderer!==active)throw Error("Flow view changed before inspection.")
        return result
      }).finally(()=>{if(renderer===active)metrics()})
    },
  }
  chooseRoute()
})()
