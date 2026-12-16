const volumeAxisNames=["X","Y","Z"]
const bounded=(value,min,max)=>Number.isInteger(value)&&value>=min&&value<=max
const gridPoint=(point,dimensions)=>Array.isArray(point)&&point.length===3&&
  point.every((value,i)=>bounded(value,0,dimensions[i]-1))
const sameLine=(axis,voxel,interval)=>axis===interval.axis&&
  voxel.every((value,i)=>i===axis||value===interval.from[i])

export function describeVolumeInterval(interval,metadata,a,b){
  const {axis,from,to}=interval
  const position=(index,i)=>metadata.origin[i]+metadata.spacing[i]*index
  const display=value=>value.toLocaleString("en-US",{maximumSignificantDigits:6})
  const fixed=volumeAxisNames.flatMap((name,i)=>i===axis?[]:[name+" "+display(position(from[i],i))]).join(", ")
  const delta=(b-a).toLocaleString("en-US",{maximumSignificantDigits:6,signDisplay:"exceptZero"})
  const span=to[axis]-from[axis]
  const unit=metadata.spatial_units
  return volumeAxisNames[axis]+" "+display(position(from[axis],axis))+" to "+display(position(to[axis],axis))+" "+unit+
    " · fixed "+fixed+" "+unit+" · "+(span+1)+(span?" samples":" sample")+
    " · "+display(span*metadata.spacing[axis])+" "+unit+" apart · "+display(a)+" to "+display(b)+" "+metadata.value_units+
    " · Δ value "+delta+" "+metadata.value_units
}

export function parseVolumeView(text,which,grid,dimensions){
  const maxLength=700
  const names=["format","scene","grid","camera","threshold","opacity","clip","voxel","axis"]
  const finite=(value,min,max)=>Number.isFinite(value)&&value>=min&&value<=max
  let state
  try{if(text.length<=maxLength)state=JSON.parse(text)}catch{}
  const contour=state!=null&&Object.hasOwn(state,"contour")
  const surface=state!=null&&Object.hasOwn(state,"style")
  const interval=state!=null&&Object.hasOwn(state,"interval")
  if(!state||typeof state!=="object"||JSON.stringify(state)!==text||Object.keys(state).length!==names.length+Number(contour)+Number(surface)+Number(interval)||
    (surface&&(state.style!=="surface"||!contour||Math.fround(state.contour)!==state.contour))||
    (contour&&!finite(state.contour,-1e18,1e18))||
    !names.every(key=>Object.hasOwn(state,key))||state.format!=="viz-volume-view@1"||
    state.scene!==which||!["plume","strata"].includes(which)||state.grid!==grid||
    !Array.isArray(state.camera)||state.camera.length!==3||
    !finite(state.camera[0],-2*Math.PI,2*Math.PI)||!finite(state.camera[1],-1.45,1.45)||!finite(state.camera[2],.72,2.2)||
    !bounded(state.threshold,0,1000)||!bounded(state.opacity,0,100)||typeof state.clip!=="boolean"||
    !bounded(state.axis,0,2)||!gridPoint(state.voxel,dimensions))
    throw Error("View link is invalid or belongs to a different checked volume.")
  if(interval){
    const span=state.interval
    if(!span||Object.keys(span).length!==3||!bounded(span.axis,0,2)||
      !gridPoint(span.from,dimensions)||!gridPoint(span.to,dimensions)||
      !sameLine(span.axis,span.to,span)||span.from[span.axis]>span.to[span.axis])
      throw Error("Volume interval must supply two ordered voxel endpoints on one checked axis line.")
  }
  return state
}

const publicVolumes=Object.freeze({plume:"plume_profile",strata:"shelf_profile"})

export function volumeProfileName(scene){
  return Object.hasOwn(publicVolumes,scene)?publicVolumes[scene]:undefined
}

export function volumeViewHref(base,view,hash){
  return base+"?"+new URLSearchParams({view:JSON.stringify(view)})+"#"+hash
}

