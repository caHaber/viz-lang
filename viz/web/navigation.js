// Right-handed camera basis shared by maps, orbital views and picking.
// The third row points from the target to the viewer.
export const orbitMath=(()=>{
  const rad=Math.PI/180
  const dot=(a,b)=>a[0]*b[0]+a[1]*b[1]+a[2]*b[2]
  const cross=(a,b)=>[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
  const mul=(a,n)=>[a[0]*n,a[1]*n,a[2]*n]
  const add=(a,b)=>[a[0]+b[0],a[1]+b[1],a[2]+b[2]]
  const sub=(a,b)=>[a[0]-b[0],a[1]-b[1],a[2]-b[2]]
  const unit=a=>mul(a,1/(Math.hypot(...a)||1))
  const bound=(v,min,max)=>Math.max(min,Math.min(max,v))
  const wrap=v=>v-360*Math.floor((v+180)/360)
  const globe=(lon,lat)=>[Math.cos(lon*rad)*Math.cos(lat*rad),Math.sin(lon*rad)*Math.cos(lat*rad),Math.sin(lat*rad)]
  const lonlat=v=>[wrap(Math.atan2(v[1],v[0])/rad),Math.asin(bound(v[2],-1,1))/rad]
  const basis=(lon,lat)=>{
    const back=globe(lon,lat),right=[-Math.sin(lon*rad),Math.cos(lon*rad),0]
    return [right,cross(back,right),back]
  }
  const toEye=(basis,p)=>basis.map(axis=>dot(axis,p))
  const toWorld=(basis,p)=>add(add(mul(basis[0],p[0]),mul(basis[1],p[1])),mul(basis[2],p[2]))
  function rotate(p,axis,angle){
    const c=Math.cos(angle),s=Math.sin(angle)
    return add(add(mul(p,c),mul(cross(axis,p),s)),mul(axis,dot(axis,p)*(1-c)))
  }
  function turn(b,axis,angle){
    // Matrix multiplication R * B rotates the old screen vector into the
    // new one. Re-orthogonalize after each turn to avoid long-drag drift.
    const r=unit(toWorld(b,rotate([1,0,0],axis,-angle)))
    const f=unit(toWorld(b,rotate([0,0,1],axis,-angle)))
    const u=unit(cross(f,r))
    return [cross(u,f),u,f]
  }
  function align(b,a,z){
    const axis=cross(a,z),n=Math.hypot(...axis),d=bound(dot(a,z),-1,1)
    if(n<1e-10)return d>0?b:turn(b,unit(cross(a,Math.abs(a[0])>.9?[0,1,0]:[1,0,0])),Math.PI)
    return turn(b,mul(axis,1/n),Math.atan2(n,d))
  }
  function ball(p,center,radius,strict=false){
    const x=(p[0]-center[0])/radius, y=(center[1]-p[1])/radius
    const r=x*x+y*y
    return r>1 ? (strict?null:unit([x,y,0])):[x,y,Math.sqrt(Math.max(0,1-r))]
  }
  return {rad,dot,cross,mul,add,sub,unit,bound,wrap,globe,lonlat,basis,toEye,toWorld,turn,align,ball,rotate}
})()

export function surfaceCamera(lon=0,lat=0){
  const {bound,wrap,basis,lonlat,ball,align,toEye,toWorld,turn,globe}=orbitMath
  let frame=basis(lon,lat),center=[lon,lat],flat=false,width=800,height=500,zoom=1
  const middle=()=>[width/2,height/2]
  const size=()=>flat?Math.min(width,height*2)*zoom:Math.min(width,height)*.435*zoom
  const position=()=>flat?center.slice():lonlat(frame[2])
  const planeLimit=()=>Math.max(0,90-height*180/size())
  const limit=()=>{center[0]=wrap(center[0]);center[1]=bound(center[1],-planeLimit(),planeLimit())}
  function unproject(p,strict=true){
    const [x,y]=middle(),s=size()
    if(flat){
      const lat=center[1]-(p[1]-y)*360/s
      return strict&&Math.abs(lat)>90?null:[wrap(center[0]+(p[0]-x)*360/s),bound(lat,-90,90)]
    }
    const v=ball(p,[x,y],s,strict)
    return v?lonlat(toWorld(frame,v)):null
  }
  function project(lon,lat,vector){
    const [cx,cy]=middle(),s=size()
    const v=flat?[wrap(lon-center[0])/360,(lat-center[1])/360,1]:toEye(frame,vector||globe(lon,lat))
    const x=cx+v[0]*s,y=cy-v[1]*s
    return {x,y,visible:v[2]>=0&&x>=0&&y>=0&&x<=width&&y<=height,depth:v[2]}
  }
  function gesture(from,to,factor=1){
    if(!Number.isFinite(factor)||factor<=0)return
    const old=size(),mid=middle()
    zoom=bound(zoom*factor,flat?1:.65,64)
    const now=size()
    if(flat){
      center[0]+=360*((from[0]-mid[0])/old-(to[0]-mid[0])/now)
      center[1]-=360*((from[1]-mid[1])/old-(to[1]-mid[1])/now)
      limit()
    }else{
      const before=ball(from,mid,old,true),after=ball(to,mid,now,true)
      if(before&&after)frame=align(frame,before,after)
      else if(from[0]!==to[0]||from[1]!==to[1]){
        frame=turn(turn(frame,[0,1,0],(to[0]-from[0])/now),[1,0,0],(to[1]-from[1])/now)
      }
    }
  }
  function setCenter(lon,lat,z=zoom){
    center=[wrap(lon),bound(lat,-90,90)]
    frame=basis(...center)
    zoom=bound(z,flat?1:.65,64)
    if(flat)limit()
  }
  return {
    resize(w,h){width=Math.max(1,w);height=Math.max(1,h);if(flat)limit()},
    project,unproject,gesture,position,
    center:setCenter,
    pan(dx,dy){const p=middle();gesture(p,[p[0]+dx,p[1]+dy])},
    zoomBy(factor,p=middle()){gesture(p,p,factor)},
    north(){frame=basis(...position())},
    setFlat(next){
      const loc=position()
      flat=next
      setCenter(...loc,Math.max(1,zoom))
    },
    get frame(){return frame},get zoom(){return zoom},get flat(){return flat},get size(){return size()},
    get middle(){return middle()},get width(){return width},get height(){return height}
  }
}

// Mouse, pen and touch use the same CSS-pixel geometry. Rebase a gesture
// when fingers are added or lifted. Never turn an ending pinch into a click.
export function navigateCanvas(canvas,{gesture,click,hover,reset,zoom,pan,north}){
  const pointers=new Map()
  let moved=false,origin,auxiliary=false
  const at=e=>{const r=canvas.getBoundingClientRect();return [e.clientX-r.left,e.clientY-r.top]}
  const midpoint=()=>{
    const [a,b]=pointers.values()
    return b?[(a[0]+b[0])/2,(a[1]+b[1])/2]:a
  }
  const length=()=>{
    const [a,b]=pointers.values()
    return b?Math.max(1,Math.hypot(a[0]-b[0],a[1]-b[1])):1
  }
  canvas.oncontextmenu=e=>e.preventDefault()
  canvas.onpointerdown=e=>{
    if(e.button>2)return
    canvas.focus({preventScroll:true})
    canvas.setPointerCapture(e.pointerId)
    pointers.set(e.pointerId,at(e))
    if(pointers.size===1){moved=false;origin=at(e);auxiliary=e.button!==0||e.shiftKey}
    else moved=true
    canvas.style.cursor="grabbing"
  }
  canvas.onpointermove=e=>{
    const p=at(e)
    if(!pointers.has(e.pointerId)){if(!pointers.size)hover?.(p);return}
    if(!moved&&Math.hypot(p[0]-origin[0],p[1]-origin[1])<2)return
    moved=true
    const prev=midpoint(),was=length()
    pointers.set(e.pointerId,p)
    gesture(prev,midpoint(),length()/was,auxiliary||pointers.size>1,pointers.size>1)
  }
  canvas.onpointerup=canvas.onpointercancel=canvas.onlostpointercapture=e=>{
    if(!pointers.delete(e.pointerId))return
    if(!pointers.size){
      if(!moved&&!auxiliary&&e.type==="pointerup")click?.(at(e))
      canvas.style.cursor="grab"
    }
  }
  canvas.onpointerleave=()=>{if(!pointers.size)hover?.(null)}
  canvas.ondblclick=e=>{e.preventDefault();zoom(e.shiftKey?.5:2,at(e))}
  canvas.addEventListener("wheel",e=>{
    e.preventDefault()
    const change=e.deltaY*(e.deltaMode===1?16:e.deltaMode===2?canvas.clientHeight:1)
    if(e.shiftKey&&!e.ctrlKey)pan(-e.deltaX||-change,0)
    else zoom(Math.exp(-orbitMath.bound(change*(e.ctrlKey?.009:.00235),-.95,.95)),at(e))
  },{passive:false})
  canvas.onkeydown=e=>{
    if(e.altKey||e.ctrlKey||e.metaKey)return
    const k=e.key
    if(k==="Home"||k==="0")reset()
    else if(k==="+"||k==="=")zoom(1.35)
    else if(k==="-")zoom(1/1.35)
    else if(k.toLowerCase()==="n")north()
    else if(k.startsWith("Arrow"))pan(((k==="ArrowLeft")-(k==="ArrowRight"))*42,((k==="ArrowUp")-(k==="ArrowDown"))*42,e.shiftKey)
    else return
    e.preventDefault()
  }
}

// Perspective camera in world kilometres. The moving target and the manual
// pan offset are independent, so a scrub follows a body without a camera jump.
export function spaceCamera() {
  const {add,sub,mul,dot,basis,align,ball,bound,toWorld,toEye,lonlat}=orbitMath
  let width=800,height=400,frame=basis(-68,35),anchor=[0,0,0],offset=[0,0,0],distance=1320000
  const focal=()=>1.22*Math.min(width,height)
  const center=()=>[width/2,height/2]
  const pivot=()=>add(anchor,offset)
  const eye=()=>add(pivot(),mul(frame[2],distance))
  function project(world){
    const [x,y,z]=toEye(frame,sub(world,pivot())),depth=distance-z
    const u=width/2+focal()*x/depth,v=height/2-focal()*y/depth
    return {x:u,y:v,depth,visible:depth>0&&u>=0&&v>=0&&u<=width&&v<=height}
  }
  function ray(p){
    return orbitMath.unit(toWorld(frame,[p[0]-width/2,height/2-p[1],-focal()]))
  }
  function hit(p,sphere){
    const d=ray(p),delta=sub(sphere,eye()),along=dot(delta,d),r=sphere[3]
    const closest=sub(delta,mul(d,along)),h=r*r-dot(closest,closest)
    if(h<0||along<0)return null
    const t=along-Math.sqrt(h)
    return t>0?add(eye(),mul(d,t)):null
  }
  function orbit(from,to){
    const r=.61*Math.min(width,height)
    frame=align(frame,ball(from,center(),r),ball(to,center(),r))
  }
  function translate(from,to,factor=1,spheres=[]){
    // Keep a picked surface point under the pointer. In empty space the
    // reference is the pivot plane. Reject dolly through the picked surface.
    const hits=spheres.map(s=>hit(from,s)).filter(Boolean).map(p=>project(p).depth)
    const depth=Math.min(...hits),plane=Number.isFinite(depth)?depth:distance
    const step=bound(plane*(1-1/factor),distance-15000000,Math.min(distance-1,plane-.05))
    const delta=(a,b,mid)=>((a-mid)*plane-(b-mid)*(plane-step))/focal()
    const shift=toWorld(frame,[delta(from[0],to[0],width/2),-delta(from[1],to[1],height/2),0])
    offset=add(offset,shift)
    distance-=step
  }
  function outside(spheres){
    // A trackball orbit can rotate a panned camera into a body.
    for(const body of spheres){
      const d=sub(eye(),body),n=Math.hypot(...d)
      if(n<body[3]+.05)offset=add(offset,mul(n?mul(d,1/n):frame[2],body[3]+.05-n))
    }
  }
  return {
    resize(w,h){width=Math.max(1,w);height=Math.max(1,h)},
    fit(location,d,lon=-68,lat=35){
      anchor=location.slice(0,3);offset=[0,0,0];distance=d;frame=basis(lon,lat)
    },
    follow(p){anchor=p.slice(0,3)},
    orbit,project,ray,hit,translate,outside,
    pan(dx,dy){translate(center(),[width/2+dx,height/2+dy])},
    zoomBy(factor,p=center(),spheres=[]){translate(p,p,factor,spheres)},
    north(){frame=basis(...lonlat(frame[2]))},
    view(lon,lat){frame=basis(lon,lat)},
    get focal(){return focal()},get frame(){return frame},get pivot(){return pivot()},
    get eye(){return eye()},get distance(){return distance},get middle(){return center()}
  }
}
