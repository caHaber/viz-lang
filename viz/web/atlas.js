import {orbitMath, surfaceCamera, spaceCamera, navigateCanvas} from "./navigation.js"
import {createPlanetRenderer} from "./planets.js"
import {orbitalSeries, paintPath, paintVehicle, inShadowOfBody} from "./space.js"

;(async()=>{
applyPalette("coast")
const data=/*ATLAS_DATA*/{}
const maps=/*PLANET_MAPS*/{}
const source=/*ORBIT_SOURCE*/""
const $=id=>document.getElementById(id)
const $$=selector=>[...document.querySelectorAll(selector)]
const press=(button,value)=>button.setAttribute("aria-pressed",String(value))
const canvas=$("globe"),ctx=canvas.getContext("2d"),base=$("base")
const graph=$("timeline"),curve=graph.getContext("2d"),list=$("feature-list")
const {unit,bound,sub,mul,add,globe,cross,lonlat,rad}=orbitMath
const integer=x=>Math.round(x).toLocaleString("en-US")
const angle=(v,c)=>Math.abs(v).toFixed(2)+"° "+c[+(v<0)]
const coords=(lon,lat)=>angle(lat,"NS")+"   "+angle(lon,"EW")
const node=(tag,content,cls="")=>{const n=document.createElement(tag);n.textContent=content;n.className=cls;return n}
const isHttp=location.protocol.startsWith("http")
if(isHttp&&!location.pathname.endsWith(".html"))$("gallery").href="/examples"
if(isHttp&&location.pathname.endsWith(".html"))$("gallery").href="./index.html"
if(!isHttp)$("gallery").href="viz-lang-Studio.html"
if(!isHttp)$("gallery").textContent="Studio ↗"
const earthPlaces=[
 {name:'Auckland',type:'CITY',lat: -36.85,lon:174.76,note:'Tāmaki Makaurau · South Pacific'},
 {name:'Cairo',type:'CITY',lat:30.04,lon:31.24,note:'Nile Delta · North Africa'},
 {name:'Cape Town',type:'CITY',lat:-33.92,lon:18.42,note:'Table Bay · South Atlantic'},
 {name:'Kyoto',type:'CITY',lat:35.01,lon:135.77,note:'Honshu · Japan'},
 {name:'Reykjavík',type:'CITY',lat:64.15,lon:-21.94,note:'Faxaflói Bay · Iceland'},
 {name:'Quito',type:'CITY',lat:-0.18,lon:-78.47,note:'Andean highlands · Ecuador'},
 {name:'Uluru',type:'LANDMARK',lat:-25.34,lon:131.04,note:'Anangu Country · Australia'},
 {name:'Challenger Deep',type:'OCEAN',lat:11.35,lon:142.2,note:'Mariana Trench · western Pacific'}
].map((x,i)=>({...x,id:'earth-'+i,body:'Earth',frame:'WGS84',approval:'Reference place',diameter:null,source_url:null}));
const moonFeatures=(data.moon?.features||[]).map((x,i)=>({id:'moon-'+i,name:x.name,type:(x.type||'FEATURE').split(',')[0].toUpperCase(),lat:x.latitude_deg,lon:x.longitude_deg_east,note:x.origin||x.quadrangle||'',diameter:x.diameter_km,approval:x.approval,approval_date:x.approval_date,source_url:x.source_url,frame:x.frame,body:'Moon'}));
const sites=(data.sites?.sites||[]).map((x,i)=>({id:'site-'+i,name:x.mission,type:'LANDING SITE',lat:x.latitude_deg,lon:x.longitude_deg_east,note:x.site,body:'Moon',frame:data.sites.coordinate_frame,source_url:data.sites.source}));

const runtime=await createRuntime(wasmBytes())
const points=[...earthPlaces,...moonFeatures,...sites].map(p=>[p.lon,p.lat])
const vectors=runtime.sphere(points)
;[...earthPlaces,...moonFeatures,...sites].forEach((p,i)=>{
  const [x,y,z]=vectors[i]
  p.vector=[-y,x,z]
})
const [renderer,series]=await Promise.all([
  createPlanetRenderer(base,runtime,maps,data.earth,{software:new URLSearchParams(location.search).has("software")}),
  orbitalSeries(runtime,source)
])
$("backend").textContent="Wasm · "+renderer.backend
if(renderer.reason)$("backend").title=renderer.reason
$("orbit-source").textContent=source
const places={earth:earthPlaces,moon:[...moonFeatures,...sites]}
const map=surfaceCamera(),view=spaceCamera()
const naturalLight=unit([.48,-.8,.75])
const state={body:"earth",t:0,trueScale:false,target:"wide",grid:false,outline:false,path:true,playing:false}
let space=false,launch=false,active=null,filter="all",visiblePlaces=[],hovered=null,markers=[]
let width=1,height=1,ratio=1,frame=0,sample,prevTime=0,baseDirty=true,profileDirty=true
const hidden=(id,yes)=>$(id).hidden=yes
function schedule(redraw=true) {
  baseDirty||=redraw
  if(!frame)frame=requestAnimationFrame(paint)
}
function resize(){
  const rect=canvas.getBoundingClientRect()
  width=Math.max(rect.width,1);height=Math.max(rect.height,1);ratio=Math.min(devicePixelRatio||1,2)
  for(const layer of [canvas,base]){
    layer.width=Math.round(width*ratio);layer.height=Math.round(height*ratio)
  }
  ctx.setTransform(canvas.width/width,0,0,canvas.height/height,0,0)
  map.resize(width,height);view.resize(width,height)
  const g=graph.getBoundingClientRect()
  graph.width=Math.max(1,Math.round(g.width*ratio));graph.height=Math.max(1,Math.round(g.height*ratio))
  curve.setTransform(ratio,0,0,ratio,0,0)
  profileDirty=true;schedule()
}
function indexed(){
  return places[state.body]||[]
}
function renderList(){
  const query=$("search").value.trim().toLocaleLowerCase()
  visiblePlaces=indexed().filter(p=>(filter==="all"||p.type.toLowerCase().includes(filter))&&
    (!query||[p.name,p.type,p.note].join(" ").toLocaleLowerCase().includes(query)))
  $("feature-count").textContent=String(visiblePlaces.length).padStart(2,"0")
  list.replaceChildren()
  for(const place of visiblePlaces){
    const row=node("button","","feature"+(place.type==="LANDING SITE"?" landing":""))
    row.append(node("span",place.name),node("small",place.type))
    row.dataset.id=place.id;press(row,active?.id===place.id)
    row.onclick=()=>select(place)
    row.onpointerenter=()=>{hovered=place;schedule(false)}
    row.onpointerleave=()=>{hovered=null;schedule(false)}
    list.append(row)
  }
  if(!visiblePlaces.length)list.append(node("p","No matching places. Try a name or a feature type."))
  $$("[data-filter]").forEach(b=>press(b,b.dataset.filter===filter))
  schedule(false)
}
function describe(place){
  const detail=$("detail")
  detail.replaceChildren()
  if(!place){
    detail.append(node("small","Explore the surface"),node("h2","Pick a location"),
      node("p","Choose a marker or a name to centre the view and inspect its coordinates and reference frame."))
    return
  }
  const link=runtime.match({left:[{id:place.id}],right:indexed().map(p=>({key:p.id,name:p.name,frame:p.frame})),
    on:{left:"id",right:"key"}})
  const meta=link.rows[0]?.right
  const title=node("div","","spread"),focus=node("button","Centre ↗","locate")
  focus.onclick=()=>select(place)
  title.append(node("h2",meta?.name||place.name),focus)
  detail.append(node("small",coords(place.lon,place.lat)),title,node("p",place.note||place.type))
  if(place.diameter)detail.append(node("p","Diameter ≈ "+Number(place.diameter).toLocaleString("en-US")+" km","diameter"))
  if(meta){
    const field=node(place.source_url?"a":"span",meta.frame.split(/[,;]/)[0]+" · catalog record linked","joined")
    field.title=meta.frame
    if(place.source_url){field.href=place.source_url;field.target="_blank";field.rel="noreferrer"}
    detail.append(field)
  }
}
function select(place){
  if(typeof place==="string")place=indexed().find(p=>p.name===place||p.id===place)
  if(!place||space)return
  active=place;hovered=null
  map.center(place.lon,place.lat,Math.max(map.zoom,place.body==="Moon"?3.2:2.2))
  for(const button of list.children){
    const chosen=button.dataset.id===place.id
    press(button,chosen)
    if(chosen)button.scrollIntoView({block:"nearest"})
  }
  describe(place);schedule()
}
function gridStep(){
  if(!state.grid)return 0
  const span=map.flat?360:130,angle=span/map.zoom
  return [45,30,15,10,5,2,1,.5,.25,.1].find(x=>angle/x>=5)||.1
}
function marker(x,y,label,kind,chosen,blocked=[]) {
  const site=kind==="LANDING SITE",color=site?"#a6e6db":"#ff975b"
  ctx.save()
  ctx.beginPath();ctx.fillStyle=color;ctx.strokeStyle="#142036";ctx.lineWidth=1.6
  const r=chosen?5.8:4.3
  if(site)ctx.rect(x-r,y-r,2*r,2*r);else ctx.arc(x,y,r,0,Math.PI*2)
  ctx.fill();ctx.stroke()
  if(chosen){
    ctx.beginPath();ctx.arc(x,y,r+4,0,Math.PI*2);ctx.strokeStyle="white";ctx.lineWidth=1.3;ctx.stroke()
  }
  ctx.font=(chosen?"600 ":"")+"12px system-ui"
  const w=Math.ceil(ctx.measureText(label).width)+14,h=24
  const opts=[[x+13,y-h/2],[x-w-13,y-h/2],[x-w/2,y-39],[x-w/2,y+15]]
  const free=opts.find(([a,b])=>a>2&&a+w<width-2&&b>2&&b+h<height-2&&
    !blocked.some(([l,t,r,d])=>a+w+4>l&&a-4<r&&b+h+4>t&&b-4<d))
  if(free||chosen){
    const [a,b]=free||[bound(x+13,3,Math.max(3,width-w-3)),bound(y-h/2,3,height-h-3)]
    blocked.push([a,b,a+w,b+h])
    ctx.fillStyle=chosen?"#f7f6f1":"#0c1b31c9";ctx.beginPath();ctx.roundRect(a,b,w,h,3);ctx.fill()
    ctx.fillStyle=chosen?"#161e4a":"#f7f6f1";ctx.textBaseline="middle";ctx.fillText(label,a+7,b+h/2)
  }
  ctx.restore()
}
function rim(place){
  // A diameter is a catalogue scalar. The small circle is an angular scale
  // guide on the reference sphere, not a measurement of the crater outline.
  if(!place.diameter||!place.type.includes("CRATER"))return
  const n=place.vector,u=unit(cross(n,[0,0,1])),v=cross(n,u),angle=place.diameter/(2*series.moon)
  ctx.save();ctx.strokeStyle="#ffb27b";ctx.lineWidth=1.4;ctx.setLineDash([3,3]);ctx.beginPath()
  let old
  for(let i=0;i<=128;i++){
    const t=i*Math.PI/64
    const p=add(mul(n,Math.cos(angle)),mul(add(mul(u,Math.cos(t)),mul(v,Math.sin(t))),Math.sin(angle)))
    const xy=map.project(...lonlat(p),p)
    if(xy.visible){
      if(old?.visible&&Math.abs(xy.x-old.x)<width/2)ctx.lineTo(xy.x,xy.y)
      else ctx.moveTo(xy.x,xy.y)
    }
    old=xy
  }
  ctx.stroke();ctx.restore()
}
function mapOverlay(){
  if(active&&visiblePlaces.includes(active))rim(active)
  markers=[]
  const blocked=[[0,0,138,70],[width-69,0,width,244],[0,height-66,185,height]]
  const sorted=visiblePlaces.slice().sort((a,b)=>Number(b===active||b===hovered)-Number(a===active||a===hovered))
  for(const p of sorted){
    const pos=map.project(p.lon,p.lat,p.vector)
    if(pos.depth<0||pos.y<0||pos.y>height)continue
    const copies=map.flat?[pos.x,pos.x-map.size,pos.x+map.size]:[pos.x]
    for(const x of copies){
      if(x<0||x>width)continue
      marker(x,pos.y,p.name,p.type,p===active||p===hovered,blocked)
      markers.push({x,y:pos.y,place:p})
    }
  }
  $("mode-name").textContent=map.flat?"PLATE CARRÉE":"GLOBE"
  $("coords").textContent=coords(...map.position())
  const radius=state.body==="earth"?series.earth:series.moon
  const per=radius*(map.flat?Math.cos(map.position()[1]*rad)*Math.PI*2:1)/map.size
  $("scale").textContent=map.zoom.toFixed(1)+"× · "+Number(per.toPrecision(3))+" km/px at centre"
}

function bodyPoint(){
  if(state.target==="moon")return sample.moon
  if(state.target==="craft")return sample.craft.position
  return sample.earth
}
function updateTime(t){
  state.t=bound(t,0,1)
  sample=series.state(launch,state.t,state.trueScale)
  view.follow(bodyPoint())
  view.outside([sample.earth,sample.moon])
  profileDirty=true
  schedule()
}
function setTarget(target){
  state.target=target
  $$("[data-target]").forEach(button=>press(button,button.dataset.target===target))
  if(target==="wide")view.fit([0,0,0],launch?21500:1180000,...(launch?[-83,38]:[-71,34]))
  else if(target==="craft")view.fit(sample.craft.position,3250,...series.craftView)
  else view.fit(bodyPoint(),bodyPoint()[3]*3.35,...(target==="moon"?lonlat(mul(sample.moon,-1)):[-22,26]))
  schedule()
}
function fit(){
  if(space)setTarget("wide")
  else{
    active=null;hovered=null
    map.center(state.body==="earth"?13:0,map.flat?0:state.body==="earth"?23:3,1)
    describe(null)
    for(const row of list.children)press(row,false)
    schedule()
  }
}
function play(on){
  state.playing=on
  if(on&&state.t>=1)updateTime(0)
  prevTime=0;$("play").textContent=on?"Pause":"Play"
  press($("play"),on)
  schedule(false)
}
function showProfile(){
  const w=graph.clientWidth,h=graph.clientHeight
  if(!w||!h)return
  const profile=launch?series.altitude:series.range
  const maxX=profile.at(-1)[0]
  const lo=launch?0:profile[0][1],hi=launch?400:profile[256][1]
  const xx=x=>6+(w-12)*x/maxX,yy=v=>h-10-(h-22)*(v-lo)/(hi-lo)
  const val=launch?sample.craft.altitude:sample.moonState.distance_km
  const x=xx(state.t*maxX),y=yy(val)
  curve.clearRect(0,0,w,h)
  curve.lineWidth=1;curve.strokeStyle="#d5dbd8"
  for(let i=0;i<=2;i++){
    const y=yy(lo+i/2*(hi-lo))
    curve.beginPath();curve.moveTo(0,y);curve.lineTo(w,y);curve.stroke()
  }
  const path=new Path2D()
  profile.forEach(([x,y],i)=>{if(!i)path.moveTo(xx(x),yy(y));else path.lineTo(xx(x),yy(y))})
  curve.lineWidth=2;curve.strokeStyle="#202d85";curve.stroke(path)
  path.lineTo(xx(maxX),h);path.lineTo(xx(0),h);path.closePath()
  const g=curve.createLinearGradient(0,0,0,h)
  g.addColorStop(0,"#a6e6dbba");g.addColorStop(1,"#a6e6db10");curve.fillStyle=g;curve.fill(path)
  curve.beginPath();curve.moveTo(x,0);curve.lineTo(x,h);curve.lineWidth=1.2;curve.strokeStyle="#de4500";curve.stroke()
  curve.beginPath();curve.arc(x,y,4.6,0,2*Math.PI);curve.fillStyle="#de4500";curve.fill()
  curve.lineWidth=1.4;curve.strokeStyle="white";curve.stroke()
  $("time").value=Math.round(state.t*10000)
  $("metric").textContent=launch?val.toFixed(1):integer(val)
  $("flight-time").textContent=launch?"T + "+sample.craft.minute.toFixed(1)+" min":"Day "+sample.day.toFixed(2)
  $("time").setAttribute("aria-valuetext",$("flight-time").textContent)
  $("value-a").textContent=launch?sample.craft.stage:(sample.moonState.speed_km_per_day/86400).toFixed(3)+" km/s"
  $("value-b").textContent=launch?"92.4 min":sample.moonState.true_anomaly_deg.toFixed(1)+"°"
  $("scale-text").textContent=sample.factor===1?"1× · physical":"12× · enlarged"
  profileDirty=false
}
function spaceOverlay(){
  const {earth,moon,craft}=sample,eye=view.eye
  if(state.path)paintPath(ctx,view,sample,state.t)
  markers=[]
  const blocked=[[0,0,205,78],[width-65,0,width,255],[0,height-68,230,height]]
  for(const [sphere,name,target,other] of [[earth,"Earth","earth",moon],[moon,"Moon","moon",earth]]){
    const screen=view.project(sphere)
    if(!screen.visible||inShadowOfBody(eye,sphere,[other]))continue
    const {x,y,depth}=screen
    const r=view.focal*sphere[3]/Math.sqrt(Math.max(1,depth*depth-sphere[3]**2))
    markers.push({x,y,r:Math.max(15,r),target})
    if(r<6)marker(x,y,name,"",false,blocked)
    else if(r<Math.min(width,height)*.27){
      ctx.save();ctx.strokeStyle="#c9e9ee96";ctx.lineWidth=1
      const d=x>width-140?-1:1,z=x+d*(r*.74+24)
      ctx.beginPath();ctx.moveTo(x+d*r*.71,y-r*.71);ctx.lineTo(z,y-r*.71-20);ctx.lineTo(z+d*14,y-r*.71-20);ctx.stroke()
      ctx.textAlign=d<0?"right":"left";ctx.fillStyle="#fff";ctx.font="500 13px system-ui"
      ctx.fillText(name,z+d*19,y-r*.71-16);ctx.restore()
    }
  }
  if(craft){
    const p=view.project(craft.position)
    if(p.visible&&!inShadowOfBody(eye,craft.position,[earth])){
      const q=view.project(add(craft.position,mul(unit(craft.velocity),20)))
      paintVehicle(ctx,p.x,p.y,q.x-p.x,q.y-p.y,craft.minute<series.ascent)
      markers.unshift({x:p.x,y:p.y,r:24,target:"craft"})
      ctx.save();ctx.fillStyle="#fff";ctx.font="500 12px system-ui";ctx.textAlign="center"
      ctx.shadowColor="black";ctx.shadowBlur=3;ctx.fillText(craft.altitude.toFixed(1)+" km",p.x,p.y-27);ctx.restore()
    }
  }
  $("map-caption").textContent=launch?"EARTH · FLIGHT MODEL":"EARTH–MOON SYSTEM"
  $("mode-name").textContent=(state.target==="wide"?"SYSTEM VIEW":"FOLLOW "+(state.target==="craft"?"VEHICLE":state.target.toUpperCase()))
    +" · "+(sample.factor===1?"TRUE SCALE":"BODIES ×12")
  $("coords").textContent=integer(view.distance)+" km to pivot"
  $("scale").textContent=Number((view.distance/view.focal).toPrecision(3)).toLocaleString("en-US",{maximumFractionDigits:3})+" km/px at pivot"
  if(profileDirty)showProfile()
}
function paint(now){
  frame=0
  if(space&&state.playing){
    if(prevTime){
      const dt=Math.min(now-prevTime,100)/1000
      const next=state.t+dt*Number($("speed").value)/(launch?75:30)
      updateTime(Math.min(1,next))
      if(next>=1)play(false)
    }
    prevTime=now
    if(state.playing)schedule(false)
  }
  const b=space?view.frame:map.frame
  if(baseDirty){
    renderer.frame({width,height,frame:b,mode:space?2:map.flat?1:0,
      spin:space?sample.spin:[0,0],focal:view.focal,pivot:view.pivot,distance:view.distance,
      earth:space?sample.earth:[0,0,0,1],moon:space?sample.moon:[0,0,0,1],
      center:map.position(),size:map.size,lunar:state.body==="moon",sun:naturalLight,
      grid:space?0:gridStep(),outline:state.outline&&state.body==="earth"})
    baseDirty=false
  }
  ctx.clearRect(0,0,width,height)
  $("needle").setAttribute("transform","rotate("+(space||!map.flat?Math.atan2(b[0][2],b[1][2])/rad:0)+" 16 16)")
  if(space)spaceOverlay()
  else mapOverlay()
  $("loading").hidden=true
}
function navigate(name,initial=false){
  if(!["earth","moon","orbit","launch"].includes(name))name="earth"
  play(false)
  state.body=name
  space=name==="orbit"||name==="launch";launch=name==="launch"
  if(!initial&&location.hash!=="#"+name)history.replaceState(null,"","#"+name)
  $$("[data-body]").forEach(button=>press(button,button.dataset.body===name))
  hidden("motion",!space);hidden("places",space)
  hidden("space-tools",!space);hidden("map-tools",space)
  $("north").disabled=!space&&map.flat
  $("hint").textContent=space?"Drag to orbit · Shift-drag to pan · Scroll to zoom":"Drag to move · Scroll or pinch to zoom"
  if(space){
    $("flight-title").textContent=launch?"To low orbit":"Lunar orbit"
    $("flight-type").textContent=launch?"Illustration":"Kepler model"
    $("metric-name").textContent=launch?"Altitude above Earth":"Centre-to-centre distance"
    $("start-time").textContent=launch?"Lift-off":"Perigee"
    $("end-time").textContent=launch?"101.4 min":"27.32 days"
    $("fact-a").textContent=launch?"Phase":"Orbital speed"
    $("fact-b").textContent=launch?"Orbit period":"True anomaly"
    $("event").textContent=launch?"Orbit entry":"Apogee"
    $("model-note").textContent=launch?
      "A fictional research flight. The ascent and vehicle symbol are illustrative. A circular Kepler orbit follows at 400 km.":
      "A mean lunar ellipse around Earth, starting at perigee. Distances follow the model. Use True scale for physical body radii."
    $("note").textContent=launch?"Illustrated flight · Time in minutes":"Idealised orbit · Elapsed days, no calendar epoch"
    hidden("size",launch)
    $$("[data-target]").forEach(b=>b.hidden=launch?b.dataset.target==="moon":b.dataset.target==="craft")
    state.target="wide"
    updateTime(launch?.054:.143)
    setTarget(launch?"craft":"wide")
  }else{
    const earth=name==="earth"
    $("index-title").textContent=earth?"Earth":"Moon"
    $("map-caption").textContent=name.toUpperCase()
    $("reference").textContent=earth?"WGS 84":"LOLA / DE421"
    $("search").placeholder=earth?"Find a place":"Find a feature or landing"
    $("note").textContent=earth?"WGS 84 coordinates · Spherical display":"Planetocentric coordinates · Longitudes positive east"
    hidden("style",!earth);hidden("filter-row",earth)
    $("search").value="";filter="all"
    renderList();fit()
  }
  document.title=$("index-title").textContent+" · Planetary atlas · viz-lang"
  if(space)document.title=$("flight-title").textContent+" · Planetary atlas · viz-lang"
  resize()
}
function zoom(factor,anchor){
  if(space){
    view.zoomBy(factor,anchor,[sample.earth,sample.moon])
    view.outside([sample.earth,sample.moon])
  }else map.zoomBy(factor,anchor)
  schedule()
}
function pan(x,y,shift){
  if(!space)map.pan(x,y)
  else{
    if(shift)view.pan(x,y)
    else view.orbit(view.middle,[width/2+x,height/2+y])
    view.outside([sample.earth,sample.moon])
  }
  schedule()
}
function north(){
  if(space)view.north();else map.north()
  schedule()
}
function pick(p){
  if(!p)return null
  let nearest=null,best=Infinity
  for(const mark of markers){
    const d=Math.hypot(p[0]-mark.x,p[1]-mark.y)
    if(d<(mark.r||16)&&d<best){nearest=mark;best=d}
  }
  return nearest
}
navigateCanvas(canvas,{
  gesture(from,to,factor,panMode){
    if(space){
      if(panMode)view.translate(from,to,factor,[sample.earth,sample.moon])
      else view.orbit(from,to)
      view.outside([sample.earth,sample.moon])
    }else map.gesture(from,to,factor)
    schedule()
  },
  click(p){
    const mark=pick(p)
    if(space){
      if(mark)setTarget(mark.target)
      else if(view.hit(p,sample.earth))setTarget("earth")
      else if(!launch&&view.hit(p,sample.moon))setTarget("moon")
    }else if(mark)select(mark.place)
  },
  hover(p){
    const mark=pick(p)
    canvas.style.cursor=mark?"pointer":"grab"
    if(space)return
    if(mark?.place!==hovered){hovered=mark?.place;schedule(false)}
    const coordinate=p&&map.unproject(p)
    $("coords").textContent=coords(...(coordinate||map.position()))
  },
  reset:fit,zoom,pan,north
})
$("search").oninput=()=>{hovered=null;renderList()}
$("search").onkeydown=e=>{if(e.key==="Enter"&&visiblePlaces[0])select(visiblePlaces[0])}
$$("[data-body]").forEach(b=>b.onclick=()=>navigate(b.dataset.body))
$$("[data-filter]").forEach(b=>b.onclick=()=>{filter=b.dataset.filter;$("search").value="";renderList()})
$$("[data-target]").forEach(b=>b.onclick=()=>setTarget(b.dataset.target))
$("projection").onclick=()=>{
  map.setFlat(!map.flat)
  $("projection").textContent=map.flat?"EQUIRECTANGULAR":"ORTHOGRAPHIC"
  $("north").disabled=map.flat
  schedule()
}
$("style").onclick=()=>{state.outline=!state.outline;press($("style"),state.outline);schedule()}
$("grid").onclick=()=>{state.grid=!state.grid;press($("grid"),state.grid);schedule()}
$("trail").onclick=()=>{state.path=!state.path;press($("trail"),state.path);schedule(false)}
$("size").onclick=()=>{
  state.trueScale=!state.trueScale;press($("size"),state.trueScale)
  updateTime(state.t)
  if(state.target!=="wide")setTarget(state.target)
}
$("plane").onclick=()=>{view.view(-90,90);view.outside([sample.earth,sample.moon]);schedule()}
$("north").onclick=north
$("zoom-in").onclick=()=>zoom(1.5)
$("zoom-out").onclick=()=>zoom(1/1.5)
$("reset").onclick=fit
$("play").onclick=()=>play(!state.playing)
$("time").oninput=()=>{play(false);updateTime(Number($("time").value)/10000)}
$("rewind").onclick=()=>{play(false);updateTime(0)}
$("event").onclick=()=>{play(false);updateTime(launch?series.ascent/series.end:.5)}
function scrub(e){
  const r=graph.getBoundingClientRect()
  updateTime((e.clientX-r.left-6)/(r.width-12))
}
graph.onpointerdown=e=>{play(false);graph.setPointerCapture(e.pointerId);scrub(e)}
graph.onpointermove=e=>{if(graph.hasPointerCapture(e.pointerId))scrub(e)}
$("expand").onclick=()=>{
  const full=document.body.classList.toggle("full")
  press($("expand"),full);$("expand").title=full?"Exit expanded view (Esc)":"Expand chart (F)"
  $("expand").setAttribute("aria-label",full?"Exit expanded view":"Expand chart")
  resize()
}
window.addEventListener("keydown",e=>{
  if(e.key==="Escape") {
    if(document.body.classList.contains("full"))$("expand").click()
    else if(state.playing)play(false)
    else $("search").blur()
  }
  if(e.target.tagName==="INPUT"||e.target.tagName==="SELECT"||e.ctrlKey||e.metaKey||e.altKey)return
  if(e.key==="/"&&!space){e.preventDefault();$("search").focus()}
  if(e.key.toLowerCase()==="f")$("expand").click()
  if(e.key===" "&&space&&e.target===canvas){e.preventDefault();play(!state.playing)}
})
window.addEventListener("hashchange",()=>navigate(location.hash.slice(1),true))
window.addEventListener("resize",resize)
new ResizeObserver(resize).observe($("globe").parentElement)
navigate(location.hash.slice(1),true)
await new Promise(resolve=>requestAnimationFrame(resolve))
window.vizAtlas={runtime,renderer,focus:select,map,view,state,series,get sample(){return sample},get markers(){return markers}}
})().catch(error=>{
  document.getElementById("loading").textContent="Unable to open the atlas. "+error.message
  console.error(error)
})
