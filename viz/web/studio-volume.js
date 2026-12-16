export function parseVolumeView(text,which,grid,dimensions){
  const maxLength=700
  const names=["format","scene","grid","camera","threshold","opacity","clip","voxel","axis"]
  const finite=(value,min,max)=>Number.isFinite(value)&&value>=min&&value<=max
  const bounded=(value,min,max)=>Number.isInteger(value)&&finite(value,min,max)
  let state
  try{if(text.length<=maxLength)state=JSON.parse(text)}catch{}
  const contour=state!=null&&Object.hasOwn(state,"contour")
  const surface=state!=null&&Object.hasOwn(state,"style")
  if(!state||typeof state!=="object"||JSON.stringify(state)!==text||Object.keys(state).length!==names.length+Number(contour)+Number(surface)||
    (surface&&(state.style!=="surface"||!contour||Math.fround(state.contour)!==state.contour))||
    (contour&&!finite(state.contour,-1e18,1e18))||
    !names.every(key=>Object.hasOwn(state,key))||state.format!=="viz-volume-view@1"||
    state.scene!==which||!["plume","strata"].includes(which)||state.grid!==grid||
    !Array.isArray(state.camera)||state.camera.length!==3||
    !finite(state.camera[0],-2*Math.PI,2*Math.PI)||!finite(state.camera[1],-1.45,1.45)||!finite(state.camera[2],.72,2.2)||
    !bounded(state.threshold,0,1000)||!bounded(state.opacity,0,100)||typeof state.clip!=="boolean"||
    !bounded(state.axis,0,2)||!Array.isArray(state.voxel)||state.voxel.length!==3||
    !state.voxel.every((value,i)=>bounded(value,0,dimensions[i]-1)))
    throw Error("View link is invalid or belongs to a different checked volume.")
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
  const axisNames=["X","Y","Z"]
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
      return {profile,view:state,key:views[0]}
    }catch(error){
      return {profile:standard,view:null,key:"",error:error.message}
    }
  }
  function hide(){
    active=null
    container.hidden=true
    toVolume.removeAttribute("href")
  }
  function select(index,inspect=false){
    const {profile,state,view}=active
    const row=profile.rows[index]
    if(!row||(!inspect&&index===active.index))return
    active.index=index
    const [position,value]=row
    const axis=axisNames[profile.axis]
    const [spatialUnit,valueUnit]=profile.units
    const current=state.voxel.slice()
    current[profile.axis]=index
    record.value=String(index)
    record.setAttribute("aria-valuetext",axis+" "+display(position)+" "+spatialUnit+", "+display(value)+" "+valueUnit+
      ", sample "+(index+1)+" of "+profile.rows.length)
    summary.textContent=axis+" "+display(position)+" "+spatialUnit+" · "+display(value)+" "+valueUnit
    toVolume.href=volumeViewHref(base,{...state,voxel:current},profile.scene)
    toVolume.textContent="Locate sample in Volume ↗"
    if(inspect)view.inspectMark(index)
  }
  function show(doc,result,view){
    hide()
    const route=doc.volume
    if(!route||doc.changed||result.source!==doc.sample.source||result.data!==doc.originalData||
      result.arrow||result.preview||result.hidden.size)return
    const {profile}=route
    const state=route.view??{format:"viz-volume-view@1",scene:profile.scene,grid:profile.grid,
      camera:[.5,.28,1.85],threshold:profile.scene==="plume"?160:300,opacity:80,clip:false,
      voxel:profile.voxel,axis:profile.axis}
    active={profile,state,view}
    record.max=String(profile.rows.length-1)
    const orthogonal=axisNames.flatMap((name,i)=>i===profile.axis?[]:[
      name+" "+display(profile.metadata.origin[i]+profile.metadata.spacing[i]*profile.voxel[i])+" "+profile.units[0],
    ])
    document.getElementById("volumeColumn").textContent=axisNames[profile.axis]+" profile · fixed "+orthogonal.join(", ")
    container.hidden=false
    select(profile.voxel[profile.axis],true)
  }
  function pick(hit){
    if(active&&hit)select(hit.index)
  }
  record.addEventListener("input",()=>{
    if(active)select(Number(record.value),true)
  })
  return {resolve,hide,show,pick}
}
