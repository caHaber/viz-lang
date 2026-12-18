import {camera,webGPU,showWebGPUError} from "./engine.js"
import {palettes} from "./palettes.js"
import {createGuideBrush,createMarkInteraction,drawGuideLabels,guideTooltipPlacement} from "./interaction.js"
import {dotOrigins,movingDot} from "./dot-motion.js"

const clamp = (n,lo,hi)=>Math.min(hi,Math.max(lo,n))
const home = ()=>({yaw:0.72,pitch:0.53,zoom:1,x:.5,y:.5})
const number = n=>Number(n.toPrecision(5)).toLocaleString("en-US",{maximumSignificantDigits:5})
const font = '12px system-ui, sans-serif'

/** Mount a plot in an element with explicit CSS dimensions. */
export async function createView(root,runtime,options={}) {
  const {renderer="webgpu",onPick=()=>{},onSelect=()=>{},onChange=()=>{},onError=console.error}=options
  const colors=[...(options.colors||palettes.coast)]
  let view=home(), cam, scene, chart, frame, dead=false, active=-1, drag
  // Only event-driven redraws are paced. Explicit updates and inspections
  // consume the latest state immediately, even while a device is busy.
  const freshPacing=()=>({limit:2,requested:0,coalesced:0,deferred:0,submitted:0,completed:0,
    outstanding:0,peak:0,waiting:false,flushed:0})
  let pacing=freshPacing()
  const initialMinimum=root.style.minHeight
  let facetRows
  const noFilter=()=>({brush:[0,0,1,1],slice:[0,1]})
  let distribution="histogram",equalTail=false
  let projection="points",projectionCell=null,projectionCellPicking=false,projectionVersion=0,projectionPointer=false
  let projectionLine=null
  let focus=noFilter(),brushDrag,panels,canvasSize="",linkedMode="orbit",selectionRevision=0
  let spatialPointer
  const fingers=new Map()
  let inspectingDot=null
  let emphasized=new Set()
  const isDense=()=>!!scene?.resident?.density
  const dotScale=()=>Math.min(cam.width,cam.height)*.93*view.zoom
  const plotAt=([x,y])=>[view.x+(x-cam.width/2)/dotScale(),view.y-(y-cam.height/2)/dotScale()]
  const screenAt=([u,v])=>[cam.width/2+(u-view.x)*dotScale(),cam.height/2-(v-view.y)*dotScale()]
  function reposition(anchor,at,zoom){
    view.zoom=clamp(zoom,.6,96)
    view.x=clamp(anchor[0]-(at[0]-cam.width/2)/dotScale(),0,1)
    view.y=clamp(anchor[1]+(at[1]-cam.height/2)/dotScale(),0,1)
    inspectingDot=null;inspecting++;onPick(null)
    schedule()
  }
  async function inspectAt(px){
    const id=++inspecting
    try{
      const hit=await engine.nearest(plotAt(px))
      if(dead||id!==inspecting||!isDense())return
      inspectingDot=hit||null;onPick(inspectingDot);annotate()
    }catch(e){if(!dead&&id===inspecting)onError(e)}
  }
  const mid=([a,b])=>[(a[0]+b[0])/2,(a[1]+b[1])/2]
  const dist=([a,b])=>Math.max(1,Math.hypot(a[0]-b[0],a[1]-b[1]))
  function startFlatDrag(){
    const ps=Array.from(fingers.values())
    if(!ps.length){drag=null;return}
    const origin=ps.length===1?ps[0]:mid(ps)
    drag={anchor:plotAt(origin),origin,zoom:view.zoom,length:ps.length>1?dist(ps):1,moved:ps.length>1}
  }
  const makeCanvas=()=>{
    const layer=document.createElement("canvas")
    layer.style.cssText="position:absolute;inset:0;width:100%;height:100%;display:block"
    return layer
  }
  const surface=makeCanvas()
  const overlay=makeCanvas()
  overlay.tabIndex=0
  overlay.role="img"
  const tooltip=document.createElement("div")
  tooltip.style.cssText="position:absolute;pointer-events:none;display:none;padding:9px 12px;max-width:225px;font:12px/1.6 system-ui;white-space:pre-line;overflow-wrap:anywhere;z-index:1"
  if(getComputedStyle(root).position==="static") root.style.position="relative"
  const announcement=document.createElement("span")
  announcement.setAttribute("role","status")
  announcement.style.cssText="position:absolute;width:1px;height:1px;overflow:hidden;clip-path:inset(50%);white-space:nowrap"
  const pinnedAnnouncement=announcement.cloneNode()
  pinnedAnnouncement.removeAttribute("role")
  announcement.setAttribute("aria-label","Inspection")
  pinnedAnnouncement.setAttribute("aria-label","Pinned selection")
  function pinStatus(enabled){
    if(enabled)pinnedAnnouncement.setAttribute("role","status")
    else{
      pinnedAnnouncement.removeAttribute("role")
      pinnedAnnouncement.textContent=""
    }
  }
  root.replaceChildren(surface,overlay,tooltip,announcement,pinnedAnnouncement)
  let engine,pending,bounds,inspecting=0,lost
  function deviceLost(reason){
    if(dead)return
    lost=reason||"WebGPU device lost"
    if(!engine)return
    const mounted=surface.parentNode===root
    destroy()
    if(mounted)onError(showWebGPUError(root,lost))
  }
  try{
    if(renderer!=="webgpu"&&renderer!=="auto")throw Error("Unsupported renderer. This view requires WebGPU.")
    engine=await webGPU(surface,colors,deviceLost,runtime)
    if(lost){engine.destroy();throw Error(lost)}
  }catch(error){
    throw showWebGPUError(root,error)
  }
  // This layer only contains text on top of the WebGPU color attachment.
  // Keep label measurement off the selection animation path.
  let axes,axisBoxes,dataAnimation
  const motion=globalThis.matchMedia?.("(prefers-reduced-motion: reduce)")
  const pen=overlay.getContext("2d")
  const markInteraction=createMarkInteraction({runtime,pen,colors,motion,onReduce:finishUpdate,paint:updateTooltip=>annotate(updateTooltip),onSelect,onError,announce(hit,label){
    if(!markInteraction.enabled)return
    pinnedAnnouncement.textContent=hit?["Pinned observation",label,describeHit(hit)].filter(Boolean).join(" · "):"Pinned selection cleared."
  }})
  let presentation
  const brushControls=createGuideBrush({root,runtime,colors,onError,commit(change){
    if(dead||!scene?.brush)return
    if(options.onGuideBrush){options.onGuideBrush(change);return}
    // Keep data and source identity for pinning and timeline playback. The
    // renderer alone receives the edited copy, including on later resizes.
    const {guide_index:index}=scene.brush
    const [start,end]=change.range
    const guides=chart.interaction.guides.map((guide,i)=>i===index?{...guide,start,end}:guide)
    const shown={...chart,interaction:{...chart.interaction,guides}}
    update(chart,true,false,null,shown)
  }})
  function dimensions(){
    return [Math.max(280,root.clientWidth),Math.max(240,root.clientHeight)]
  }
  function cancelScheduled(){
    if(frame!=null)cancelAnimationFrame(frame)
    frame=null
    pacing.waiting=false
  }
  function settleUpdate(){
    if(!dataAnimation)return false
    if(dataAnimation.frame!=null)cancelAnimationFrame(dataAnimation.frame)
    dataAnimation=null
    scene.dotProgress=1
    return true
  }
  function finishUpdate(){
    if(!settleUpdate())return
    try{
      engine.draw(scene,cam)
      annotate()
    }catch(error){onError(error)}
  }
  function scheduleUpdate(state){
    if(state!==dataAnimation||state.frame!=null||state.outstanding>=2)return
    state.frame=requestAnimationFrame(now=>{
      state.frame=null
      if(state!==dataAnimation)return
      const t=clamp((now-state.start)/state.duration_ms,0,1)
      if(t>=1||motion?.matches){finishUpdate();return}
      let weight
      try{
        weight=runtime.selectionEase(state.easing,t)
        if(!Number.isFinite(weight)||weight<0||weight>1)throw Error("Invalid checked update easing")
      }catch(error){
        finishUpdate()
        onError(error)
        return
      }
      try{
        const progress=Math.fround(weight)
        if(progress!==scene.dotProgress){
          scene.dotProgress=progress
          // Keep the same vertex buffers, layout, labels and camera. Only
          // the eased progress word changes during a data animation.
          engine.draw(scene,cam)
          annotate()
          // Bound outstanding animation draws even on slow adapters. Sample
          // elapsed time again on the next frame, without reading any pixels.
          if(engine.ready){
            state.outstanding++
            engine.ready().then(()=>{
              state.outstanding--
              scheduleUpdate(state)
            },error=>{
              if(state!==dataAnimation)return
              settleUpdate()
              onError(error)
            })
          }
        }
        scheduleUpdate(state)
      }catch(error){
        settleUpdate()
        onError(error)
      }
    })
  }
  function draw(){
    if(dead||!scene)return
    if(frame!=null||pacing.waiting){
      pacing.flushed++
      cancelScheduled()
    }
    const [w,h]=dimensions()
    const dpr=Math.min(window.devicePixelRatio||1,2,4096/Math.max(w,h))
    for(const el of [overlay,surface]) {
      if(el.width!==Math.round(w*dpr))el.width=Math.round(w*dpr)
      if(el.height!==Math.round(h*dpr))el.height=Math.round(h*dpr)
    }
    cam=camera(w,h,scene.spatial,view)
    if(scene.resident?.links){
      const key=w+"/"+h
      if(key!==canvasSize){panels=runtime.linkLayout(w,h);canvasSize=key}
      scene.panels=panels
      scene.focus={...focus,zoom:view.zoom,distribution,equalTail,projection}
    }
    if(isDense())scene.density={x:view.x,y:view.y,zoom:view.zoom}
    engine.draw(scene,cam)
    axisBoxes=scene.guides?.length?[]:undefined
    if(markInteraction.enabled||axisBoxes){
      if(!axes){
        axes=makeCanvas()
        axes.style.pointerEvents="none"
        axes.setAttribute("aria-hidden","true")
        surface.after(axes)
      }
      axes.width=surface.width
      axes.height=surface.height
      const labels=axes.getContext("2d")
      labels.setTransform(surface.width/w,0,0,surface.height/h,0,0)
      labels.textBaseline="middle"
      drawLabels(labels,w,h,axisBoxes)
    }else if(axes){axes.remove();axes=null}
    annotate()
    onChange({renderer:engine.name,points:count(),sampling:chart.execution?.sampling,
      capacityOnly:!!scene.resident?.compacted,density:isDense(),triangles:scene.resident?.grid.triangles??scene.triangles.length/12,spatial:scene.spatial,ranges:scene.ranges,view:{...view}})
  }
  function schedule(){
    if(dead||!scene)return
    pacing.requested++
    if(frame!=null||pacing.waiting){
      pacing.coalesced++
      return
    }
    if(pacing.outstanding>=pacing.limit){
      pacing.waiting=true
      pacing.deferred++
      return
    }
    frame=requestAnimationFrame(interactiveFrame)
  }
  function interactiveFrame(){
    frame=null
    if(!scene?.resident){draw();return}
    const state=pacing
    const release=()=>{
      state.outstanding--
      if(!dead&&state===pacing&&state.waiting){
        state.waiting=false
        frame=requestAnimationFrame(interactiveFrame)
      }
    }
    draw()
    if(dead||pacing!==state||!engine.ready)return
    state.submitted++
    state.outstanding++
    state.peak=Math.max(state.peak,state.outstanding)
    // Queue completion carries no data. Avoid queuing stale intermediate
    // cameras or brushes faster than this adapter can actually draw them.
    engine.ready().then(()=>{
      state.completed++
      release()
    },error=>{
      release()
      if(!dead&&state===pacing)onError(error)
    })
  }
  function drawLabels(pen,w,h,boxes){
    const occupied=[]
    for (const label of scene.labels) {
      let [x,y] = cam.project(label.pos)
      pen.font=(label.strong?"600 ":"")+font
      pen.fillStyle=colors[label.strong?4:7]
      const width=Math.min(pen.measureText(label.text).width,w-8)
      if(label.align==="right")x-=width
      if(label.align==="center")x-=width/2
      x=clamp(x,4,w-width-4);y=clamp(y,9,h-9)
      if(cam.spatial && occupied.some(([a,b,c])=>Math.abs(y-c)<16 && x<b+8 && x+width>a-8))continue
      occupied.push([x,x+width,y])
      pen.fillText(label.text,x,y,w-8)
      if(boxes)boxes.push([x,y-8,x+width,y+8])
    }
  }
  function annotate(updateTooltip=true) {
    const {width:w,height:h}=cam
    pen.setTransform(overlay.width/w,0,0,overlay.height/h,0,0)
    pen.clearRect(0,0,w,h)
    pen.textBaseline="middle"
    if(scene.resident?.links){annotateLinks();return}
    if(!axes)drawLabels(pen,w,h)
    if(updateTooltip)tooltip.style.display="none"
    if(isDense()){
      pen.font="500 11px ui-monospace, monospace";pen.fillStyle=colors[1]
      pen.fillText("DENSITY   /   "+view.zoom.toFixed(2)+"×",14,18)
      pen.fillText("X →    Y ↑",14,h-16)
    }
    if(emphasized.size&&!scene.resident){
      // Linked, materialized charts already have CSS-space hit positions.
      // Refresh just this overlay, leaving projection and draw buffers alone.
      pen.beginPath()
      for(const hit of scene.hits){
        if(!emphasized.has(hit.index))continue
        const [x,y]=cam.project(dataAnimation?movingDot(scene,hit):hit.pos)
        pen.moveTo(x+7,y);pen.arc(x,y,7,0,Math.PI*2)
      }
      pen.lineWidth=4;pen.strokeStyle=colors[6];pen.stroke()
      pen.lineWidth=2;pen.strokeStyle=colors[3];pen.stroke()
    }
    markInteraction.draw(w,h)
    let guideLabels
    if(scene.guides?.length){
      const staticBoxes=(scene.callouts??[]).map(note=>note.bounds)
      guideLabels=drawGuideLabels(pen,scene.guides,colors,w,h,
        [...(axisBoxes??[]),...staticBoxes,...markInteraction.calloutAvoidance])
    }
    const hit=isDense()?inspectingDot:scene.hits[active]
    if(!hit)return
    const [x,y]=isDense()?screenAt(hit.normalized):cam.project(dataAnimation?movingDot(scene,hit):hit.pos)
    pen.strokeStyle=colors[4];pen.lineWidth=1.5
    if(hit.bounds){
      const [l,t,r,b]=hit.bounds
      pen.strokeRect(l,t,r-l,b-t)
    } else {
      pen.beginPath();pen.arc(x,y,6,0,2*Math.PI)
      pen.fillStyle=colors[6];pen.fill();pen.stroke()
    }
    if(!updateTooltip)return
    tooltip.textContent=describeHit(hit)
    Object.assign(tooltip.style,{display:"block",color:colors[6],background:colors[4]})
    const tw=tooltip.offsetWidth,th=tooltip.offsetHeight
    const right=x+14,above=y-th-8
    const fit=([a,b])=>[clamp(a,2,w-tw-2),clamp(b,2,h-th-2)]
    const pinned=markInteraction.calloutBounds
    const candidates=pinned||guideLabels?.length?
      [[right,above],[x-tw-14,above],[right,y+14],[x-tw-14,y+14]].map(fit):null
    const placement=guideLabels?.length?guideTooltipPlacement(candidates,tw,th,
      pinned?[pinned,...guideLabels]:guideLabels):
      candidates?.find(([a,b])=>a+tw<=pinned[0]||a>=pinned[2]||b+th<=pinned[1]||b>=pinned[3])
    const [left,top]=placement??fit([right,above])
    tooltip.style.left=left+"px"
    tooltip.style.top=top+"px"
  }
  function describeHit(hit){
    const {kind,axes,series,categories}=chart
    const panel=facetRows?.[hit.index]
    const diagram=scene.diagram
    const edgeName=id=>diagram.nodes[id]?.label??String(id)
    const header=diagram?edgeName(hit.value[0])+" → "+edgeName(hit.value[1]):panel?.label||categories?.[hit.index]||series[hit.series]?.name||""
    const labels=kind==="histogram"?["Midpoint","Count","Bin width"]:axes
    const n=cam.spatial||kind==="heatmap"||kind==="histogram"?3:2
    const values=hit.value.slice(0,n).map((v,i)=>(labels[i]||"XYZ"[i])+"  "+number(v))
    const detail = diagram?[(labels[2]||"Weight")+"  "+number(hit.value[2])]:kind==="interval"
      ? [values[1]+" ± "+number(hit.value[2]),series[hit.series]?.name]
      : kind==="donut"?values.slice(1):values
    const band=chart.uncertainty?.[hit.index]
    if(band)detail.push("Bounds  "+number(band[0])+" to "+number(band[1]))
    const row=panel?.sourceRow??chart.execution?.sampling?.source_rows[hit.index]
    if(row!=null)detail.push("Source row "+(row+1).toLocaleString("en-US"))
    for(const note of scene.callouts??[])if(note.index===hit.index&&note.series===hit.series)detail.push(note.label)
    return [header,...detail].filter((s,i,a)=>s && a.indexOf(s)===i).join("\n")
  }
  function annotateLinks(){
    tooltip.style.display="none"
    const {main,projection,histogram}=panels
    const link=scene.resident.links
    const channel=a=>chart.axes["xyz".indexOf(a)]||a.toUpperCase()
    const axes=link.projection.map(channel)
    const line=(x,y,a,b)=>{pen.beginPath();pen.moveTo(x,y);pen.lineTo(a,b);pen.stroke()}
    const text=(t,x,y,w)=>pen.fillText(t,x,y,w)
    const ink=colors[6],accent=colors[1]
    pen.save()
    pen.lineWidth=1
    pen.font="500 10px ui-monospace, SFMono-Regular, monospace"
    pen.fillStyle=ink
    pen.strokeStyle=ink;pen.globalAlpha=.24
    if(main[2]<cam.width){
      line(main[2]+.5,0,main[2]+.5,cam.height)
      line(main[2],histogram[1]-26,cam.width,histogram[1]-26)
    }else{
      line(0,main[3]+.5,cam.width,main[3]+.5)
      line(cam.width/2,main[3],cam.width/2,cam.height)
    }
    for(const [key,[x,y,w,h]] of Object.entries({projection,histogram})){
      const keyboardFocus=key===linkedMode&&document.activeElement===overlay
      if(keyboardFocus){pen.globalAlpha=1;pen.strokeStyle=accent;pen.lineWidth=2}

      pen.strokeRect(x+.5,y+.5,w-1,h-1)
      pen.globalAlpha=.1;pen.strokeStyle=ink;pen.lineWidth=1
      for(let i=1;i<4;i++){
        line(x+w*i/4,y,x+w*i/4,y+h);line(x,y+h*i/4,x+w,y+h*i/4)
      }
      pen.globalAlpha=.24
    }
    pen.globalAlpha=1
    text("01   ORBIT",14,16,main[2]-16)
    const projectionLabel=scene.focus.projection==="density"?"DENSITY":"BRUSH"
    text("02   "+axes.join(" × ")+"  /  "+projectionLabel,projection[0],projection[1]-12,projection[2])
    text("03   "+channel(link.histogram)+(distribution==="cumulative"?"  /  CUMULATIVE":"  /  SLICE"),histogram[0],histogram[1]-12,histogram[2])
    const drawBox=(rect,low,high)=>{
      const [x,y,w,h]=rect
      const a=x+w*low[0],b=y+h*(1-high[1]),dx=w*(high[0]-low[0]),dy=h*(high[1]-low[1])
      pen.fillStyle=accent;pen.globalAlpha=.1;pen.fillRect(a,b,dx,dy)
      pen.globalAlpha=1;pen.lineWidth=1.25;pen.strokeStyle=ink;pen.strokeRect(a,b,dx,dy)
      for(const u of [a,a+dx])for(const v of [b,b+dy])pen.fillRect(u-2.5,v-2.5,5,5)
    }
    if(focus.brush.join()!=="0,0,1,1")drawBox(projection,focus.brush.slice(0,2),focus.brush.slice(2))
    if(focus.slice.join()!=="0,1")drawBox(histogram,[focus.slice[0],0],[focus.slice[1],1])
    if(scene.focus.projection==="density"&&projectionCell){
      const [x,y,w,h]=projection
      const side=scene.resident.projectionDensity.side
      const cellWidth=w/side,cellHeight=h/side
      const left=x+projectionCell[0]*cellWidth,top=y+(side-1-projectionCell[1])*cellHeight
      if(projectionLine){
        const box=projectionLine==="row"?[x,top,w,cellHeight]:[left,y,cellWidth,h]
        pen.save()
        pen.lineWidth=2;pen.strokeStyle=colors[4];pen.strokeRect(...box)
        pen.setLineDash([4,3]);pen.lineWidth=1.25;pen.strokeStyle=colors[6];pen.strokeRect(...box)
        pen.restore()
      }
      pen.lineWidth=3;pen.strokeStyle=colors[4];pen.strokeRect(left,top,cellWidth,cellHeight)
      pen.lineWidth=1;pen.strokeStyle=colors[6];pen.strokeRect(left,top,cellWidth,cellHeight)
    }
    const center=[35,main[3]-32],r=cam.uniforms.slice(4)
    for(const [axis,dx,dy] of [["X",r[0],-r[3]*r[1]],["Y",-r[1],-r[3]*r[0]],["Z",0,-r[2]]]){
      const [x,y]=center
      pen.lineWidth=1;pen.strokeStyle=axis==="Z"?colors[2]:accent
      line(x,y,x+dx*16,y+dy*16)
      pen.fillStyle=pen.strokeStyle
      text(axis,x+dx*24-3,y+dy*24,12)
    }
    pen.restore()
  }
  function pointerPosition(e){
    const rect=overlay.getBoundingClientRect()
    return [(e.clientX-rect.left)*cam.width/rect.width,(e.clientY-rect.top)*cam.height/rect.height]
  }
  function panelAt(p){
    if(!scene?.resident?.links)return
    return ["projection","histogram"].find(k=>{
      const [x,y,w,h]=panels[k]
      return p[0]>=x&&p[0]<=x+w&&p[1]>=y&&p[1]<=y+h
    })
  }
  function checkProjectionCell(column,row){
    const side=scene?.resident?.projectionDensity?.side
    if(dead||projection!=="density"||!side)throw Error("Show projection density before choosing a cell")
    if(![column,row].every(value=>Number.isInteger(value)&&value>=0&&value<side))
      throw RangeError("Projection density cell is outside the checked grid")
    return side
  }
  function setProjectionCell(cell){
    if(cell!==null){
      if(!Array.isArray(cell)||cell.length!==2)throw TypeError("Expected a projection cell [column, row] or null")
      checkProjectionCell(...cell)
    }
    if(cell===null?projectionCell===null:cell.every((value,i)=>value===projectionCell?.[i]))return
    projectionCell=cell&&[...cell]
    projectionVersion++
    if(!dead&&scene&&cam)annotate()
  }
  function setProjectionLine(direction){
    if(direction!==null&&(!["row","column"].includes(direction)||projection!=="density"))
      throw RangeError("Expected a row or column on a density map")
    if(direction===projectionLine)return
    projectionLine=direction
    if(!dead&&scene&&cam)annotate()
  }
  function pickProjectionCell(cell){
    setProjectionCell(cell)
    announcement.textContent="Density cell. Column "+cell[0]+", row "+cell[1]+"."
    options.onProjectionCell?.([...cell])
  }
  function setProjectionCellPicking(enabled){
    if(typeof enabled!=="boolean")throw TypeError("Expected a projection cell picking flag")
    if(enabled)checkProjectionCell(0,0)
    if(enabled===projectionCellPicking)return
    cancelLinkedGesture()
    projectionCellPicking=enabled
    if(enabled){
      linkedMode="projection"
      announcement.textContent="Use arrow keys or tap the projection to focus a density cell. Choose Inspect cell to read its counts. Escape ends picking."
    }
    if(!dead&&scene&&cam)annotate()
    options.onProjectionCellPicking?.(enabled)
  }
  function projectionCellAt(point){
    const [x,y,w,h]=panels.projection,side=scene.resident.projectionDensity.side
    const bin=coordinate=>clamp(Math.floor(coordinate*side),0,side-1)
    return [bin((point[0]-x)/w),bin(1-(point[1]-y)/h)]
  }
  function brushProjectionCell(column,row){
    const side=checkProjectionCell(column,row)
    // Linked selection is closed while the checked bins are half-open.
    // Both interior edges are exactly representable because the side is 32.
    const edge=new Float32Array(1),bits=new Uint32Array(edge.buffer)
    const upper=index=>{
      if(index===side-1)return 1
      edge[0]=(index+1)/side
      bits[0]--
      return edge[0]
    }
    setFilter({brush:[column/side,row/side,upper(column),upper(row)]},true)
  }
  function setFilter(next,now=false){
    if(!scene?.resident?.links)throw Error("Chart has no linked views")
    for(const [key,a] of Object.entries(next)){
      const size=key==="brush"?4:key==="slice"?2:0
      if(!size||!Array.isArray(a)||a.length!==size||a.some(v=>!Number.isFinite(v)||v<0||v>1)||
         (size===4?(a[0]>a[2]||a[1]>a[3]):a[0]>a[1]))throw RangeError("Brush bounds must be ordered within [0,1]")
    }
    if(Object.entries(next).every(([key,range])=>range.every((value,i)=>value===focus[key][i])))return
    focus={brush:[...(next.brush||focus.brush)],slice:[...(next.slice||focus.slice)]}
    selectionRevision++
    if(now)draw();else schedule()
    options.onBrush?.(structuredClone(focus))
  }
  function announceBrush(key){
    const percent=value=>Math.round(value*100)+"%"
    const range=(low,high)=>percent(low)+" to "+percent(high)
    const [left,bottom,right,top]=focus.brush
    announcement.textContent=key==="histogram"
      ? "Histogram slice: "+range(...focus.slice)
      : "Projection brush: horizontal "+range(left,right)+", vertical "+range(bottom,top)
  }
  function moveRange([low,high],delta,resize,minimum){
    if(resize){
      const center=(low+high)/2
      const radius=clamp((high-low)/2+delta,minimum/2,.5)
      const left=clamp(center-radius,0,1-2*radius)
      return [left,left+2*radius]
    }
    const span=high-low>=1?.25:high-low
    const left=clamp((low+high-span)/2+delta,0,1-span)
    return [left,left+span]
  }
  function keyboardBrush(key,dx,dy,resize){
    const step=.04
    if(key==="histogram"){
      setFilter({slice:moveRange(focus.slice,step*(dx+dy),resize,1/scene.resident.links.bins)})
    }else{
      let [left,bottom,right,top]=focus.brush
      if(dx)[left,right]=moveRange([left,right],step*dx,resize,.035)
      if(dy)[bottom,top]=moveRange([bottom,top],step*dy,resize,.035)
      setFilter({brush:[left,bottom,right,top]})
    }
    announceBrush(key)
  }
  function moveBrush(e){
    const {start,key}=brushDrag
    const end=pointerPosition(e),[x,y,w,h]=panels[key]
    const u=p=>clamp((p[0]-x)/w,0,1),v=p=>clamp(1-(p[1]-y)/h,0,1)
    const x0=Math.min(u(start),u(end)),x1=Math.max(u(start),u(end))
    const y0=Math.min(v(start),v(end)),y1=Math.max(v(start),v(end))
    const pad=(hi,lo,min)=>Math.max(0,(min-hi+lo)/2)
    const dx=pad(x1,x0,key==="histogram" ? 1/scene.resident.links.bins : .035),dy=pad(y1,y0,.035)
    if(key==="histogram")setFilter({slice:[Math.max(0,x0-dx),Math.min(1,x1+dx)]})
    else setFilter({brush:[Math.max(0,x0-dx),Math.max(0,y0-dy),Math.min(1,x1+dx),Math.min(1,y1+dy)]})
  }
  function count(){return scene.resident?.grid.points??scene.hits.length}
  function select(i){
    if(active===i)return
    active=i
    const id=++inspecting
    annotate()
    if(!scene.resident)announcement.textContent=i<0?"":tooltip.textContent
    const live=scene.resident
    if(!live||i<0||scene.hits[i]){
      const hit=scene.hits[i],panel=hit&&facetRows?.[hit.index]
      onPick(panel?{...hit,facet:panel.label,sourceRow:panel.sourceRow}:hit||null)
      return
    }
    onPick({index:i,series:0})
    // A keyboard inspection requests one point, never the full mesh.
    Promise.all([live.summary(),live.point(i)]).then(([domain,value])=>{
      if(dead||id!==inspecting||scene?.resident!==live)return
      if(!value){onPick(null);return}
      const pos=value.map((v,k)=>{
        const [lo,hi]=domain.ranges[k]
        const u=(v-lo)/(hi-lo)
        if(!live.spatial)return k===0?72+u*(cam.width-90):k===1?cam.height-57-u*(cam.height-91):0
        return (u*2-1)*(k===2?0.65:1)
      })
      if(live.density){
        inspectingDot={pos,value,index:i,series:0,normalized:value.slice(0,2).map((v,j)=>(v-domain.ranges[j][0])/(domain.ranges[j][1]-domain.ranges[j][0]))}
        onPick(inspectingDot)
      }else{
        scene.hits[i]={pos,value,index:i,series:0}
        onPick(scene.hits[i])
      }
      annotate()
    }).catch(e=>{if(!dead&&id===inspecting)onError(e)})
  }
  function hitAt(e){
    if(!cam||!chart)return -1
    const [x,y]=pointerPosition(e)
    if(chart.kind==="donut"){
      const dx=x-cam.width/2,dy=y-cam.height/2
      const r=Math.min(.31*cam.width,.42*cam.height)
      if(Math.hypot(dx,dy)<.6*r||Math.hypot(dx,dy)>r)return -1
      let v=(Math.atan2(dx,-dy)/(Math.PI*2)+1)%1*scene.hits.reduce((n,h)=>n+h.value[1],0)
      return scene.hits.findIndex(h=>(v-=h.value[1])<=0)
    }
    let best=-1, dist=18**2
    scene.hits.forEach((p,i)=>{
      if(!p)return
      if(p.bounds){
        const [l,t,r,b]=p.bounds
        if(x>=l&&x<=r&&y>=t&&y<=b){best=i;dist=-1}
        return
      }
      const [a,b,z]=cam.project(dataAnimation?movingDot(scene,p):p.pos)
      const d=(a-x)**2+(b-y)**2+z*.1
      if(d<dist){dist=d;best=i}
    })
    return best
  }
  const pick=e=>select(hitAt(e))
  function rotate(dx,dy){
    if(!scene?.spatial)return
    view.yaw+=dx
    view.pitch=clamp(view.pitch+dy,.04,1.52)
    schedule()
  }
  function zoom(factor,at){
    if(isDense()){
      at=at||[cam.width/2,cam.height/2]
      reposition(plotAt(at),at,view.zoom*factor)
      return
    }
    if(!scene?.spatial)return
    view.zoom=clamp(view.zoom*factor,.55,2.5);schedule()
  }
  function cancelLinkedGesture(){
    if(spatialPointer===undefined)return
    const pointer=spatialPointer
    spatialPointer=undefined
    brushDrag=null
    drag=null
    projectionPointer=false
    overlay.style.cursor="grab"
    if(overlay.hasPointerCapture(pointer))overlay.releasePointerCapture(pointer)
  }
  function reset(){
    brushControls.cancel()
    if(presentation)update(chart,true)
    view=home()
    active=-1
    inspectingDot=null
    inspecting++
    onPick(null)
    if(scene?.resident?.links){
      cancelLinkedGesture()
      linkedMode="orbit"
      setFilter(noFilter())
      announcement.textContent="Orbit reset. Selection cleared."
    }
    schedule()
  }
  overlay.onpointerdown=e=>{
    if(!scene||!cam)return
    if(markInteraction.enabled){
      const index=hitAt(e)
      markInteraction.start(e,scene.hits[index])
      if(e.isPrimary&&e.button===0&&e.pointerType!=="touch")select(index)
      return
    }
    if(isDense()){
      fingers.set(e.pointerId,pointerPosition(e))
      overlay.setPointerCapture(e.pointerId);overlay.style.cursor="grabbing"
      startFlatDrag()
      return
    }
    if(spatialPointer!==undefined)return
    if(scene.resident?.links){
      if(e.button!==0)return
      const start=pointerPosition(e),key=panelAt(start)
      if(key){
        overlay.focus({preventScroll:true})
        overlay.setPointerCapture(e.pointerId)
        spatialPointer=e.pointerId
        if(key==="projection"&&projectionCellPicking){
          projectionPointer=true
          linkedMode=key
          return
        }
        brushDrag={key,start}
        linkedMode=key
        moveBrush(e)
        return
      }
      linkedMode="orbit"
    }
    if(scene?.spatial){
      overlay.setPointerCapture(e.pointerId)
      spatialPointer=e.pointerId
      drag=[e.clientX,e.clientY]
      overlay.style.cursor="grabbing"
    }
    if(!scene.resident?.links)pick(e)
  }
  overlay.onpointermove=e=>{
    if(markInteraction.enabled){
      markInteraction.move(e)
      if(e.pointerType==="touch")return
    }
    if(isDense()){
      if(!fingers.has(e.pointerId)||!drag)return
      fingers.set(e.pointerId,pointerPosition(e))
      const ps=Array.from(fingers.values()),next=ps.length===1?ps[0]:mid(ps)
      if(!drag.moved&&Math.hypot(next[0]-drag.origin[0],next[1]-drag.origin[1])<3)return
      drag.moved=true
      reposition(drag.anchor,next,drag.zoom*(ps.length===1?1:dist(ps)/drag.length))
      return
    }
    if(spatialPointer!==undefined&&e.pointerId!==spatialPointer)return
    if(brushDrag){moveBrush(e);return}
    if(scene?.resident?.links&&!drag){overlay.style.cursor=panelAt(pointerPosition(e))?"crosshair":"grab";return}
    if(drag){
      select(-1)
      rotate((e.clientX-drag[0])*.009,(e.clientY-drag[1])*.008)
      drag=[e.clientX,e.clientY]
    }else pick(e)
  }
  overlay.onpointerup=overlay.onpointercancel=overlay.onlostpointercapture=e=>{
    if(markInteraction.enabled){
      if(markInteraction.end(e,e.type==="pointerup"?scene.hits[hitAt(e)]:null))
        overlay.focus({preventScroll:true})
      return
    }
    if(isDense()){
      if(!fingers.delete(e.pointerId))return
      if(drag&&!drag.moved&&e.type==="pointerup")inspectAt(pointerPosition(e))
      startFlatDrag()
      if(drag)drag.moved=true
      overlay.style.cursor=drag?"grabbing":"crosshair"
      return
    }
    if(e.pointerId!==spatialPointer)return
    if(projectionPointer&&e.type==="pointerup"){
      const point=pointerPosition(e)
      if(panelAt(point)==="projection")pickProjectionCell(projectionCellAt(point))
    }
    if(brushDrag){
      if(e.type==="pointerup")moveBrush(e)
      announceBrush(brushDrag.key)
    }
    if(e.type==="pointercancel"&&e.pointerType==="touch"&&scene.spatial&&!scene.resident)select(-1)
    spatialPointer=undefined;brushDrag=null;drag=null;projectionPointer=false
    overlay.style.cursor=scene?.spatial?"grab":"crosshair"
  }
  overlay.onpointerleave=e=>{
    markInteraction.leave(e)
    if(!scene||drag||brushDrag)return
    // Releasing a tap emits pointerleave even though the observation was selected.
    if(e.pointerType==="touch"&&scene.spatial&&!scene.resident)return
    select(-1)
  }
  overlay.onblur=()=>{if(cam&&scene?.resident?.links)annotate()}
  overlay.onfocus=overlay.onblur
  overlay.ondblclick=e=>{
    if(projectionCellPicking&&panelAt(pointerPosition(e))==="projection")return
    if(isDense())zoom(e.shiftKey?.5:2,pointerPosition(e))
    else reset()
  }
  overlay.addEventListener("wheel",e=>{
    if(isDense()){
      e.preventDefault()
      const pixels=e.deltaY*(e.deltaMode===1?16:e.deltaMode===2?cam.height:1)
      return zoom(Math.exp(-clamp(pixels*.0025,-1,1)),pointerPosition(e))
    }
    if(!scene?.spatial||document.activeElement!==overlay)return
    e.preventDefault()
    zoom(Math.exp(-e.deltaY*.001))
  },{passive:false})
  overlay.onkeydown=e=>{
    if(!scene||e.altKey||e.ctrlKey||e.metaKey)return
    const k=e.key
    const linked=scene.resident?.links
    if(linked&&["p","s","o"].includes(k.toLowerCase())){
      linkedMode=({p:"projection",s:"histogram",o:"orbit"})[k.toLowerCase()]
      if(linkedMode==="orbit")announcement.textContent="Orbit. Use arrow keys to rotate."
      else announceBrush(linkedMode)
      if(cam)annotate()
    }
    else if(k==="Home"||k==="0")reset()
    else if(k==="Escape"&&isDense()){inspectingDot=null;inspecting++;onPick(null);annotate()}
    else if(k==="Escape"&&projectionCellPicking){
      setProjectionCellPicking(false)
      announcement.textContent="Projection cell picking ended. Projection brushing is available."
    }
    else if(k==="Escape"&&linked){
      cancelLinkedGesture()
      setFilter(noFilter())
      announcement.textContent="Selection cleared."
    }
    else if(k==="Escape"){
      select(-1)
      if(markInteraction.enabled)markInteraction.clear()
    }
    else if(markInteraction.enabled&&(k==="Enter"||k===" ")){
      const hit=scene.hits[active]
      if(hit)markInteraction.selectMark(hit.index,hit.series)
    }
    else if(k==="+"||k==="=") zoom(1.12)
    else if(k==="-")zoom(1/1.12)
    else if(k.startsWith("Arrow")){
      const dx=(k==="ArrowRight")-(k==="ArrowLeft")
      const dy=(k==="ArrowUp")-(k==="ArrowDown")
      if(projectionCellPicking&&linkedMode==="projection"){
        const side=checkProjectionCell(0,0)
        const cell=projectionCell??[Math.floor(side/2),Math.floor(side/2)]
        pickProjectionCell([clamp(cell[0]+dx,0,side-1),clamp(cell[1]+dy,0,side-1)])
      }else if(isDense()&&!e.shiftKey){
        reposition([view.x,view.y],[cam.width/2-dx*36,cam.height/2+dy*36],view.zoom)
      }else if(linked&&(linkedMode!=="orbit"||e.shiftKey)){
        keyboardBrush(linkedMode==="orbit"?"histogram":linkedMode,dx,dy,linkedMode!=="orbit"&&e.shiftKey)
      }else if(scene.spatial&&!e.shiftKey)rotate(dx*.1,dy*.1)
      else select(clamp(active+dx+dy,0,count()-1))
    }else return
    e.preventDefault()
  }
  // A fixed-domain comparison can filter and recolor materialized dots
  // without shipping the table across the Wasm boundary on each toggle.
  // The caller replaces the immutable chart on a data or domain change.
  let scatterCache
  function styledScatter(next){
    const [width,height]=dimensions()
    if(scatterCache?.model!==next||scatterCache.width!==width||scatterCache.height!==height){
      const source=runtime.layout(next,width,height)
      if(source.dots.length!==5*source.hits.length)throw Error("Expected one scatter mark per hit")
      scatterCache={model:next,width,height,source,output:new Float32Array(source.dots.length)}
    }
    const {source,output}=scatterCache,hits=[]
    for(let i=0,j=0;i<source.hits.length;i++){
      const hit=source.hits[i]
      const color=options.scatterStyle(hit.index,hit.series)
      if(color===null)continue
      if(!Number.isInteger(color)||color<0||color>=colors.length)throw Error("Invalid scatter color index")
      const k=5*i
      output[j++]=source.dots[k]
      output[j++]=source.dots[k+1]
      output[j++]=source.dots[k+2]
      output[j++]=color
      output[j++]=source.dots[k+4]
      hits.push(hit)
    }
    return {...source,dots:output.subarray(0,5*hits.length),hits}
  }
  let heldLayout,layoutFallback,tableLayout
  const tableSizes=new WeakMap()
  function tableScene({handle,size}){
    const [width,height]=dimensions()
    const previous=tableSizes.get(handle)??size
    if(previous[0]===width&&previous[1]===height){
      tableSizes.set(handle,previous)
      return handle.scene
    }
    const scene=handle.layout(width,height)
    tableSizes.set(handle,[width,height])
    return scene
  }
  function materialize(next,resize){
    const [width,height]=dimensions()
    // Only a ResizeObserver pass reuses the immutable snapshot. A public
    // update may carry edits even when the caller reuses the same JS object.
    if(resize&&heldLayout)return heldLayout.layout(width,height)
    if(!runtime.retainLayout)return runtime.layout(next,width,height)
    let nextLayout
    try{nextLayout=runtime.retainLayout(next,width,height)}
    catch(error){
      if(error.code!=="E_LAYOUT_LIMIT")throw error
      const scene=runtime.layout(next,width,height)
      heldLayout?.destroy()
      heldLayout=null
      layoutFallback={profile:"materialized",reason:error.message}
      return scene
    }
    heldLayout?.destroy()
    heldLayout=nextLayout
    layoutFallback=null
    return nextLayout.scene
  }
  function layout(next,domain,resize=false,retained=null){
    const live=next.resident
    if(options.scatterStyle&&!live&&next.kind==="scatter"&&next.domains)return styledScatter(next)
    scatterCache=undefined
    const built=live&&!domain ? {
      spatial:live.spatial,ranges:null,hits:[],labels:[],
      triangles:new Float32Array(),lines:new Float32Array(),dots:new Float32Array()
    } : live?runtime.layout(next,...dimensions(),domain.ranges):retained?tableScene(retained):materialize(next,resize)
    if(live)built.resident=live
    built.labels.sort((a,b)=>Number(b.strong)-Number(a.strong))
    return built
  }
  function update(next,keepView=false,resize=false,retained=null,shown=resize?presentation:null) {
    if(dead)throw new Error("View closed")
    const live=next.resident
    const changed=chart!==next
    const previousMinimum=root.style.minHeight
    // Reserve one row per pair of panels on wide screens, one per
    // panel on narrow screens. Match the reference layout's CSS units.
    const n=next.facets?.length||0
    const minHeight=n?240*Math.ceil(n/(root.clientWidth>=560?2:1))+"px":initialMinimum
    if(minHeight!==previousMinimum)root.style.minHeight=minHeight
    let built
    try{built=layout(shown??next,changed?undefined:bounds,resize&&!changed,retained)}
    catch(e){root.style.minHeight=previousMinimum;throw e}
    // When interrupted, match against the currently displayed positions
    // before detaching the outgoing scene. A resize always settles the view.
    // Retained layouts may be used for undo. Index the copy we draw so
    // animated hit tests and pin labels share its identity.
    const moving=changed&&!resize&&next.interaction?.update&&!motion?.matches?{...built}:null
    const origins=moving&&dotOrigins(chart,scene,next,moving)
    settleUpdate()
    if(origins){
      built=moving
      built.dotOrigins=origins
      built.dotProgress=0
      dataAnimation={...next.interaction.update,frame:null,outstanding:0}
    }
    if(live||scatterCache||retained){
      heldLayout?.destroy()
      heldLayout=null
      layoutFallback=null
    }
    if(changed){
      cancelScheduled()
      pacing=freshPacing()
      facetRows=undefined
      if(n){
        facetRows=[]
        for(const panel of next.facets)for(let i=0;i<panel.slots.length;i++)
          facetRows[panel.slots[i]]={label:panel.label,sourceRow:panel.source_rows[i]}
      }
      if(chart?.resident && chart.resident!==live)chart.resident.destroy()
      bounds=undefined
      pending=undefined
    }
    if(!keepView||!live?.distribution?.recipe)distribution="histogram"
    if(!keepView||!live?.distribution?.equalTailRecipe)equalTail=false
    if(changed||!live?.projectionDensity){
      projection="points"
      projectionCell=null
      projectionLine=null
      projectionVersion++
      if(projectionCellPicking){
        projectionCellPicking=false
        options.onProjectionCellPicking?.(false)
      }
    }
    if(!keepView){view=home();focus=noFilter();linkedMode="orbit";selectionRevision++;announcement.textContent=""}
    if(changed){
      emphasized.clear()
      spatialPointer=undefined;brushDrag=null;drag=null;projectionPointer=false;fingers.clear();inspectingDot=null
      announcement.textContent=""
      selectionRevision++
    }
    chart=next
    scene=built
    presentation=shown
    brushControls.update(built.brush,next.axes?.[0],built.brush?dimensions():null)
    const notifyMark=markInteraction.update(next,built,resize,keepView)
    pinStatus(markInteraction.enabled)
    tableLayout=retained
    if(changed||live||active>=scene.hits.length)active=-1
    inspecting++
    overlay.setAttribute("aria-label",chart.title+" · "+chart.kind+". "+count()+
      " points. "+(scene.spatial?"Arrow keys rotate. Shift and arrow keys inspect values.":"Arrow keys inspect values."))
    if(n)overlay.setAttribute("aria-label",chart.title+". "+n+" panels with shared scales. "+next.facets.map(f=>f.label).join(", ")+". Use arrow keys to inspect bounds and original rows.")
    if(live?.links){
      const amount=live.compacted?"source capacity "+count()+" points":count()+" points"
      overlay.setAttribute("aria-label",chart.title+" · linked 3D cloud with "+amount+". Drag to rotate or select. Press P for projection brush, S for histogram slice, O to orbit. Use arrows to move or rotate, Shift and arrows to resize, and Escape to clear.")
      overlay.setAttribute("aria-keyshortcuts","P S O Escape")
    }else overlay.removeAttribute("aria-keyshortcuts")
    if(markInteraction.enabled){
      overlay.setAttribute("aria-label",chart.title+". "+count()+" points. Arrow keys inspect values. Enter or Space pins the inspected point. Escape clears it.")
      overlay.setAttribute("aria-keyshortcuts","Enter Space Escape")
    }
    if(scene.callouts?.length||scene.guides?.length){
      const notes=(scene.callouts??[]).map(c=>c.label+" at series "+(c.series+1)+", observation "+(c.index+1))
      const exact=value=>Object.is(value,-0)?"-0":String(value)
      for(const guide of scene.guides??[]){
        const axis=next.axes?.[guide.axis==="x"?0:1]||guide.axis.toUpperCase()+" axis"
        const location=guide.end==null?"at "+exact(guide.start):
          "from "+exact(guide.start)+" to "+exact(guide.end)
        const visibility=guide.visibility==="outside"?", outside the visible plot":
          (guide.clipped?", partly clipped":"")+
          (guide.visibility==="below_resolution"?", below display resolution":"")
        notes.push(guide.label+" "+(guide.end==null?"rule":"region")+" · "+axis+" · "+location+visibility)
      }
      overlay.setAttribute("aria-description",notes.join(". "))
    }else overlay.removeAttribute("aria-description")
    if(live?.density)overlay.setAttribute("aria-label",chart.title+" · "+count()+" samples. Drag to pan, scroll or pinch to zoom, click to inspect. Shift and arrows step through rows.")
    overlay.style.touchAction=scene.spatial||live?.density?"none":"pan-y"
    overlay.style.cursor=scene.spatial?"grab":"crosshair"
    draw()
    if(scene===built&&dataAnimation){
      dataAnimation.start=performance.now()
      scheduleUpdate(dataAnimation)
    }
    notifyMark?.()
    // GPU layout and geometry draw have already been submitted. Only axis
    // labels need the reduced domain on the host. Bare views never map it.
    if(live && live.labels!==false && !pending && options.labels!==false){
      pending=live.summary().then(domain=>{
        if(dead||chart!==next)return
        bounds=domain
        scene=layout(next,domain)
        draw()
      }).catch(error=>{
        if(dead||chart!==next)return
        onError(error)
        throw error
      })
      // Unobserved views still report errors to the application's callback.
      pending.catch(()=>{})
    }
  }
  async function inspectLinked(kind){
    const live=scene?.resident
    if(dead||!live?.distribution)throw Error("Chart has no linked distribution")
    if(kind==="markers"&&!equalTail)throw Error("Show equal-tail markers before inspection")
    const revision=selectionRevision,range=live.revision,mode=distribution
    if(live.compacted&&live.histogramRevision!==range)throw Error("Draw the current compacted selection before inspecting bins")
    if(frame!=null||pacing.waiting)draw()
    const owner=engine.distributionOwner
    const current=()=>!dead&&scene?.resident===live&&revision===selectionRevision&&
      live.revision===range&&!live.distribution.needsHistogram(owner)&&
      (kind==="markers"?equalTail:kind==="selection"||distribution===mode)
    if(!current())return null
    try{
      const result=kind==="markers"?await live.distribution.readEqualTail(owner):
        kind==="selection"?await live.selection():await live.distribution.read(mode,owner)
      return current()?result:null
    }catch(error){if(current())throw error;return null}
  }
  async function inspectProjectionCell(column,row){
    checkProjectionCell(column,row)
    const live=scene.resident,version=projectionVersion,selection=selectionRevision,range=live.revision
    const current=()=>!dead&&scene?.resident===live&&projection==="density"&&projectionVersion===version&&
      selectionRevision===selection&&live.revision===range
    if(frame!=null||pacing.waiting)draw()
    if(!current())return null
    try{
      const counts=await engine.inspectProjectionCell(column,row)
      return current()?counts??null:null
    }catch(error){if(current())throw error;return null}
  }
  async function ready(){
    await pending
    if(frame!=null||pacing.waiting)draw()
    await engine.ready?.()
  }
  function destroy(){
    if(dead)return
    dead=true
    settleUpdate()
    brushControls.clear()
    presentation=null
    markInteraction.destroy()
    heldLayout?.destroy()
    heldLayout=null
    root.style.minHeight=initialMinimum
    chart?.resident?.destroy()
    chart=scene=undefined
    observer.disconnect()
    cancelScheduled()
    engine.destroy()
    if(surface.parentNode===root)root.replaceChildren()
  }
  const observer=new ResizeObserver(()=>{
    if(dead||!chart)return
    try{update(chart,true,true,tableLayout)}catch(e){onError(e)}
  })
  observer.observe(root)
  return {
    update:(next,keepView=false)=>update(next,keepView),reset,zoom,rotate,redraw:draw,requestRedraw:schedule,
    get framePacing(){return {...pacing}},
    // The caller owns this checked table snapshot and may keep it for undo.
    updateTableLayout:(next,retained,keepView=false)=>update(next,keepView,false,retained),
    clear(){
      settleUpdate()
      brushControls.clear()
      presentation=null
      const notifyMark=markInteraction.update()
      cancelScheduled()
      pacing=freshPacing()
      heldLayout?.destroy()
      axes?.remove()
      axes=axisBoxes=undefined
      chart?.resident?.destroy()
      chart=scene=tableLayout=heldLayout=bounds=pending=layoutFallback=undefined
      projection="points"
      projectionCell=null
      projectionLine=null
      projectionVersion++
      setProjectionCellPicking(false)
      active=-1
      inspecting++
      root.style.minHeight=initialMinimum
      tooltip.style.display="none"
      announcement.textContent=""
      overlay.removeAttribute("aria-label")
      overlay.removeAttribute("aria-description")
      overlay.removeAttribute("aria-keyshortcuts")
      pinStatus(false)
      notifyMark?.()
    },
    inspectMark(index,series=0){
      if(dead||!scene||scene.resident)throw Error("Mark inspection requires a materialized plot")
      const hit=scene.hits.findIndex(h=>h.index===index&&h.series===series)
      if(hit===-1)return false
      select(hit)
      return true
    },
    emphasize(indices){
      if(dead||!scene||scene.resident)throw Error("Highlighting keys requires a materialized plot")
      emphasized=new Set(indices)
      annotate()
    },
    brush:rect=>setFilter({brush:rect},true),
    slice:range=>setFilter({slice:range},true),
    selectMark:(index,series=0)=>markInteraction.selectMark(index,series),
    selectKey:(key,series=0)=>markInteraction.selectKey(key,series),
    clearSelection:()=>markInteraction.enabled?markInteraction.clear():setFilter(noFilter(),true),
    get guideBrush(){return scene?.brush?structuredClone(scene.brush):null},
    get selectedMark(){return markInteraction.selected},
    get selectionAnimating(){return markInteraction.animating},
    get updateAnimating(){return !!dataAnimation},
    get updateProgress(){return scene?.dotProgress??1},
    finishUpdate,
    get focus(){return structuredClone(focus)},
    get projection(){return projection},
    setProjection(mode){
      if(!["points","density"].includes(mode))throw TypeError("Expected points or density")
      if(dead||!scene?.resident?.links)throw Error("Chart has no linked projection")
      if(mode==="density"&&scene.resident.projectionDensity?.abi!=="viz-lang:linked-density@1")
        throw Error("No checked projection density plan")
      if(mode===projection)return
      const old=projection
      projection=mode
      try{draw()}catch(error){projection=old;scene.focus.projection=old;throw error}
      projectionVersion++
      if(mode==="points"){
        projectionLine=null
        setProjectionCell(null)
        setProjectionCellPicking(false)
      }
      announcement.textContent=mode==="density"?"Projection density. Each cell separates all and brushed counts.":
        "Projection points."
    },
    get projectionCell(){return projectionCell&&[...projectionCell]},
    get projectionCellPicking(){return projectionCellPicking},
    setProjectionCell,setProjectionLine,setProjectionCellPicking,inspectProjectionCell,brushProjectionCell,
    get distribution(){return distribution},
    setDistribution(mode){
      if(dead||!scene?.resident?.links)throw Error("Chart has no linked distribution")
      if(!["histogram","cumulative"].includes(mode))throw Error("Expected histogram or cumulative")
      if(mode==="cumulative"&&!scene.resident.distribution?.recipe)throw Error("No checked cumulative plan")
      if(mode===distribution)return
      const old=distribution
      distribution=mode
      try{draw()}catch(e){distribution=old;throw e}
      announcement.textContent=mode==="cumulative"
        ?"Cumulative counts. Heights show fractions of all observations up to each bin, including the brushed subset."
        :"Histogram. Heights show counts in each bin."
    },
    get equalTail(){return equalTail},
    setEqualTail(enabled){
      if(dead||!scene?.resident?.links)throw Error("Chart has no linked distribution")
      if(typeof enabled!=="boolean")throw Error("Expected a marker visibility flag")
      if(enabled&&!scene.resident.distribution?.equalTailRecipe)throw Error("No checked equal-tail plan")
      if(equalTail===enabled)return
      equalTail=enabled
      try{draw()}catch(e){equalTail=!enabled;throw e}
      announcement.textContent=enabled
        ?"Markers show the 10th, 50th and 90th percentile bins for all and brushed observations."
        :"Percentile markers hidden."
    },
    inspectDistribution:()=>inspectLinked("distribution"),
    inspectEqualTail:()=>inspectLinked("markers"),
    selection:()=>inspectLinked("selection"),
    ready,
    get scene(){return scene},
    get renderer(){return engine.name},
    get layoutSize(){return dimensions()},
    get layoutReport(){return tableLayout?.handle.report()??heldLayout?.report()??layoutFallback},
    get model(){return chart},
    get view(){return {...view}},
    recolor(next){colors.splice(0,colors.length,...next);schedule()},
    async png(){
      if(!chart)throw new Error("No chart")
      await pending
      settleUpdate()
      markInteraction.settle()
      active=-1;draw()
      const out=document.createElement("canvas")
      const ctx=out.getContext("2d")
      const dpr=surface.width/cam.width
      out.width=surface.width;out.height=surface.height+Math.ceil(64*dpr)
      ctx.fillStyle=colors[6];ctx.fillRect(0,0,out.width,out.height)
      ctx.drawImage(surface,0,out.height-surface.height)
      if(axes)ctx.drawImage(axes,0,out.height-axes.height)
      ctx.drawImage(overlay,0,out.height-overlay.height)
      ctx.scale(dpr,dpr)
      ctx.fillStyle=colors[4];ctx.font="600 18px system-ui"
      ctx.fillText(chart.title,14,25,cam.width-28)
      ctx.font=font
      let x=14
      const signs=scene.sign_bars
      const legend=signs?[
        {name:"Negative",color:signs.negative},
        {name:"Zero baseline",color:signs.zero},
        {name:"Positive",color:signs.positive},
      ]:(chart.uncertainty||chart.has_uncertainty)?[...chart.series,{name:"Uncertainty",color:1}]:chart.series
      const labelWidth=signs?Math.max(1,(cam.width-28)/legend.length-18):undefined
      for(const s of legend){
        ctx.fillStyle=colors[s.color];ctx.fillRect(x,40,10,10)
        ctx.fillStyle=colors[4]
        if(signs)ctx.fillText(s.name,x+15,50,labelWidth)
        else ctx.fillText(s.name,x+15,50)
        x+=signs?(cam.width-28)/legend.length:ctx.measureText(s.name).width+35
      }
      return new Promise((resolve,reject)=>out.toBlob(b=>b?resolve(b):reject(new Error("PNG encoding failed"))))
    },
    destroy
  }
}
