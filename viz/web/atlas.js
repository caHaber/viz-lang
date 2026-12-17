import {createRuntime,showWebGPUError} from "./engine.js"
import {linkedTime} from "./timeline.js"
import {orbitMath, surfaceCamera, spaceCamera, navigateCanvas} from "./navigation.js"
import {createPlanetRenderer,planetLayers} from "./planets.js"
import {orbitalSeries, paintPath, paintVehicle, inShadowOfBody} from "./space.js"
import {createAtlasMatch} from "./atlas-match.js"
import {checkAtlasScene, atlasSceneBytes, atlasSceneFrame} from "./atlas-scene.js"
import {checkAtlasPlacement,atlasEmbeddedGlb,atlasPortablePlacement,decodeAtlasGlb,atlasPlacementWorld,atlasPlacementFaces,atlasSphereMetres,atlasGlbBytes,atlasPlacementBytes,atlasDisplayScales} from "./atlas-placement.js"

;(async()=>{
applyPalette("coast")
const data=/*ATLAS_DATA*/{}
const maps=/*PLANET_MAPS*/{}
const source=/*ORBIT_SOURCE*/""
const placementExample=/*PLACEMENT*/{}
const matchExample=/*MATCH_EXAMPLE*/{}
const aircraftExample=/*AIRCRAFT*/""
const $=id=>document.getElementById(id)
const $$=selector=>[...document.querySelectorAll(selector)]
const press=(button,value)=>button.setAttribute("aria-pressed",String(value))
const canvas=$("globe"),base=$("base"),stage=canvas.parentElement
const graph=$("timeline"),list=$("feature-list")
const {unit,bound,sub,mul,add,globe,cross,lonlat,rad}=orbitMath
const integer=x=>Math.round(x).toLocaleString("en-US")
const angle=(v,c)=>Math.abs(v).toFixed(2)+"° "+c[+(v<0)]
const coords=(lon,lat)=>angle(lat,"NS")+"   "+angle(lon,"EW")
const node=(tag,content,cls="")=>{const n=document.createElement(tag);n.textContent=content;n.className=cls;return n}
const isHttp=location.protocol.startsWith("http")
if(isHttp&&!location.pathname.endsWith(".html"))$("gallery").href="/examples"
if(isHttp&&location.pathname.endsWith(".html"))$("gallery").href="./examples.html"
if(!isHttp)$("gallery").href="viz-lang-Studio.html"
if(!isHttp)$("gallery").textContent="Studio ↗"
if(!isHttp||location.pathname.endsWith(".html"))$("flight-instruments").href="./viz-lang-Instruments.html"
const studioPage=!isHttp||location.pathname.endsWith(".html")?"./viz-lang-Studio.html":"/studio"
const studioStudies=$$("#studio-study-links a")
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
let runtime,renderer,stopped=false,atlasOperational=false
let releaseScene=()=>{}
function stop(){
  if(stopped)return false
  stopped=true
  atlasOperational=false
  releaseScene()
  renderer?.destroy()
  runtime?.destroy()
  return true
}
function graphicsFailed(error){
  if(!stop())return
  document.body.classList.remove("full")
  $("backend").textContent="WebGPU unavailable"
  $$(".stage > .strip, main > aside").forEach(section=>{section.inert=true;section.hidden=true})
  $$("[data-body]").forEach(button=>{button.disabled=true})
  showWebGPUError(stage,error)
}
let device
try{
  if(!navigator.gpu)throw Error("WebGPU is unavailable.")
  runtime=await createRuntime(wasmBytes())
  device=await runtime.device()
  if(!device)throw Error("No WebGPU adapter.")
}catch(error){
  graphicsFailed(error)
  return
}
device.lost.then(info=>graphicsFailed("WebGPU device lost"+(info.message?": "+info.message:".")))
const lunarStarted=performance.now()
const lunarCatalogues=runtime.lunarCatalogues(data.moon,data.sites)
const lunarIngestionMs=performance.now()-lunarStarted
const lunarSources={
  gazetteer:{label:"USGS / IAU",...lunarCatalogues.gazetteer},
  apollo:{label:"NASA NSSDC",...lunarCatalogues.apollo},
}
const lunarPlaces=Object.values(lunarSources).flatMap(collection=>collection.features.map(x=>({
  id:x.id,name:x.name,type:x.feature_type.split(",")[0].toUpperCase(),lat:x.latitude_deg,lon:x.longitude_deg_east,
  note:x.note||x.quadrangle||"",diameter:x.diameter_km,approval:x.approval,approval_date:x.approval_date,
  quadrangle:x.quadrangle,source_url:x.source_url,frame:x.frame,body:"Moon",collection:collection.collection,
})))
const lunarIdentities=new Map(lunarPlaces.map(p=>[p.id,p]))
const points=[...earthPlaces,...lunarPlaces].map(p=>[p.lon,p.lat])
const vectors=runtime.sphere(points)
;[...earthPlaces,...lunarPlaces].forEach((p,i)=>{
  const [x,y,z]=vectors[i]
  p.vector=[-y,x,z]
})
const initialRoute=location.hash.slice(1)
const initialLayers=planetLayers({mode:["launch","orbit"].includes(initialRoute)?2:0,
  lunar:initialRoute==="moon",outline:initialRoute==="match"})
const [,series]=await Promise.all([
  createPlanetRenderer(base,device,runtime.planet(),maps,data.earth,{
    initial:initialLayers,
    onMaterial:key=>{if(atlasOperational&&planetLayers(materialView()).includes(key))schedule()}
  }).then(value=>{if(stopped)value.destroy();else renderer=value}),
  orbitalSeries(runtime,source)
]).catch(error=>{graphicsFailed(error);return []})
if(stopped)return
// Drawing contexts for labels, paths and controls are created only after
// the WebGPU planetary renderer is available.
const ctx=canvas.getContext("2d"),curve=graph.getContext("2d")
$("backend").textContent="Wasm · WebGPU"
$("orbit-source").textContent=source
const places={earth:earthPlaces,moon:lunarPlaces,local:[]}
const map=surfaceCamera(),view=spaceCamera()
const naturalLight=unit([.48,-.8,.75])
const state={body:"earth",t:0,trueScale:false,target:"wide",grid:false,outline:false,path:true,playing:false}
let space=false,launch=false,active=null,filter="all",visiblePlaces=[],hovered=null,markers=[]
let lunarLayer="gazetteer",lunarSelectionMs=null
let localScene,sceneRequest=0,placedModel,placementRequest=0,placementFaceCount=0
let localHash="local",privateLayers,matchStudy,matchProjection,matchOutline
let width=1,height=1,ratio=1,frame=0,sample,prevTime=0,baseDirty=true,profileDirty=true
const hidden=(id,yes)=>$(id).hidden=yes
function schedule(redraw=true) {
  if(stopped)return
  baseDirty||=redraw
  if(!frame)frame=requestAnimationFrame(paint)
}
function materialView(){
  return {mode:space?2:map.flat?1:0,lunar:state.body==="moon",
    outline:state.outline&&["earth","local","match"].includes(state.body)}
}
function materialStatus(status){
  const loading=$("loading")
  if(loading.dataset.state!==status.state){
    loading.dataset.state=status.state
    canvas.setAttribute("aria-busy",String(status.state==="loading"))
  }
  if(status.state==="ready"){loading.hidden=true;return}
  const labels={earth:"Earth imagery",moon:"lunar imagery",outline:"the land mask"}
  const names=status.keys.map(key=>labels[key]).join(" and ")
  const text=status.state==="unavailable"?"Unable to prepare "+names+". "+status.error:"Preparing "+names+"…"
  if(loading.textContent!==text)loading.textContent=text
  loading.hidden=false
}
function resize(){
  const rect=canvas.getBoundingClientRect()
  width=Math.max(rect.width,1);height=Math.max(rect.height,1);ratio=Math.min(devicePixelRatio||1,2)
  // Assigning either dimension clears every pixel, even if the size is
  // unchanged. A late matching ResizeObserver callback should keep the map.
  const w=Math.round(width*ratio),h=Math.round(height*ratio)
  for(const layer of [canvas,base]){
    if(layer.width!==w)layer.width=w
    if(layer.height!==h)layer.height=h
  }
  ctx.setTransform(canvas.width/width,0,0,canvas.height/height,0,0)
  map.resize(width,height);view.resize(width,height)
  const g=graph.getBoundingClientRect()
  graph.width=Math.max(1,Math.round(g.width*ratio));graph.height=Math.max(1,Math.round(g.height*ratio))
  curve.setTransform(ratio,0,0,ratio,0,0)
  profileDirty=true;schedule()
}
function indexed(){
  if(state.body==="local"&&placedModel)return [...places.local,placedModel.marker]
  return places[state.body]||[]
}
function renderList(){
  const query=$("search").value.trim().toLocaleLowerCase()
  visiblePlaces=indexed().filter(p=>(filter==="all"||p.type.toLowerCase().includes(filter))&&
    (!query||[p.name,p.type,p.note,p.sourceId].join(" ").toLocaleLowerCase().includes(query)))
  $("feature-count").textContent=String(visiblePlaces.length).padStart(2,"0")
  list.replaceChildren()
  for(const place of visiblePlaces){
    const row=node("button","","feature"+(place.type==="LANDING SITE"?" landing":""))
    const label=place.collection?place.type+" · "+lunarSources[place.collection].label:place.type
    row.append(node("span",place.name),node("small",label))
    row.dataset.id=place.id;press(row,active?.id===place.id)
    row.onclick=()=>select(place)
    row.onpointerenter=()=>{hovered=place;schedule(false)}
    row.onpointerleave=()=>{hovered=null;schedule(false)}
    list.append(row)
  }
  if(!visiblePlaces.length){
    const message=state.body==="local"&&!localScene&&!placedModel?"Open GeoJSON points or a placed model."
      :"No matching places. Try a name or a feature type."
    list.append(node("p",message))
  }
  $$("[data-filter]").forEach(b=>press(b,b.dataset.filter===filter))
  schedule(false)
}
function describe(place){
  const detail=$("detail")
  detail.replaceChildren()
  if(!place){
    if(state.body==="local"&&!localScene&&!placedModel)return
    detail.append(node("small","Explore the surface"),node("h2","Pick a location"),
      node("p","Choose a marker or a name to centre the view and inspect its coordinates and reference frame."))
    return
  }
  const meta=place.collection?place:runtime.match({
    left:[{id:place.id}],right:indexed().map(p=>({key:p.id,name:p.name,frame:p.frame})),
    on:{left:"id",right:"key"},
  }).rows[0]?.right
  const title=node("div","","spread"),focus=node("button","Centre ↗","locate")
  focus.onclick=()=>select(place)
  title.append(node("h2",meta?.name||place.name),focus)
  const centre=place.collection
    ? place.lat.toLocaleString("en-US",{maximumFractionDigits:5})+"° latitude · "+
      place.lon.toLocaleString("en-US",{maximumFractionDigits:5})+"° east longitude"
    : coords(place.lon,place.lat)
  detail.append(node("small",centre),title,node("p",place.note||place.type))
  if(place.height!==undefined)detail.append(node("p",place.height.toLocaleString("en-US")+" m "+
    (place.heightPolicy||"ellipsoid height · marker on surface"),"diameter"))
  if(place.sourceId!==undefined)detail.append(node("p","Feature ID · "+place.sourceId))
  if(place.diameter)detail.append(node("p","Diameter ≈ "+Number(place.diameter).toLocaleString("en-US")+" km","diameter"))
  if(place.collection){
    if(place.approval)detail.append(node("p",place.approval+" · "+place.approval_date.split(" ")[0]))
    if(place.quadrangle)detail.append(node("p","Quadrangle · "+place.quadrangle))
    detail.append(node("p",place.frame,"lunar-frame"))
    const source=node("a",lunarSources[place.collection].label+" catalogue record ↗","joined")
    source.href=place.source_url
    source.target="_blank"
    source.rel="noopener noreferrer"
    detail.append(source)
  }else if(meta){
    const field=node("span",meta.frame.split(/[,;]/)[0]+" · catalog record linked","joined")
    field.title=meta.frame
    detail.append(field)
  }
}
function setLunarFeature(place){
  const url=new URL(location.href)
  if(place)url.searchParams.set("feature",place.id)
  else url.searchParams.delete("feature")
  if(url.href!==location.href)history.replaceState(null,"",url)
}
function updateLunarTools(){
  const moon=state.body==="moon"
  hidden("lunar-layer-tools",!moon)
  hidden("lunar-study",!moon)
  if(!moon)return
  $("lunar-layer").value=lunarLayer
  const collection=lunarSources[lunarLayer]
  $("reference").textContent=collection.label
  $("reference").title=collection.coordinate_frame
  const link=new URL(studioPage,location.href)
  link.hash=collection.table.chart
  if(active?.collection===lunarLayer)link.searchParams.set("feature",active.id)
  $("lunar-study").href=link.href
  $("lunar-study").textContent=active?.collection===lunarLayer?"Open "+active.name+" in Studio ↗":"Open lunar chart ↗"
}
function select(place){
  const entries=indexed()
  place=typeof place==="string"?entries.find(p=>p.name===place||p.id===place):entries.includes(place)?place:null
  if(!place||space)return
  const start=performance.now()
  active=place;hovered=null
  if(place.collection){
    lunarLayer=place.collection
    setLunarFeature(place)
    updateLunarTools()
  }
  map.center(place.lon,place.lat,Math.max(map.zoom,place===placedModel?.marker?20:place.body==="Moon"?3.2:2.2))
  for(const button of list.children){
    const chosen=button.dataset.id===place.id
    press(button,chosen)
    if(chosen)button.scrollIntoView({block:"nearest"})
  }
  describe(place);schedule()
  if(place.collection)lunarSelectionMs=performance.now()-start
}
function setLunarLayer(layer){
  if(!lunarSources[layer]||state.body!=="moon")return
  lunarLayer=layer
  if(active?.collection!==layer){
    active=null;hovered=null
    setLunarFeature(null)
    describe(null)
    for(const row of list.children)press(row,false)
  }
  updateLunarTools()
  schedule(false)
}
function gridStep(){
  if(!state.grid)return 0
  const span=map.flat?360:130,angle=span/map.zoom
  return [45,30,15,10,5,2,1,.5,.25,.1].find(x=>angle/x>=5)||.1
}
function marker(x,y,label,kind,chosen,blocked=[],footprint) {
  const site=kind==="LANDING SITE",color=site?"#a6e6db":"#ff975b"
  ctx.save()
  if(footprint){
    if(chosen){
      const [left,top,right,bottom]=footprint
      ctx.beginPath()
      for(const [x,y,dx,dy] of [[left-4,top-4,1,1],[right+4,top-4,-1,1],
        [left-4,bottom+4,1,-1],[right+4,bottom+4,-1,-1]]){
        ctx.moveTo(x,y+dy*5);ctx.lineTo(x,y);ctx.lineTo(x+dx*5,y)
      }
      ctx.strokeStyle="white";ctx.lineWidth=1.3;ctx.stroke()
    }
  }else{
    ctx.beginPath();ctx.fillStyle=color;ctx.strokeStyle="#142036";ctx.lineWidth=1.6
    const r=chosen?5.8:4.3
    if(site)ctx.rect(x-r,y-r,2*r,2*r);else ctx.arc(x,y,r,0,Math.PI*2)
    ctx.fill();ctx.stroke()
    if(chosen){
      ctx.beginPath();ctx.arc(x,y,r+4,0,Math.PI*2);ctx.strokeStyle="white";ctx.lineWidth=1.3;ctx.stroke()
    }
  }
  ctx.font=(chosen?"600 ":"")+"12px system-ui"
  const w=Math.ceil(ctx.measureText(label).width)+14,h=24
  const opts=footprint?
    [[footprint[2]+9,y-h/2],[footprint[0]-w-9,y-h/2],[x-w/2,footprint[1]-h-9],[x-w/2,footprint[3]+9]]:
    [[x+13,y-h/2],[x-w-13,y-h/2],[x-w/2,y-39],[x-w/2,y+15]]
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
function paintPlacement(){
  placementFaceCount=0
  if(state.body!=="local"||!placedModel)return
  const readout=$("placement-visibility")
  const status=text=>{if(readout.textContent!==text)readout.textContent=text}
  if(!$("placement-visible").checked)status("Geometry hidden · anchor available")
  else if(map.flat)status("Flat map shows the placement anchor. Use the globe for the model.")
  else{
    const {mesh,world,reach}=placedModel
    if(reach*2*map.size<1){
      status("Model is smaller than a pixel at this scale.")
      return
    }
    const faces=atlasPlacementFaces(mesh,world.points,map.frame,map.size,width,height)
    placementFaceCount=faces.length
    let left=Infinity,top=Infinity,right=-Infinity,bottom=-Infinity
    const palette=["#a6e6db","#ff975b","#f0c472","#396d71","#e5cbb0","#d58168","#598a9d","#d9a94f"]
    ctx.save()
    for(const {triangle:[a,b,c],color} of faces){
      left=Math.min(left,a.x,b.x,c.x)
      top=Math.min(top,a.y,b.y,c.y)
      right=Math.max(right,a.x,b.x,c.x)
      bottom=Math.max(bottom,a.y,b.y,c.y)
      ctx.beginPath()
      ctx.moveTo(a.x,a.y);ctx.lineTo(b.x,b.y);ctx.lineTo(c.x,c.y)
      ctx.closePath()
      ctx.fillStyle=palette[color%palette.length]
      ctx.fill()
    }
    ctx.restore()
    status(faces.length?integer(faces.length)+" triangles drawn on the map overlay"
      :"Model is behind the sphere or outside the view.")
    if(faces.length)return [left,top,right,bottom]
  }
}
function mapOverlay(){
  if(state.body==="match"){
    placementFaceCount=0
    markers=matchStudy.draw(ctx)
  }else{
    const footprint=paintPlacement()
    if(active&&visiblePlaces.includes(active))rim(active)
    markers=[]
    const blocked=[[0,0,138,70],[width-69,0,width,244],[0,height-66,185,height]]
    if(footprint)blocked.push(footprint)
    const sorted=visiblePlaces.filter(p=>state.body!=="moon"||p.collection===lunarLayer).sort((a,b)=>Number(b===active||b===hovered)-Number(a===active||a===hovered))
    for(const p of sorted){
      const pos=map.project(p.lon,p.lat,p.vector)
      if(pos.depth<0||pos.y<0||pos.y>height)continue
      const copies=map.flat?[pos.x,pos.x-map.size,pos.x+map.size]:[pos.x]
      for(const x of copies){
        if(x<0||x>width)continue
        const label=state.body==="local"&&p===hovered?p.name+" · "+coords(p.lon,p.lat):p.name
        marker(x,pos.y,label,p.type,p===active||p===hovered,blocked,p===placedModel?.marker?footprint:undefined)
        markers.push({x,y:pos.y,place:p})
      }
    }
  }
  $("mode-name").textContent=map.flat?"PLATE CARRÉE":"GLOBE"
  $("coords").textContent=coords(...map.position())
  const radius=state.body==="moon"?series.moon:series.earth
  const per=radius*(map.flat?Math.cos(map.position()[1]*rad)*Math.PI*2:1)/map.size
  $("scale").textContent=map.zoom.toFixed(1)+"× · "+Number(per.toPrecision(3))+" km/px at centre"
}

function bodyPoint(){
  if(state.target==="moon")return sample.moon
  if(state.target==="craft")return sample.craft.position
  return sample.earth
}
function setAtlasView(hash){
  const url=new URL(location.href)
  url.hash=hash
  if(url.searchParams.has("t"))url.searchParams.delete("t")
  if(hash!=="moon")url.searchParams.delete("feature")
  if(url.href!==location.href)history.replaceState(null,"",url)
}
function updateTime(t){
  state.t=bound(t,0,1)
  for(const link of studioStudies){
    if(!link.hidden)link.href=studioPage+"?t="+state.t+"#"+link.dataset.chart
  }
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
function fit(keepFeature=false){
  if(space)setTarget("wide")
  else if(state.body==="match")matchStudy.fit()
  else{
    active=null;hovered=null
    if(state.body==="moon"){
      if(keepFeature!==true)setLunarFeature(null)
      updateLunarTools()
    }
    if(state.body==="local"&&localScene){
      const {span,south,north,center}=localScene.bounds
      const extent=Math.max(span,north-south,1)
      map.center(...center,bound((map.flat?180:72)/extent,1,8))
    }else if(state.body==="local"&&placedModel){
      map.center(placedModel.marker.lon,placedModel.marker.lat,20)
    }else{
      const moon=state.body==="moon"
      map.center(moon?0:13,map.flat?0:moon?3:23,1)
    }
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
  const material=materialView()
  const status=renderer.ensure(planetLayers(material))
  materialStatus(status)
  if(status.state!=="ready"){
    prevTime=0
    markers=[]
    return
  }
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
    try{
      renderer.frame({width,height,frame:b,...material,
        spin:space?sample.spin:[0,0],focal:view.focal,pivot:view.pivot,distance:view.distance,
        earth:space?sample.earth:[0,0,0,1],moon:space?sample.moon:[0,0,0,1],
        center:map.position(),size:map.size,sun:naturalLight,grid:space?0:gridStep()})
    }catch(error){
      graphicsFailed(error)
      return
    }
    baseDirty=false
  }
  ctx.clearRect(0,0,width,height)
  $("needle").setAttribute("transform","rotate("+(space||!map.flat?Math.atan2(b[0][2],b[1][2])/rad:0)+" 16 16)")
  if(space){placementFaceCount=0;spaceOverlay()}
  else mapOverlay()
}
function navigate(name,initial=false,time){
  if(!["earth","moon","orbit","launch","match","local"].includes(name))name="earth"
  const matching=name==="match"
  if(matching&&state.body!=="match"){
    matchProjection=map.flat
    matchOutline=state.outline
    state.outline=true
    setMapProjection(false)
  }else if(!matching&&state.body==="match"){
    matchStudy.close()
    state.outline=matchOutline
    setMapProjection(matchProjection)
  }
  play(false)
  state.body=name
  space=name==="orbit"||name==="launch";launch=name==="launch"
  const hash=name==="local"?localHash:name
  if(!initial)setAtlasView(hash)
  else if(name!=="moon")setLunarFeature(null)
  if(name!=="moon"){
    $("reference").removeAttribute("title")
    updateLunarTools()
  }
  $$("[data-body]").forEach(button=>press(button,button.dataset.body===name))
  hidden("motion",!space);hidden("places",space||matching);hidden("local-scene",name!=="local")
  hidden("match-panel",!matching)
  hidden("space-tools",!space);hidden("map-tools",space)
  $("north").disabled=!space&&map.flat
  press($("style"),state.outline)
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
    for(const link of studioStudies)link.hidden=(link.dataset.chart==="altitude")!==launch
    updateTime(time??(launch ? .054 : .143))
    setTarget(launch?"craft":"wide")
  }else if(matching){
    hidden("style",false)
    $("map-caption").textContent="SYNTHETIC DATELINE STUDY"
    $("hint").textContent="Drag to turn · Tap an observation · Zoom to inspect"
    $("note").textContent="CRS84 positions · Spherical nearest-neighbour matching"
    matchStudy??=createAtlasMatch(runtime,matchExample,map,schedule)
    matchStudy.open()
  }else{
    const local=name==="local",moon=name==="moon"
    $("index-title").textContent=local?"Local data":moon?"Moon":"Earth"
    $("map-caption").textContent=name.toUpperCase()
    $("reference").textContent=local?atlasSceneFrame:moon?"USGS / IAU":"WGS 84"
    $("search").placeholder=local?"Find a loaded point":moon?"Find a feature or landing":"Find a place"
    $("note").textContent=moon?"Planetocentric coordinates · One catalogue marker layer at a time"
      :local?"Local data · Spherical display · Frames shown per record":"WGS 84 coordinates · Spherical display"
    hidden("style",moon);hidden("filter-row",!moon)
    $("search").value="";filter="all"
    const featureKeys=moon?new URL(location.href).searchParams.getAll("feature"):[]
    const requested=featureKeys.length===1?lunarIdentities.get(featureKeys[0]):null
    if(moon)lunarLayer=requested?.collection||"gazetteer"
    renderList();fit(true)
    if(requested)select(requested)
    else if(moon)setLunarFeature(null)
  }
  document.title=$("index-title").textContent+" · Planetary atlas · viz-lang"
  if(space)document.title=$("flight-title").textContent+" · Planetary atlas · viz-lang"
  if(matching)document.title=$("match-title").textContent+" · Planetary atlas · viz-lang"
  materialStatus(renderer.ensure(planetLayers(materialView())))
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
    }else if(state.body==="match"){
      if(mark)matchStudy.select(mark.matchOrdinal)
    }else if(mark)select(mark.place)
  },
  hover(p){
    const mark=pick(p)
    canvas.style.cursor=mark?"pointer":"grab"
    if(space)return
    if(state.body==="match")matchStudy.hover(mark?.matchOrdinal)
    else if(mark?.place!==hovered){hovered=mark?.place;schedule(false)}
    const coordinate=p&&map.unproject(p)
    $("coords").textContent=coords(...(coordinate||map.position()))
  },
  reset:fit,zoom,pan,north
})
function sceneStatus(message,error=false){
  $("scene-status").textContent=message
  $("scene-status").dataset.error=String(error)
}
function sceneDetails(){
  const detail=$("scene-info")
  detail.hidden=!localScene
  $("scene-save").disabled=$("scene-clear").disabled=!localScene
  if(!localScene){detail.textContent="";return}
  const {west,east,south,north,span}=localScene.bounds
  const {title,dataKind,provenance}=localScene.collection.vizAtlas
  detail.textContent=[
    title,
    (dataKind==="unspecified"?"Data kind unspecified":dataKind==="synthetic"?"Synthetic data":"Reported observations")+" · "+localScene.origin,
    provenance||"Provenance unspecified",
    angle(west,"EW")+" → "+angle(east,"EW")+" · "+span.toFixed(2)+"° span",
    angle(south,"NS")+" → "+angle(north,"NS"),
  ].join("\n")
}
function localTransfer(){
  const transfer=$("local-transfer")
  transfer.hidden=localHash!=="local-file"
  transfer.textContent=localScene||placedModel?
    "Opened files stay in this tab. Share the GeoJSON or saved placement file to reopen it elsewhere.":
    "This link does not contain local files. Open the original GeoJSON or placement file to restore the scene."
}
function updateLocalRoute(){
  if(localScene?.origin==="Local file"||placedModel?.source==="Local file"){
    localHash="local-file"
    privateLayers={scene:localScene,placement:placedModel}
  }else{
    localHash=placedModel?"placement":localScene?"local":"local-file"
    if(privateLayers?.scene?.origin!=="Local file"&&privateLayers?.placement?.source!=="Local file")privateLayers=undefined
  }
  if(state.body==="local"&&location.hash!=="#"+localHash)history.replaceState(null,"","#"+localHash)
  localTransfer()
}
function setLocalLayers(scene,placement){
  localScene=scene
  places.local=scene?.records||[]
  placedModel=placement
  sceneDetails()
  placementDetails()
}
function applyScene(value,fileName,origin){
  const checked=checkAtlasScene(value,fileName)
  const vectors=runtime.sphere(checked.records.map(point=>[point.lon,point.lat]))
  checked.records.forEach((point,i)=>{
    const [x,y,z]=vectors[i]
    point.vector=[-y,x,z]
  })
  localScene={...checked,origin}
  places.local=checked.records
  sceneDetails()
  sceneStatus(integer(checked.records.length)+" "+(checked.records.length===1?"point loaded":"points loaded"))
  updateLocalRoute()
  if(state.body==="local")navigate("local")
}
$("scene-file").onchange=async event=>{
  const [file]=event.target.files
  event.target.value=""
  if(!file)return
  const request=++sceneRequest
  try{
    if(file.size>atlasSceneBytes)throw Error("Choose a GeoJSON file up to 1 MiB.")
    const text=await file.text()
    if(request!==sceneRequest)return
    let value
    try{value=JSON.parse(text)}catch{throw Error("The selected file is not valid JSON.")}
    applyScene(value,file.name,"Local file")
  }catch(error){if(request===sceneRequest)sceneStatus(error.message,true)}
}
$("scene-sample").disabled=!data.training
$("scene-sample").onclick=()=>{
  sceneRequest++
  try{applyScene(data.training,"pacific-training.geojson","Bundled training scene")}
  catch(error){sceneStatus(error.message,true)}
}
$("scene-save").onclick=()=>{
  if(!localScene)return
  const blob=new Blob([JSON.stringify(localScene.collection)],{type:"application/geo+json"})
  const url=URL.createObjectURL(blob),link=document.createElement("a")
  link.href=url;link.download="atlas-scene.geojson";link.click()
  setTimeout(()=>URL.revokeObjectURL(url),1000)
}
$("scene-clear").onclick=()=>{
  sceneRequest++
  if(privateLayers&&privateLayers.scene===localScene)privateLayers.scene=undefined
  localScene=null;places.local=[]
  sceneDetails();sceneStatus("Local scene cleared")
  updateLocalRoute()
  navigate("local")
  $("scene-file").focus()
}
function placementStatus(message,error=false){
  $("placement-status").textContent=message
  $("placement-status").dataset.error=String(error)
}
function placementDetails(){
  $("placement-settings").hidden=!placedModel
  $("placement-locate").disabled=$("placement-save").disabled=$("placement-clear").disabled=!placedModel
  if(!placedModel)return
  const {metadata,mesh,source}=placedModel
  const origin=metadata.origin
  $("placement-scale").value=String(metadata.display_exaggeration)
  $("placement-info").textContent=[
    metadata.title,
    (metadata.data_kind==="synthetic"?"Synthetic data":metadata.data_kind==="observed"?"Reported observations":"Data kind unspecified")+" · "+source,
    metadata.provenance,
    "Earth display sphere · "+integer(origin.height_m)+" m above sphere · "+origin.heading_deg+"° true heading",
    metadata.model_axes+" · "+metadata.metres_per_model_unit+" m per unit",
    integer(mesh.triangles.length)+" indexed triangles · "+integer(metadata.display_exaggeration)+"× object display scale · Anchor height unchanged",
  ].join("\n")
}
function placementGeometry(metadata,mesh){
  const world=atlasPlacementWorld(metadata,mesh.positions)
  const reach=Math.max(...world.points.map(point=>Math.hypot(...sub(point,world.anchor))))
  return {world,reach}
}
function locatePlacement(){
  if(!placedModel)return
  if(map.flat){
    map.setFlat(false)
    $("projection").textContent="ORTHOGRAPHIC"
    $("north").disabled=false
  }
  select(placedModel.marker)
}
async function loadPlacement(value,bytes,sourceLabel,request){
  const metadata=checkAtlasPlacement(value)
  if(bytes&&value.glb_base64!==undefined)throw Error("Choose either an embedded GLB or a separate GLB file.")
  const asset=bytes||atlasEmbeddedGlb(value.glb_base64)
  if(series.earth*1000!==atlasSphereMetres)throw Error("Placement reference radius does not match the Earth display sphere.")
  const mesh=await decodeAtlasGlb(runtime,asset)
  if(request!==placementRequest)return
  const geometry=placementGeometry(metadata,mesh)
  const {lon_deg:lon,lat_deg:lat,height_m:height}=metadata.origin
  placedModel={metadata,mesh,asset,source:sourceLabel,...geometry,marker:{
    id:"placed-model-anchor",name:metadata.title,type:"GLTF ANCHOR",lon,lat,height,body:"Earth",
    frame:metadata.frame,vector:globe(lon,lat),note:metadata.provenance,
    heightPolicy:"above display sphere · marker at surface location",
  }}
  $("placement-visible").checked=true
  placementDetails()
  placementStatus("Checked placed model loaded.")
  if(state.body==="local"){
    updateLocalRoute()
    $("search").value=""
    renderList()
    locatePlacement()
  }
}
for(const scale of atlasDisplayScales){
  const option=node("option",integer(scale)+"×")
  option.value=String(scale)
  $("placement-scale").append(option)
}
$("placement-file").onchange=async event=>{
  const files=[...event.target.files]
  event.target.value=""
  if(!files.length)return
  const request=++placementRequest
  placementStatus("Checking local placement…")
  try{
    const manifest=files.find(file=>/\.json$/i.test(file.name))
    const glb=files.find(file=>/\.glb$/i.test(file.name))
    if(!manifest||files.length!==(glb?2:1))throw Error("Choose a placement JSON, with one GLB if its bytes are separate.")
    if(manifest.size>atlasPlacementBytes||glb?.size>atlasGlbBytes)
      throw Error("Placement accepts up to 4 MiB of GLB geometry.")
    const text=await manifest.text()
    let value
    try{value=JSON.parse(text)}catch{throw Error("The placement file is not valid JSON.")}
    const bytes=glb?new Uint8Array(await glb.arrayBuffer()):undefined
    if(request===placementRequest)await loadPlacement(value,bytes,"Local file",request)
  }catch(error){if(request===placementRequest)placementStatus(error.message,true)}
}
$("placement-sample").disabled=!aircraftExample
$("placement-sample").onclick=async()=>{
  const request=++placementRequest
  try{await loadPlacement(placementExample,atlasEmbeddedGlb(aircraftExample),"Bundled example",request)}
  catch(error){if(request===placementRequest)placementStatus(error.message,true)}
}
$("placement-locate").onclick=locatePlacement
$("placement-visible").onchange=()=>schedule(false)
$("placement-scale").onchange=()=>{
  if(!placedModel)return
  const metadata={...placedModel.metadata,display_exaggeration:Number($("placement-scale").value)}
  try{
    Object.assign(placedModel,placementGeometry(metadata,placedModel.mesh),{metadata})
    placementDetails()
    placementStatus("Display scale updated. Anchor height unchanged.")
    schedule(false)
  }catch(error){
    $("placement-scale").value=String(placedModel.metadata.display_exaggeration)
    placementStatus(error.message,true)
  }
}
$("placement-save").onclick=()=>{
  if(!placedModel)return
  const portable=atlasPortablePlacement(placedModel.metadata,placedModel.asset)
  const blob=new Blob([JSON.stringify(portable)],{type:"application/json"})
  const url=URL.createObjectURL(blob),link=document.createElement("a")
  link.href=url;link.download="atlas-placement.json";link.click()
  setTimeout(()=>URL.revokeObjectURL(url),1000)
}
$("placement-clear").onclick=()=>{
  placementRequest++
  if(privateLayers&&privateLayers.placement===placedModel)privateLayers.placement=undefined
  placedModel=null
  placementDetails()
  placementStatus("Placement cleared.")
  updateLocalRoute()
  navigate("local")
  $("placement-file").focus()
}
$("search").oninput=()=>{hovered=null;renderList()}
$("search").onkeydown=e=>{if(e.key==="Enter"&&visiblePlaces[0])select(visiblePlaces[0])}
$$("[data-body]").forEach(button=>button.onclick=()=>{
  if(button.dataset.body==="local"&&localHash==="local"&&!localScene){
    setAtlasView("local")
    navigateHash()
  }else navigate(button.dataset.body)
})
$$("[data-filter]").forEach(b=>b.onclick=()=>{
  filter=b.dataset.filter
  $("search").value=""
  if(filter==="landing")setLunarLayer("apollo")
  if(filter==="crater")setLunarLayer("gazetteer")
  renderList()
})
$("lunar-layer").onchange=event=>{
  const layer=event.target.value
  if((filter==="landing"&&layer!=="apollo")||(filter==="crater"&&layer!=="gazetteer")){
    filter="all"
    renderList()
  }
  setLunarLayer(layer)
}
$$("[data-target]").forEach(b=>b.onclick=()=>setTarget(b.dataset.target))
function setMapProjection(flat){
  map.setFlat(flat)
  $("projection").textContent=map.flat?"EQUIRECTANGULAR":"ORTHOGRAPHIC"
  $("north").disabled=map.flat
  schedule()
}
$("projection").onclick=()=>{
  setMapProjection(!map.flat)
  if(state.body==="match")matchStudy.fit()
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
let timelinePointer
graph.onpointerdown=e=>{
  if(!space||timelinePointer!==undefined||e.button!==0)return
  graph.setPointerCapture(e.pointerId)
  timelinePointer=e.pointerId
  play(false)
  scrub(e)
}
graph.onpointermove=e=>{
  if(space&&e.pointerId===timelinePointer)scrub(e)
}
graph.onpointerup=graph.onpointercancel=graph.onlostpointercapture=e=>{
  if(e.pointerId!==timelinePointer)return
  if(space&&e.type==="pointerup")scrub(e)
  timelinePointer=undefined
}
const expandedBackground=$$("body > header, main > aside, body > footer")
let expandReturnFocus
$("expand").onclick=()=>{
  const full=document.body.classList.toggle("full")
  const button=$("expand")
  if(full){
    expandReturnFocus=document.activeElement
    button.focus({preventScroll:true})
  }
  for(const region of expandedBackground)region.inert=full
  press($("expand"),full);$("expand").title=full?"Exit expanded view (Esc)":"Expand chart (F)"
  $("expand").setAttribute("aria-label",full?"Exit expanded view":"Expand chart")
  if(!full){
    expandReturnFocus?.focus({preventScroll:true})
    expandReturnFocus=undefined
  }
  resize()
}
function onKey(e){
  if(stopped)return
  if(e.defaultPrevented||e.isComposing||e.altKey||e.ctrlKey||e.metaKey||document.querySelector("dialog[open]"))return
  if(e.key==="Escape") {
    if(document.body.classList.contains("full"))$("expand").click()
    else if(state.playing)play(false)
    else $("search").blur()
  }
  if(e.target.tagName==="INPUT"||e.target.tagName==="SELECT")return
  if(e.key==="/"&&!space&&state.body!=="match"){e.preventDefault();$("search").focus()}
  if(e.key.toLowerCase()==="f")$("expand").click()
  if(e.key===" "&&space&&e.target===canvas){e.preventDefault();play(!state.playing)}
}
function navigateHash(){
  const name=location.hash.slice(1)
  if(!["local","local-file","placement"].includes(name)){
    navigate(name,true,name==="orbit"||name==="launch"?linkedTime():undefined)
    return
  }
  sceneRequest++
  placementRequest++
  localHash=name
  if(name==="local-file"){
    setLocalLayers(privateLayers?.scene,privateLayers?.placement)
    $("placement-controls").open=true
    sceneStatus(localScene?integer(localScene.records.length)+" "+(localScene.records.length===1?"point loaded":"points loaded"):"")
    placementStatus(placedModel?"Checked placed model loaded.":"")
    localTransfer()
    navigate("local",true)
    if(placedModel)locatePlacement()
  }else if(name==="local"){
    setLocalLayers(undefined,undefined)
    placementStatus("")
    navigate("local",true)
    $("scene-sample").click()
  }else{
    const example=placedModel?.source==="Bundled example"?placedModel:undefined
    setLocalLayers(undefined,example)
    sceneStatus("")
    localTransfer()
    navigate("local",true)
    $("placement-controls").open=true
    if(example)locatePlacement()
    else $("placement-sample").click()
  }
}
window.addEventListener("hashchange",navigateHash)
window.addEventListener("resize",resize)
window.addEventListener("keydown",onKey)
window.addEventListener("pagehide",event=>{if(!event.persisted)stop()})
const resizeObserver=new ResizeObserver(resize)
resizeObserver.observe(stage)
releaseScene=()=>{
  if(frame)cancelAnimationFrame(frame)
  sceneRequest++
  placementRequest++
  resizeObserver.disconnect()
  window.removeEventListener("resize",resize)
  window.removeEventListener("hashchange",navigateHash)
  window.removeEventListener("keydown",onKey)
  delete window.vizAtlas
}
atlasOperational=true
navigateHash()
await new Promise(resolve=>requestAnimationFrame(resolve))
if(stopped)return
window.vizAtlas={runtime,renderer,focus:select,map,view,state,series,get sample(){return sample},get markers(){return markers},
  get match(){return matchStudy?.snapshot()??null},
  get lunar(){return {layer:lunarLayer,feature:active?.collection?active.id:null,
    ingestionMs:lunarIngestionMs,selectionMs:lunarSelectionMs}},
  get scene(){return localScene?structuredClone({bounds:localScene.bounds,collection:localScene.collection}):null},
  get placement(){return placedModel?structuredClone({metadata:placedModel.metadata,vertices:placedModel.mesh.positions.length,
    triangles:placedModel.mesh.triangles.length,drawn:placementFaceCount,anchor:placedModel.world.anchor}):null}}
})().catch(error=>{
  const loading=document.getElementById("loading")
  if(loading){loading.hidden=false;loading.textContent="Unable to open the atlas. "+error.message}
  console.error(error)
})