export function studioVolumeLinks(){
  const container=document.getElementById("volumeLinks")
  const record=document.getElementById("volumeRecord")
  const summary=document.getElementById("volumeRecordDetails")
  const toVolume=document.getElementById("toVolume")
  const measure=document.getElementById("volumeMeasure")
  const limits=document.getElementById("volumeIntervalBounds")
  const bounds=["volumeFrom","volumeTo"].map(id=>document.getElementById(id))
  const report=document.getElementById("volumeIntervalReport")
  const restore=document.getElementById("volumeIntervalRestore")
  const clear=document.getElementById("volumeIntervalClear")
  const base=location.protocol==="file:"||location.pathname.endsWith(".html")?"./viz-lang-Volume.html":"/volume"
  const display=value=>value.toLocaleString("en-US",{maximumSignificantDigits:6})
  let active

  function resolve(sample){
    const standard=sample.volume.defaultProfile()
    const views=new URLSearchParams(location.search).getAll("view")
    if(!views.length)return {profile:standard,view:null,key:""}
    try{
      if(views.length!==1)throw Error("The profile link must supply a single view.")
      const state=parseVolumeView(views[0],standard.scene,standard.grid,standard.dimensions)
      const profile=state.axis===standard.axis&&state.voxel.every((index,i)=>index===standard.voxel[i])?
        standard:sample.volume.profile(state.axis,state.voxel,state.grid)
      const interval=state.interval
      const measured=interval&&!sameLine(profile.axis,profile.voxel,interval)?
        sample.volume.profile(interval.axis,interval.from,state.grid):profile
      if(interval)checkedEndpoints(measured,interval)
      return {profile,measured,view:state,key:views[0]}
    }catch(error){
      return {profile:standard,view:null,key:"",error:error.message}
    }
  }
  function checkedEndpoints(profile,interval){
    const rows=[interval.from,interval.to].map(voxel=>profile.rows[voxel[interval.axis]])
    if(rows.some(row=>!row||!Number.isFinite(row[0])||!Number.isFinite(row[1])))
      throw Error("The checked volume interval has an invalid endpoint.")
    return rows
  }
  function hide(){
    active=null
    container.hidden=true
    toVolume.removeAttribute("href")
    restore.removeAttribute("href")
  }
  function select(index,inspect=false){
    const {profile,view}=active
    const row=profile.rows[index]
    if(!row||(!inspect&&index===active.index))return
    active.index=index
    const [position,value]=row
    const axis=volumeAxisNames[profile.axis]
    const [spatialUnit,valueUnit]=profile.units
    record.value=String(index)
    record.setAttribute("aria-valuetext",axis+" "+display(position)+" "+spatialUnit+", "+display(value)+" "+valueUnit+
      ", sample "+(index+1)+" of "+profile.rows.length)
    summary.textContent=axis+" "+display(position)+" "+spatialUnit+" · "+display(value)+" "+valueUnit
    updateLinks()
    if(inspect)view.inspectMark(index)
  }
  function linkState(){
    const {profile,state,index,interval}=active
    const voxel=profile.voxel.slice()
    voxel[profile.axis]=index
    return {...state,voxel,...(interval?{interval}:{})}
  }
  function updateLinks(save=false){
    const state=linkState()
    toVolume.href=volumeViewHref(base,state,state.scene)
    toVolume.textContent=state.interval?"Locate interval in Volume ↗":"Locate sample in Volume ↗"
    if(save){
      const url=new URL(location.href)
      url.searchParams.set("view",JSON.stringify(state))
      history.replaceState(history.state,"",url)
    }
  }
  function showInterval(){
    const {profile,interval,measured,view}=active
    const onLine=interval&&sameLine(profile.axis,profile.voxel,interval)
    measure.hidden=!!interval
    clear.hidden=!interval
    report.hidden=!interval
    limits.hidden=!onLine
    restore.hidden=!interval||!!onLine
    if(!interval){
      report.textContent=""
      restore.removeAttribute("href")
      view.emphasize([])
      return
    }
    const [[,a],[,b]]=checkedEndpoints(measured,interval)
    report.textContent=describeVolumeInterval(interval,measured.metadata,a,b)
    if(onLine){
      bounds.forEach((slider,i)=>{
        const index=(i?interval.to:interval.from)[interval.axis]
        const [pos,value]=measured.rows[index]
        slider.max=String(measured.rows.length-1)
        slider.value=String(index)
        slider.setAttribute("aria-valuetext",volumeAxisNames[interval.axis]+" "+display(pos)+" "+profile.units[0]+
          " · "+display(value)+" "+profile.units[1]+", sample "+(index+1))
      })
      view.emphasize([...new Set([interval.from[interval.axis],interval.to[interval.axis]])])
    }else{
      const state=linkState()
      restore.href=volumeViewHref(location.pathname,{...state,axis:interval.axis,voxel:interval.from},location.hash.slice(1))
      view.emphasize([])
    }
  }
  function setBounds(start,end){
    const {profile}=active
    const from=profile.voxel.slice(),to=profile.voxel.slice()
    from[profile.axis]=start
    to[profile.axis]=end
    const interval={axis:profile.axis,from,to}
    checkedEndpoints(profile,interval)
    active.interval=interval
    active.measured=profile
    showInterval()
    updateLinks(true)
  }
  function show(doc,result,view){
    hide()
    const route=doc.volume
    if(!route||doc.changed||result.source!==doc.sample.source||result.data!==doc.originalData||
      result.arrow||result.preview||result.hidden.size)return
    const {profile}=route
    const {interval,...state}=route.view??{format:"viz-volume-view@1",scene:profile.scene,grid:profile.grid,
      camera:[.5,.28,1.85],threshold:profile.scene==="plume"?160:300,opacity:80,clip:false,
      voxel:profile.voxel,axis:profile.axis}
    active={profile,state,view,interval,measured:route.measured??profile}
    record.max=String(profile.rows.length-1)
    const orthogonal=volumeAxisNames.flatMap((name,i)=>i===profile.axis?[]:[
      name+" "+display(profile.metadata.origin[i]+profile.metadata.spacing[i]*profile.voxel[i])+" "+profile.units[0],
    ])
    document.getElementById("volumeColumn").textContent=volumeAxisNames[profile.axis]+" profile · fixed "+orthogonal.join(", ")
    container.hidden=false
    select(profile.voxel[profile.axis],true)
    showInterval()
  }
  function pick(hit){
    if(active&&hit)select(hit.index)
  }
  record.addEventListener("input",()=>{
    if(active)select(Number(record.value),true)
  })
  measure.addEventListener("click",()=>{
    if(!active)return
    setBounds(0,active.profile.rows.length-1)
    bounds[0].focus()
  })
  clear.addEventListener("click",()=>{
    if(!active)return
    active.interval=null
    showInterval()
    updateLinks(true)
    measure.focus()
  })
  bounds.forEach((slider,i)=>slider.addEventListener("input",()=>{
    const interval=active?.interval
    if(!interval||!sameLine(active.profile.axis,active.profile.voxel,interval))return
    const value=Number(slider.value)
    if(!bounded(value,0,active.profile.rows.length-1))return
    const start=i?Math.min(value,interval.from[interval.axis]):value
    const end=i?value:Math.max(value,interval.to[interval.axis])
    setBounds(start,end)
  }))
  return {resolve,hide,show,pick}
}
