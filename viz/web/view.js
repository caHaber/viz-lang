import {camera,webGPU,canvas2D} from "./engine.js"
import {palettes} from "./palettes.js"

const clamp = (n,lo,hi)=>Math.min(hi,Math.max(lo,n))
const home = ()=>({yaw:0.72,pitch:0.53,zoom:1,x:.5,y:.5})
const number = n=>Number(n.toPrecision(5)).toLocaleString("en-US",{maximumSignificantDigits:5})
const font = '12px system-ui, sans-serif'

/** Mount a plot in an element with explicit CSS dimensions. */
export async function createView(root,runtime,options={}) {
  const {renderer="auto",onPick=()=>{},onChange=()=>{},onError=console.error}=options
  const colors=[...(options.colors||palettes.coast)]
  let view=home(), cam, scene, chart, frame, dead=false, active=-1, drag
  const noFilter=()=>({brush:[0,0,1,1],slice:[0,1]})
  let focus=noFilter(),brushDrag,panels,canvasSize=""
  const fingers=new Map()
  let inspectingDot=null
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
  let surface=makeCanvas()
  const overlay=makeCanvas()
  const pen=overlay.getContext("2d")
  overlay.tabIndex=0
  overlay.role="img"
  const tooltip=document.createElement("div")
  tooltip.style.cssText="position:absolute;pointer-events:none;display:none;padding:9px 12px;max-width:225px;font:12px/1.6 system-ui;white-space:pre-line;overflow-wrap:anywhere;z-index:1"
  if(getComputedStyle(root).position==="static") root.style.position="relative"
  root.replaceChildren(surface,overlay,tooltip)
  let engine, fallbackReason, pending, bounds, inspecting=0
  function fallback(reason){
    if(dead)return
    fallbackReason=String(reason)
    engine?.destroy()
    const next=makeCanvas()
    surface.replaceWith(next)
    surface=next
    engine=canvas2D(next,colors)
    if(chart?.resident){
      try{recover(chart,reason)}catch(error){onError(error)}
    }else if(scene)draw()
  }
  if(renderer==="canvas") engine=canvas2D(surface,colors)
  else {
    try {engine=await webGPU(surface,colors,fallback,runtime)}
    catch(e) {
      if(renderer==="webgpu") throw e
      fallback(e.message)
    }
  }
  function dimensions(){
    return [Math.max(280,root.clientWidth),Math.max(240,root.clientHeight)]
  }
  function draw(){
    if(dead||!scene)return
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
      scene.focus={...focus,zoom:view.zoom}
    }
    if(isDense())scene.density={x:view.x,y:view.y,zoom:view.zoom}
    engine.draw(scene,cam)
    annotate()
    onChange({renderer:engine.name,reason:fallbackReason,points:count(),
      density:isDense(),triangles:scene.resident?.grid.triangles??scene.triangles.length/12,spatial:scene.spatial,ranges:scene.ranges,view:{...view}})
  }
  function schedule(){
    if(frame)return
    frame=requestAnimationFrame(()=>{frame=0;draw()})
  }
  function annotate() {
    const {width:w,height:h}=cam
    pen.setTransform(overlay.width/w,0,0,overlay.height/h,0,0)
    pen.clearRect(0,0,w,h)
    pen.textBaseline="middle"
    if(scene.resident?.links){annotateLinks();return}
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
    }
    tooltip.style.display="none"
    if(isDense()){
      pen.font="500 11px ui-monospace, monospace";pen.fillStyle=colors[1]
      pen.fillText("DENSITY   /   "+view.zoom.toFixed(2)+"×",14,18)
      pen.fillText("X →    Y ↑",14,h-16)
    }
    const hit=isDense()?inspectingDot:scene.hits[active]
    if(!hit)return
    const [x,y]=isDense()?screenAt(hit.normalized):cam.project(hit.pos)
    pen.strokeStyle=colors[4];pen.lineWidth=1.5
    if(hit.bounds){
      const [l,t,r,b]=hit.bounds
      pen.strokeRect(l,t,r-l,b-t)
    } else {
      pen.beginPath();pen.arc(x,y,6,0,2*Math.PI)
      pen.fillStyle=colors[6];pen.fill();pen.stroke()
    }
    const {kind,axes,series,categories}=chart
    const header=categories?.[hit.index]||series[hit.series]?.name||""
    const labels=kind==="histogram"?["Midpoint","Count","Bin width"]:axes
    const n=cam.spatial||kind==="heatmap"||kind==="histogram"?3:2
    const values=hit.value.slice(0,n).map((v,i)=>(labels[i]||"XYZ"[i])+"  "+number(v))
    const detail = kind==="interval"
      ? [values[1]+" ± "+number(hit.value[2]),series[hit.series]?.name]
      : kind==="donut"?values.slice(1):values
    tooltip.textContent=[header,...detail].filter((s,i,a)=>s && a.indexOf(s)===i).join("\n")
    Object.assign(tooltip.style,{display:"block",color:colors[6],background:colors[4]})
    tooltip.style.left=clamp(x+14,2,w-tooltip.offsetWidth-2)+"px"
    tooltip.style.top=clamp(y-tooltip.offsetHeight-8,2,h-tooltip.offsetHeight-2)+"px"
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
    for(const [x,y,w,h] of [projection,histogram]){
      pen.strokeRect(x+.5,y+.5,w-1,h-1)
      pen.globalAlpha=.1
      for(let i=1;i<4;i++){
        line(x+w*i/4,y,x+w*i/4,y+h);line(x,y+h*i/4,x+w,y+h*i/4)
      }
      pen.globalAlpha=.24
    }
    pen.globalAlpha=1
    text("01   ORBIT",14,16,main[2]-16)
    text("02   "+axes.join(" × ")+"  /  BRUSH",projection[0],projection[1]-12,projection[2])
    text("03   "+channel(link.histogram)+"  /  SLICE",histogram[0],histogram[1]-12,histogram[2])
    const drawBox=(rect,low,high)=>{
      const [x,y,w,h]=rect
      const a=x+w*low[0],b=y+h*(1-high[1]),dx=w*(high[0]-low[0]),dy=h*(high[1]-low[1])
      pen.fillStyle=accent;pen.globalAlpha=.1;pen.fillRect(a,b,dx,dy)
      pen.globalAlpha=1;pen.lineWidth=1.25;pen.strokeStyle=ink;pen.strokeRect(a,b,dx,dy)
      for(const u of [a,a+dx])for(const v of [b,b+dy])pen.fillRect(u-2.5,v-2.5,5,5)
    }
    if(focus.brush.join()!=="0,0,1,1")drawBox(projection,focus.brush.slice(0,2),focus.brush.slice(2))
    if(focus.slice.join()!=="0,1")drawBox(histogram,[focus.slice[0],0],[focus.slice[1],1])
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
  function setFilter(next,now=false){
    if(!scene?.resident?.links)throw Error("Chart has no linked views")
    for(const [key,a] of Object.entries(next)){
      const size=key==="brush"?4:key==="slice"?2:0
      if(!size||!Array.isArray(a)||a.length!==size||a.some(v=>!Number.isFinite(v)||v<0||v>1)||
         (size===4?(a[0]>a[2]||a[1]>a[3]):a[0]>a[1]))throw RangeError("Brush bounds must be ordered within [0,1]")
    }
    focus={brush:[...(next.brush||focus.brush)],slice:[...(next.slice||focus.slice)]}
    if(now)draw();else schedule()
    options.onBrush?.(structuredClone(focus))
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
    const live=scene.resident
    if(!live||i<0||scene.hits[i]){onPick(scene.hits[i]||null);return}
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
  function pick(e){
    if(!cam||!chart)return
    const box=overlay.getBoundingClientRect()
    const x=(e.clientX-box.left)*cam.width/box.width
    const y=(e.clientY-box.top)*cam.height/box.height
    if(chart.kind==="donut"){
      const dx=x-cam.width/2,dy=y-cam.height/2
      const r=Math.min(.31*cam.width,.42*cam.height)
      if(Math.hypot(dx,dy)<.6*r||Math.hypot(dx,dy)>r)return select(-1)
      let v=(Math.atan2(dx,-dy)/(Math.PI*2)+1)%1*scene.hits.reduce((n,h)=>n+h.value[1],0)
      return select(scene.hits.findIndex(h=>(v-=h.value[1])<=0))
    }
    let best=-1, dist=18**2
    scene.hits.forEach((p,i)=>{
      if(!p)return
      if(p.bounds){
        const [l,t,r,b]=p.bounds
        if(x>=l&&x<=r&&y>=t&&y<=b){best=i;dist=-1}
        return
      }
      const [a,b,z]=cam.project(p.pos)
      const d=(a-x)**2+(b-y)**2+z*.1
      if(d<dist){dist=d;best=i}
    })
    select(best)
  }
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
  function reset(){view=home();active=-1;inspectingDot=null;inspecting++;onPick(null);if(scene?.resident?.links)setFilter(noFilter());schedule()}
  overlay.onpointerdown=e=>{
    if(!scene||!cam)return
    if(isDense()){
      fingers.set(e.pointerId,pointerPosition(e))
      overlay.setPointerCapture(e.pointerId);overlay.style.cursor="grabbing"
      startFlatDrag()
      return
    }
    if(scene.resident?.links){
      const start=pointerPosition(e),key=panelAt(start)
      if(key){overlay.setPointerCapture(e.pointerId);brushDrag={key,start};moveBrush(e);return}
    }
    if(scene?.spatial){
      overlay.setPointerCapture(e.pointerId)
      drag=[e.clientX,e.clientY]
      overlay.style.cursor="grabbing"
    }
    if(!scene.resident?.links)pick(e)
  }
  overlay.onpointermove=e=>{
    if(isDense()){
      if(!fingers.has(e.pointerId)||!drag)return
      fingers.set(e.pointerId,pointerPosition(e))
      const ps=Array.from(fingers.values()),next=ps.length===1?ps[0]:mid(ps)
      if(!drag.moved&&Math.hypot(next[0]-drag.origin[0],next[1]-drag.origin[1])<3)return
      drag.moved=true
      reposition(drag.anchor,next,drag.zoom*(ps.length===1?1:dist(ps)/drag.length))
      return
    }
    if(brushDrag){moveBrush(e);return}
    if(scene?.resident?.links&&!drag){overlay.style.cursor=panelAt(pointerPosition(e))?"crosshair":"grab";return}
    if(drag){
      select(-1)
      rotate((e.clientX-drag[0])*.009,(e.clientY-drag[1])*.008)
      drag=[e.clientX,e.clientY]
    }else pick(e)
  }
  overlay.onpointerup=overlay.onpointercancel=overlay.onlostpointercapture=e=>{
    if(isDense()){
      if(!fingers.delete(e.pointerId))return
      if(drag&&!drag.moved&&e.type==="pointerup")inspectAt(pointerPosition(e))
      startFlatDrag()
      if(drag)drag.moved=true
      overlay.style.cursor=drag?"grabbing":"crosshair"
      return
    }
    brushDrag=null;drag=null;overlay.style.cursor=scene?.spatial?"grab":"crosshair"
  }
  overlay.onpointerleave=()=>{if(scene&&!drag)select(-1)}
  overlay.ondblclick=e=>isDense()?zoom(e.shiftKey?.5:2,pointerPosition(e)):reset()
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
    if(!scene)return
    const k=e.key
    if(k==="Home"||k==="0")reset()
    else if(k==="Escape"&&isDense()){inspectingDot=null;inspecting++;onPick(null);annotate()}
    else if(k==="Escape"&&scene.resident?.links)setFilter(noFilter())
    else if(k==="Escape")select(-1)
    else if(k==="+"||k==="=") zoom(1.12)
    else if(k==="-")zoom(1/1.12)
    else if(k.startsWith("Arrow")){
      const dx=(k==="ArrowRight")-(k==="ArrowLeft")
      const dy=(k==="ArrowUp")-(k==="ArrowDown")
      if(isDense()&&!e.shiftKey){
        reposition([view.x,view.y],[cam.width/2-dx*36,cam.height/2+dy*36],view.zoom)
      }else if(scene.resident?.links && e.shiftKey){
        const [a,b]=focus.slice,span=Math.min(.25,b-a)
        const lo=clamp((a+b-span)/2+(dx+dy)*.04,0,1-span)
        setFilter({slice:[lo,lo+span]})
      }else if(scene.spatial&&!e.shiftKey)rotate(dx*.1,dy*.1)
      else select(clamp(active+dx+dy,0,count()-1))
    }else return
    e.preventDefault()
  }
  function recover(next,reason) {
    const fallback=next.resident.retry(String(reason))
    update(fallback,true)
    options.onFallback?.(fallback)
  }
  function layout(next,domain){
    const live=next.resident
    const built=live&&!domain ? {
      spatial:live.spatial,ranges:null,hits:[],labels:[],
      triangles:new Float32Array(),lines:new Float32Array(),dots:new Float32Array()
    } : runtime.layout(next,...dimensions(),domain?.ranges)
    if(live)built.resident=live
    built.labels.sort((a,b)=>Number(b.strong)-Number(a.strong))
    return built
  }
  function update(next,keepView=false) {
    if(dead)throw new Error("View closed")
    const live=next.resident
    if(live && engine.name!=="WebGPU"){
      const cpu=live.retry("Canvas requires CPU coordinates")
      live.destroy()
      update(cpu,keepView)
      options.onFallback?.(cpu)
      return
    }
    const changed=chart!==next
    const built=layout(next,changed?undefined:bounds)
    if(changed){
      if(chart?.resident && chart.resident!==live)chart.resident.destroy()
      bounds=undefined
      pending=undefined
    }
    if(!keepView){view=home();focus=noFilter()}
    if(changed){brushDrag=null;drag=null;fingers.clear();inspectingDot=null}
    chart=next
    scene=built
    active=-1
    inspecting++
    overlay.setAttribute("aria-label",chart.title+" · "+chart.kind+". "+count()+
      " points. "+(scene.spatial?"Arrow keys rotate. Shift and arrow keys inspect values.":"Arrow keys inspect values."))
    if(live?.links)overlay.setAttribute("aria-label",chart.title+" · linked 3D cloud with "+count()+" points. Drag the main view to rotate. Drag over the projection or histogram to select. Shift and arrows move the slice. Escape clears.")
    if(live?.density)overlay.setAttribute("aria-label",chart.title+" · "+count()+" samples. Drag to pan, scroll or pinch to zoom, click to inspect. Shift and arrows step through rows.")
    overlay.style.touchAction=scene.spatial||live?.density?"none":"pan-y"
    overlay.style.cursor=scene.spatial?"grab":"crosshair"
    draw()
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
        try{recover(next,error.message)}catch(failed){onError(failed);throw failed}
      })
      // Unobserved views still report errors to the application's callback.
      pending.catch(()=>{})
    }
  }
  async function ready(){
    await pending
    await engine.ready?.()
  }
  const observer=new ResizeObserver(()=>{
    if(dead||!chart)return
    try{update(chart,true)}catch(e){onError(e)}
  })
  observer.observe(root)
  return {
    update,reset,zoom,rotate,redraw:draw,
    brush:rect=>setFilter({brush:rect},true),
    slice:range=>setFilter({slice:range},true),
    clearSelection:()=>setFilter(noFilter(),true),
    get focus(){return structuredClone(focus)},
    async selection(){
      if(!scene?.resident?.links)throw Error("Chart has no linked views")
      if(frame){cancelAnimationFrame(frame);frame=0;draw()}
      return scene.resident.selection()
    },
    ready,
    get scene(){return scene},
    get renderer(){return engine.name},
    get model(){return chart},
    get view(){return {...view}},
    recolor(next){colors.splice(0,colors.length,...next);schedule()},
    async png(){
      if(!chart)throw new Error("No chart")
      await pending
      active=-1;draw()
      const out=document.createElement("canvas")
      const ctx=out.getContext("2d")
      const dpr=surface.width/cam.width
      out.width=surface.width;out.height=surface.height+Math.ceil(64*dpr)
      ctx.fillStyle=colors[6];ctx.fillRect(0,0,out.width,out.height)
      ctx.drawImage(surface,0,out.height-surface.height)
      ctx.drawImage(overlay,0,out.height-overlay.height)
      ctx.scale(dpr,dpr)
      ctx.fillStyle=colors[4];ctx.font="600 18px system-ui"
      ctx.fillText(chart.title,14,25,cam.width-28)
      ctx.font=font
      let x=14
      for(const s of chart.series){
        ctx.fillStyle=colors[s.color];ctx.fillRect(x,40,10,10)
        ctx.fillStyle=colors[4];ctx.fillText(s.name,x+15,50)
        x+=ctx.measureText(s.name).width+35
      }
      return new Promise((resolve,reject)=>out.toBlob(b=>b?resolve(b):reject(new Error("PNG encoding failed"))))
    },
    destroy(){dead=true;chart?.resident?.destroy();observer.disconnect();cancelAnimationFrame(frame);engine.destroy();root.replaceChildren()}
  }
}
