import {createRuntime} from "./engine.js"
import {flightFileLimit,flightDot,flightPose,flightCamera,flightModelCamera,flightFaceNormal,publicFlightScenes,publicFlightStudies} from "./instruments-scene.js"

import {linkedTime} from "./timeline.js"

;(async()=>{
  const embeddedGlb=/*GLB*/""
  const {coastal,basin}=publicFlightScenes()
  const $=id=>document.getElementById(id)
  const workspace=document.querySelector(".workspace")
  const instruments=[...workspace.querySelectorAll(".instrument")]
  const compact=matchMedia("(max-width:850px)")
  const time=$("timeline"),profile=$("profile"),cursor=$("cursor"),dot=$("cursorDot")
  const clamp=(value,low,high)=>Math.max(low,Math.min(high,value))
  const signed=value=>(value>=0?"+":"")+value
  const foot=.3048,knots=3600/1852
  const radians=Math.PI/180
  const profileBox={left:62,right:890,top:14,bottom:154}
  const chartX=p=>profileBox.left+(profileBox.right-profileBox.left)*p
  const chartY=height=>profileBox.bottom-(height-low)*(profileBox.bottom-profileBox.top)/(high-low)
  const format=(n,digits=0)=>n.toLocaleString("en-US",{maximumFractionDigits:digits,minimumFractionDigits:digits})
  const degrees=n=>format((Math.round(n*10)%3600)/10,1)+"°"
  const pigments=["#397b78","#d5764d","#e4b75d","#294e53","#8ca99a","#c97d55","#5b827c","#d9b95e"]
  let canvas=$("flight"),renderer,mesh,frame
  let progress=Number(time.value)/1000,initialProgress
  let yaw,pitch,zoom
  let scrubPointer,drag
  let scene,current,localScene,low,high,trackX,trackY,lastRoute
  let runtime
  try{runtime=await createRuntime(wasmBytes())}
  catch(error){
    $("renderer").textContent="RUNTIME UNAVAILABLE"
    $("flightFileStatus").textContent=error.message
    return
  }

  const gallery=$("gallery"),placement=$("placedMesh"),study=$("flightStudy")
  const notes=$("flightNotes")
  const motionPath=location.protocol==="file:"||location.pathname.endsWith(".html")?"./viz-lang-Motion.html":"/motion"
  const studioPath=location.protocol==="file:"||location.pathname.endsWith(".html")?"./viz-lang-Studio.html":"/studio"
  if(location.protocol==="file:"){
    gallery.href="./viz-lang-Studio.html"
    gallery.textContent="Studio"
  }else if(location.pathname.endsWith(".html"))gallery.href="./index.html"
  if(location.protocol==="file:"||location.pathname.endsWith(".html"))
    placement.href="./viz-lang-Atlas.html#placement"

  for(let i=0;i<=8;i++){
    const a=(-140+i*35)*Math.PI/180
    const line=document.createElementNS("http://www.w3.org/2000/svg","line")
    for(const [key,value] of Object.entries({
      x1:90+Math.sin(a)*61,y1:96-Math.cos(a)*61,x2:90+Math.sin(a)*67,y2:96-Math.cos(a)*67,
    }))line.setAttribute(key,value)
    $("speedTicks").append(line)
  }

  function installScene(description,which,linked){
    // Check the replacement first. A bad import leaves the visible scene live.
    const next=runtime.flightScene(description)
    scene?.destroy()
    scene=next
    if(which==="local")localScene=description
    $("flightPlanChart").value=publicFlightStudies[which]?.chart??
      (scene.frame.id==="local_ned"?"basin_path":"coastal_speed")
    const selection=$("flightScenario")
    selection.querySelector('[value="local"]').hidden=!localScene
    selection.value=which
    const url=new URL(location.href)
    url.hash=which==="basin"?"#basin":""
    if(linked==null)url.searchParams.delete("t")
    if(url.href!==location.href)history.replaceState(null,"",url)
    lastRoute=location.href
    workspace.dataset.ready="false"
    workspace.dataset.scene=which
    $("flightTitle").textContent=scene.title
    $("flightProvenance").textContent=scene.provenance.source+" · "+scene.provenance.license
    document.querySelector(".status").textContent=scene.provenance.kind==="synthetic"?"Synthetic research flight":"Observed flight data"
    $("frameLabel").textContent=scene.frame.id==="local_ned"?"Local NED → ENU":"Local ENU"
    $("frameDetails").textContent=scene.frame.origin+". "+
      (scene.frame.id==="local_ned"?"Input N, E, Down in metres → display E, N, Up. ":"Input and display E, N, Up in metres. ")+
      "Height is relative to the local origin. Heading and wind-from are clockwise from grid north. Interpolation is linear with shortest-arc bearings."
    const heights=scene.timeline.map(row=>row.position[2]/foot)
    const unit=10**Math.floor(Math.log10(Math.max(10,(Math.max(...heights)-Math.min(...heights))/2)))
    low=Math.floor(Math.min(0,...heights)/unit)*unit
    high=Math.ceil(Math.max(unit,...heights)/unit)*unit
    $("chartHigh").textContent=format(high)
    $("chartMid").textContent=format((low+high)/2)
    $("chartLow").textContent=format(low)
    $("chartEnd").textContent=$("timelineEnd").textContent=format(scene.duration,scene.duration%1?1:0)+" s"
    drawProfile(heights)
    const east=scene.timeline.map(row=>row.position[0]),north=scene.timeline.map(row=>row.position[1])
    const [e0,e1,n0,n1]=[Math.min(...east),Math.max(...east),Math.min(...north),Math.max(...north)]
    const scale=Math.min(248/Math.max(1,e1-e0),108/Math.max(1,n1-n0))
    trackX=e=>156+(e-(e1+e0)/2)*scale
    trackY=n=>82.5-(n-(n1+n0)/2)*scale
    $("trackLine").setAttribute("d","M"+scene.timeline.map(row=>trackX(row.position[0])+" "+trackY(row.position[1])).join(" L"))
    resetCamera()
    initialProgress=linked??.43
    setProgress(initialProgress)
  }
  function positionProfileCursor(height){
    const x=chartX(progress)
    cursor.setAttribute("x1",x)
    cursor.setAttribute("x2",x)
    dot.setAttribute("cx",x)
    dot.setAttribute("cy",chartY(height))
  }
  function drawProfile(heights=scene.timeline.map(row=>row.position[2]/foot)){
    const width=profile.clientWidth,height=profile.clientHeight
    if(width<100||height<62)return
    profileBox.right=width-12
    profileBox.bottom=height-23
    const {left,right,top,bottom}=profileBox
    profile.setAttribute("viewBox",`0 0 ${width} ${height}`)
    const ticks=[high,(low+high)/2,low]
    const grid=ticks.map(value=>`M${left} ${chartY(value)}H${right}`)
    for(const fraction of [0,.25,.5,.75,1])grid.push(`M${chartX(fraction)} ${top}V${bottom}`)
    $("profileGrid").setAttribute("d",grid.join(" "))
    for(const [i,id] of ["chartHigh","chartMid","chartLow"].entries()){
      $(id).setAttribute("x",left-8)
      $(id).setAttribute("y",chartY(ticks[i]))
    }
    for(const [id,x] of [["chartStart",left],["chartEnd",right]]){
      $(id).setAttribute("x",x)
      $(id).setAttribute("y",height-4)
    }
    const trace=scene.timeline.map((row,i)=>chartX(row.t/scene.duration)+" "+chartY(heights[i])).join(" L")
    $("line").setAttribute("d","M"+trace)
    $("area").setAttribute("d",`M${trace} L${right} ${bottom} L${left} ${bottom}Z`)
    cursor.setAttribute("y1",top)
    cursor.setAttribute("y2",bottom)
    $("profileScrub").setAttribute("x",left)
    $("profileScrub").setAttribute("y",top)
    $("profileScrub").setAttribute("width",right-left)
    $("profileScrub").setAttribute("height",bottom-top)
    if(current)positionProfileCursor(current.position[2]/foot)
  }
  function update(){
    const s=current=scene.sample(progress*scene.duration,true)
    const [east,north,up]=s.position
    const start=Math.max(0,s.t-30),height=up/foot,rate=s.vertical*60/foot
    const mean=s.t>start?(height-s.start_up/foot)*60/(s.t-start):rate
    const speed=Math.round(s.airspeed*knots)
    const elapsed=Math.round(s.t)
    const altitudeFt=format(height)
    $("altValue").textContent=altitudeFt
    $("bankValue").textContent=signed(Math.round(s.bank))+"°"
    $("pitchValue").textContent=signed(Math.round(s.pitch))+"°"
    $("climbValue").textContent=signed(Math.round(rate))
    $("climbMean").textContent=signed(Math.round(mean))
    $("climbTrace").setAttribute("d",Array.from({length:17},(_,i)=>{
      const speed=s.climb[i]*60/foot
      return (i?"L":"M")+15*i+" "+clamp(19-speed*17/900,0,38)
    }).join(" "))
    $("speedRead").textContent=speed
    $("speedFoot").textContent=speed+" KT"
    $("speedNeedle").style.transform=`rotate(${clamp((speed-136)*4,-140,140)}deg)`
    $("horizon").style.transform=`rotate(${-s.bank}deg) translateY(${s.pitch*1.2}px)`
    positionProfileCursor(height)
    $("sampleHeading").textContent=degrees(s.heading)+" grid heading"
    $("windFrom").textContent=degrees(s.wind_from)
    $("windSpeed").textContent=format(s.wind_speed*knots,1)+" KT"
    $("windArrow").style.transform=`rotate(${s.wind_from}deg)`
    $("trackDot").setAttribute("cx",trackX(east))
    $("trackDot").setAttribute("cy",trackY(north))
    $("trackPosition").textContent=format(east)+" m E · "+format(north)+" m N"
    $("elapsed").textContent=[Math.floor(elapsed/60),elapsed%60].map(n=>String(n).padStart(2,"0")).join(":")
    time.setAttribute("aria-valuetext",$("elapsed").textContent+" elapsed, "+altitudeFt+" feet above local origin")
    const publicStudy=publicFlightStudies[workspace.dataset.scene]
    notes.hidden=workspace.dataset.scene!=="coastal"
    if(notes.hidden)notes.removeAttribute("href")
    else notes.href=motionPath+"?t="+progress
    study.hidden=!publicStudy
    if(publicStudy){
      study.href=studioPath+"?t="+progress+"#"+publicStudy.chart
      study.textContent=publicStudy.title+" in Studio ↗"
    }else study.removeAttribute("href")
    schedule()
  }

  function setProgress(value){
    progress=clamp(value,0,1)
    time.value=Math.round(progress*1000)
    update()
  }
  time.addEventListener("input",()=>setProgress(Number(time.value)/1000))
  function scrubAt(e){
    const rect=profile.getBoundingClientRect()
    const x=(e.clientX-rect.left)*profile.viewBox.baseVal.width/rect.width
    setProgress((x-profileBox.left)/(profileBox.right-profileBox.left))
  }
  profile.onpointerdown=e=>{
    if(scrubPointer!==undefined||e.button!==0)return
    scrubPointer=e.pointerId
    profile.setPointerCapture(e.pointerId)
    scrubAt(e)
  }
  profile.onpointermove=e=>{if(e.pointerId===scrubPointer)scrubAt(e)}
  profile.onpointerup=profile.onpointercancel=profile.onlostpointercapture=e=>{
    if(e.pointerId!==scrubPointer)return
    if(e.type==="pointerup")scrubAt(e)
    scrubPointer=undefined
  }

  function placeInstrument(el,x,y){
    el.style.left=clamp(x,0,Math.max(0,workspace.clientWidth-el.offsetWidth))+"px"
    el.style.top=clamp(y,0,Math.max(0,workspace.clientHeight-el.offsetHeight))+"px"
    el.style.right=el.style.bottom="auto"
  }
  function swapInstrument(el,other){
    if(!other||other===el)return
    const order=[...workspace.querySelectorAll(".instrument")]
    const a=order.indexOf(el),b=order.indexOf(other)
    ;[order[a],order[b]]=[order[b],order[a]]
    workspace.append(...order)
    el.querySelector(".grab").focus({preventScroll:true})
    $("layout-status").textContent="Instrument moved to row "+(1+Math.floor(b/2))+", column "+(1+b%2)+"."
  }
  for(const el of instruments){
    const handle=el.querySelector(".grab")
    handle.setAttribute("aria-keyshortcuts","ArrowUp ArrowDown ArrowLeft ArrowRight")
    handle.onclick=event=>{
      if(event.detail===0)$("layout-status").textContent="Use the arrow keys to move the instrument."
    }
    handle.onpointerdown=e=>{
      if(drag||e.button!==0)return
      handle.focus({preventScroll:true})
      handle.setPointerCapture(e.pointerId)
      drag={pointer:e.pointerId,x:e.clientX,y:e.clientY,left:el.offsetLeft,top:el.offsetTop}
      if(!compact.matches)el.style.zIndex="8"
    }
    handle.onpointermove=e=>{
      if(drag?.pointer!==e.pointerId||compact.matches)return
      placeInstrument(el,drag.left+e.clientX-drag.x,drag.top+e.clientY-drag.y)
    }
    handle.onpointerup=handle.onpointercancel=handle.onlostpointercapture=e=>{
      if(drag?.pointer!==e.pointerId)return
      drag=null
      if(compact.matches&&e.type==="pointerup"){
        const other=document.elementFromPoint(e.clientX,e.clientY)?.closest(".instrument")
        swapInstrument(el,other)
      }
    }
    handle.onkeydown=e=>{
      if(e.altKey||e.ctrlKey||e.metaKey||!e.key.startsWith("Arrow"))return
      e.preventDefault()
      const dx=(e.key==="ArrowRight")-(e.key==="ArrowLeft")
      const dy=(e.key==="ArrowDown")-(e.key==="ArrowUp")
      if(compact.matches){
        const order=[...workspace.querySelectorAll(".instrument")],i=order.indexOf(el)
        const row=Math.floor(i/2)+dy,col=i%2+dx
        if(row>=0&&row<2&&col>=0&&col<2)swapInstrument(el,order[row*2+col])
      }else{
        const step=e.shiftKey?32:8
        el.style.zIndex="8"
        placeInstrument(el,el.offsetLeft+dx*step,el.offsetTop+dy*step)
        $("layout-status").textContent="Instrument position "+el.offsetLeft+" by "+el.offsetTop+" pixels."
      }
    }
  }

  function resetCamera(){
    yaw=scene.camera.azimuth_deg*radians
    pitch=scene.camera.elevation_deg*radians
    zoom=scene.camera.zoom
    schedule()
  }
  function turn(dx,dy){
    yaw=(yaw+dx)%(Math.PI*2)
    pitch=clamp(pitch+dy,-1.35,1.35)
    schedule()
  }
  function zoomBy(factor){
    zoom=clamp(zoom*factor,.6,2.2)
    schedule()
  }
  $("flight-home").onclick=resetCamera
  $("flight-zoom-in").onclick=()=>zoomBy(1.2)
  $("flight-zoom-out").onclick=()=>zoomBy(1/1.2)
  $("reset").onclick=()=>{
    workspace.append(...instruments)
    for(const el of instruments)el.removeAttribute("style")
    resetCamera()
    setProgress(initialProgress)
    $("layout-status").textContent="Workspace reset."
  }

  function bindFlightControls(){
    const pointers=new Map()
    const distance=()=>{
      const [a,b]=[...pointers.values()]
      return Math.max(1,Math.hypot(a[0]-b[0],a[1]-b[1]))
    }
    canvas.onpointerdown=e=>{
      if(e.button!==0||pointers.size>=2)return
      canvas.focus({preventScroll:true})
      canvas.setPointerCapture(e.pointerId)
      pointers.set(e.pointerId,[e.clientX,e.clientY])
      canvas.style.cursor="grabbing"
    }
    canvas.onpointermove=e=>{
      if(!pointers.has(e.pointerId))return
      const [x,y]=pointers.get(e.pointerId)
      const before=pointers.size===2?distance():null
      pointers.set(e.pointerId,[e.clientX,e.clientY])
      if(before)zoomBy(distance()/before)
      else turn((e.clientX-x)*.008,(e.clientY-y)*.008)
    }
    canvas.onpointerup=canvas.onpointercancel=canvas.onlostpointercapture=e=>{
      pointers.delete(e.pointerId)
      if(!pointers.size)canvas.style.cursor="grab"
    }
    canvas.addEventListener("wheel",e=>{
      if(document.activeElement!==canvas)return
      e.preventDefault()
      zoomBy(Math.exp(-clamp(e.deltaY*(e.deltaMode===1?16:1)*.001,-.75,.75)))
    },{passive:false})
    canvas.onkeydown=e=>{
      if(e.altKey||e.ctrlKey||e.metaKey)return
      if(e.key==="Home")resetCamera()
      else if(e.key==="+"||e.key==="=")zoomBy(1.2)
      else if(e.key==="-")zoomBy(1/1.2)
      else if(e.key.startsWith("Arrow")){
        turn(.12*((e.key==="ArrowRight")-(e.key==="ArrowLeft")),
          .12*((e.key==="ArrowDown")-(e.key==="ArrowUp")))
      }else return
      e.preventDefault()
    }
  }
  bindFlightControls()

  new ResizeObserver(()=>{
    if(!compact.matches){
      for(const el of instruments){
        if(el.style.left)placeInstrument(el,el.offsetLeft,el.offsetTop)
      }
    }
    schedule()
  }).observe(workspace)
  new ResizeObserver(()=>{if(scene)drawProfile()}).observe(profile)

  function schedule(){
    if(frame)return
    frame=requestAnimationFrame(()=>{
      frame=0
      if(!renderer)return
      const rect=canvas.getBoundingClientRect()
      if(!rect.width||!rect.height)return
      const ratio=Math.min(devicePixelRatio||1,2)
      const w=Math.round(rect.width*ratio),h=Math.round(rect.height*ratio)
      if(canvas.width!==w)canvas.width=w
      if(canvas.height!==h)canvas.height=h
      const s=current,scale=1.5*zoom
      const pose=flightPose(s),matrix=flightModelCamera(pose,flightCamera(yaw,pitch))
      const light=pose.map(axis=>flightDot(axis,scene.lighting.key_enu))
      $("cameraDetails").textContent="Orthographic body view · azimuth "+format(yaw/radians,1)+
        "° · elevation "+format(pitch/radians,1)+"° · "+format(zoom,2)+"× display zoom. Position is shown on the linked track."
      try{
        renderer.draw({matrix,light,ambient:scene.lighting.ambient,diffuse:scene.lighting.diffuse,
          sx:scale*Math.min(1,h/w),sy:scale*Math.min(1,w/h),w,h})
        workspace.dataset.ready="true"
      }catch(error){
        if(renderer.destroy)useCanvas(error.message)
        else{
          renderer=undefined
          $("renderer").textContent="MESH UNAVAILABLE"
          $("renderer").title=error.message
        }
      }
    })
  }

  const palette=pigments.map(hex=>[1,3,5].map(i=>parseInt(hex.slice(i,i+2),16)))

  function canvasRenderer(){
    let ctx=canvas.getContext("2d")
    if(!ctx){
      const old=canvas
      const focused=document.activeElement===old
      canvas=old.cloneNode()
      old.replaceWith(canvas)
      bindFlightControls()
      if(focused)canvas.focus({preventScroll:true})
      ctx=canvas.getContext("2d")
    }
    const colors=mesh.colors.map(index=>palette[index%palette.length])
    return {draw({matrix,light,ambient,diffuse,sx,sy,w,h}){
      ctx.fillStyle="#dce5dc"
      ctx.fillRect(0,0,w,h)
      const points=mesh.positions.map(point=>{
        const [x,y,depth]=matrix.map(axis=>flightDot(point,axis))
        return [(1+x*sx)*w/2,(1-(y+.22)*sy)*h/2,depth]
      })
      const tris=mesh.triangles.map((indices,i)=>{
        const vertices=indices.map(index=>points[index])
        const shade=ambient+diffuse*Math.max(0,flightDot(mesh.normals[i],light))
        return {vertices,color:"rgb("+colors[i].map(n=>Math.round(Math.min(255,n*shade))).join(" ")+")",
          depth:vertices[0][2]+vertices[1][2]+vertices[2][2]}
      })
      tris.sort((a,b)=>b.depth-a.depth)
      for(const {vertices:[a,b,c],color} of tris){
        ctx.beginPath()
        ctx.moveTo(a[0],a[1])
        ctx.lineTo(b[0],b[1])
        ctx.lineTo(c[0],c[1])
        ctx.closePath()
        ctx.fillStyle=color
        ctx.fill()
      }
    }}
  }

  function gpuRenderer(device){
    const ctx=canvas.getContext("webgpu"),format=navigator.gpu.getPreferredCanvasFormat()
    if(!ctx)throw Error("WebGPU canvas context unavailable")
    ctx.configure({device,format,alphaMode:"opaque"})
    const data=new Float32Array(mesh.triangles.length*27)
    for(const [i,triangle] of mesh.triangles.entries()){
      const color=palette[mesh.colors[i]%palette.length].map(n=>n/255)
      for(const [j,index] of triangle.entries())
        data.set([...mesh.positions[index],...color,...mesh.normals[i]],i*27+j*9)
    }
    const vertices=device.createBuffer({size:data.byteLength,usage:GPUBufferUsage.VERTEX|GPUBufferUsage.COPY_DST})
    device.queue.writeBuffer(vertices,0,data)
    const uniform=device.createBuffer({size:80,usage:GPUBufferUsage.UNIFORM|GPUBufferUsage.COPY_DST})
    const module=device.createShaderModule({code:`
  struct Settings {right:vec4f, up:vec4f, depth:vec4f, light:vec4f, extent:vec4f}
  @group(0) @binding(0) var<uniform> v:Settings;
  struct Out {@builtin(position) p:vec4f, @location(0) color:vec3f}
  @vertex fn vs(@location(0) pos:vec3f,@location(1) color:vec3f,@location(2) normal:vec3f)->Out{
      let x=dot(pos,v.right.xyz);
      let y=dot(pos,v.up.xyz);
      let depth=dot(pos,v.depth.xyz);
      let shade=v.light.w+v.extent.z*max(0.0,dot(normal,v.light.xyz));
      return Out(vec4f(x*v.extent.x,(y+0.22)*v.extent.y,depth*0.12+0.5,1),min(vec3f(1),color*shade));
  }
  @fragment fn fs(i:Out)->@location(0) vec4f{return vec4f(i.color,1);}
  `})
    const pipeline=device.createRenderPipeline({layout:"auto",vertex:{module,entryPoint:"vs",buffers:[{
      arrayStride:36,attributes:[{shaderLocation:0,offset:0,format:"float32x3"},
        {shaderLocation:1,offset:12,format:"float32x3"},{shaderLocation:2,offset:24,format:"float32x3"}],
    }]},fragment:{module,entryPoint:"fs",targets:[{format}]},primitive:{topology:"triangle-list"},
    depthStencil:{format:"depth24plus",depthWriteEnabled:true,depthCompare:"less"}})
    const group=device.createBindGroup({layout:pipeline.getBindGroupLayout(0),entries:[{binding:0,resource:{buffer:uniform}}]})
    let depth
    return {
      draw({matrix,light,ambient,diffuse,sx,sy}){
        device.queue.writeBuffer(uniform,0,new Float32Array([
          ...matrix[0],0,...matrix[1],0,...matrix[2],0,...light,ambient,sx,sy,diffuse,0,
        ]))
        const texture=ctx.getCurrentTexture()
        if(depth?.width!==texture.width||depth?.height!==texture.height){
          depth?.destroy()
          depth=device.createTexture({size:[texture.width,texture.height],format:"depth24plus",usage:GPUTextureUsage.RENDER_ATTACHMENT})
        }
        const encoder=device.createCommandEncoder()
        const pass=encoder.beginRenderPass({colorAttachments:[{view:texture.createView(),clearValue:{r:.87,g:.9,b:.86,a:1},
          loadOp:"clear",storeOp:"store"}],depthStencilAttachment:{view:depth.createView(),depthClearValue:1,depthLoadOp:"clear",depthStoreOp:"store"}})
        pass.setPipeline(pipeline)
        pass.setVertexBuffer(0,vertices)
        pass.setBindGroup(0,group)
        pass.draw(mesh.triangles.length*3)
        pass.end()
        device.queue.submit([encoder.finish()])
      },
      destroy(){depth?.destroy();vertices.destroy();uniform.destroy();ctx.unconfigure()},
    }
  }

  function useCanvas(reason){
    renderer?.destroy?.()
    renderer=canvasRenderer()
    $("backend").textContent="Canvas 2D"
    $("renderer").textContent="READY"
    $("renderer").title=reason
    schedule()
  }
  async function start(){
    try{
      const bytes=Uint8Array.from(atob(embeddedGlb),c=>c.charCodeAt(0))
      mesh=await runtime.decodeGltf(bytes)
      const low=[Infinity,Infinity,Infinity],high=[-Infinity,-Infinity,-Infinity]
      for(const point of mesh.positions)for(const [i,value] of point.entries()){
        low[i]=Math.min(low[i],value)
        high[i]=Math.max(high[i],value)
      }
      const mid=low.map((value,i)=>(value+high[i])/2)
      const span=Math.max(...high.map((value,i)=>value-low[i]))
      mesh.positions=mesh.positions.map(point=>point.map((value,i)=>(value-mid[i])/span))
      mesh.normals=mesh.triangles.map(triangle=>flightFaceNormal(triangle.map(index=>mesh.positions[index])))
    }catch(error){
      $("renderer").textContent="MESH UNAVAILABLE"
      $("renderer").title=error.message
      return
    }
    try{
      const device=await runtime.device()
      device.pushErrorScope("validation")
      try{renderer=gpuRenderer(device)}
      finally{
        const error=await device.popErrorScope()
        if(error)throw Error(error.message)
      }
      $("backend").textContent="WebGPU"
      $("renderer").textContent="READY"
      const active=renderer
      device.lost.then(info=>{
        if(renderer===active)useCanvas(info.message||"WebGPU device lost")
      })
      device.addEventListener("uncapturederror",event=>{
        if(renderer!==active)return
        event.preventDefault()
        useCanvas(event.error.message)
      })
      schedule()
    }catch(error){
      useCanvas(error.message)
    }
  }

  let importRequest=0
  function pickScene(which,linked){
    if(which==="local"&&localScene)installScene(localScene,"local")
    else installScene(which==="basin"?basin:coastal,which==="basin"?"basin":"coastal",linked)
  }
  $("flightScenario").onchange=event=>{
    importRequest++
    $("flightFileStatus").textContent=""
    pickScene(event.target.value)
  }
  $("flightFile").onchange=async event=>{
    const file=event.target.files?.[0]
    if(!file)return
    const request=++importRequest
    event.target.value=""
    try{
      if(file.size>flightFileLimit)throw Error("The flight JSON must be at most 1 MiB.")
      const candidate=new TextDecoder("utf-8",{fatal:true,ignoreBOM:true}).decode(await file.arrayBuffer())
      if(request!==importRequest)return
      installScene(candidate,"local")
      $("flightFileStatus").textContent="Opened "+file.name+"."
    }catch(error){
      if(request===importRequest)$("flightFileStatus").textContent="Scene rejected. "+error.message
    }
  }
  function download(name,json){
    const url=URL.createObjectURL(new Blob([json],{type:"application/json"}))
    const link=document.createElement("a")
    link.href=url
    link.download=name
    link.click()
    setTimeout(()=>URL.revokeObjectURL(url),1000)
  }
  $("flightExport").onclick=()=>download("flight-scene.json",scene.raw)
  $("flightPlan").onclick=()=>{
    try{
      const spec={chart:$("flightPlanChart").value,elapsed:current.t,expected_frame:scene.frame}
      const plan=runtime.flightPlan(scene.raw,JSON.stringify(spec))
      download("flight-request.json",plan.request_json+"\n")
      $("flightFileStatus").textContent="Saved "+plan.chart.name+" at "+format(current.t,2)+
        " s. Replay with this scene using viz flight-plan. Input SHA-256 "+plan.metadata.identity.raw_sha256
    }catch(error){$("flightFileStatus").textContent="Request failed. "+error.message}
  }
  function openRoute(){
    if(lastRoute===location.href)return
    importRequest++
    $("flightFileStatus").textContent=""
    const hash=location.hash
    pickScene(hash==="#basin"?"basin":"coastal",!hash||hash==="#basin"?linkedTime():undefined)
  }
  addEventListener("popstate",openRoute)
  addEventListener("hashchange",openRoute)
  openRoute()
  start()
})()
