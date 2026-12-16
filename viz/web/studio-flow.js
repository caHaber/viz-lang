const flowReplayNames=["format","field","id","phase","steps","release","seed","seed_sha256"]
const flowSha256=value=>typeof value==="string"&&/^[0-9a-f]{64}$/.test(value)
export const flowReplaySeedCount=1152

export function flowSeedRecipe(release){
  return release?{kind:"cluster",count:flowReplaySeedCount,center:release}:{kind:"halton",count:flowReplaySeedCount}
}

function flowLinkPacket(text,limit){
  if(typeof text!=="string"||text.length>limit)return undefined
  try{
    const packet=JSON.parse(text)
    if(packet&&typeof packet==="object"&&!Array.isArray(packet)&&JSON.stringify(packet)===text)return packet
  }catch{}
}

export function parseFlowReplay(text,field,id,limit=1200){
  const state=flowLinkPacket(text,440)
  const bounded=(value,min,max)=>Number.isFinite(value)&&value>=min&&value<=max
  const integral=(value,min,max)=>Number.isInteger(value)&&bounded(value,min,max)
  if(!state||Object.keys(state).length!==flowReplayNames.length||
    !flowReplayNames.every(key=>Object.hasOwn(state,key))||state.format!=="viz-flow-replay@1"||
    state.field!==field||!["gyre","cell"].includes(field)||state.id!==id||
    !flowSha256(state.seed_sha256)||
    !bounded(state.phase,0,10)||!Number.isInteger(state.phase*4)||!integral(state.steps,0,limit)||
    !integral(state.seed,0,flowReplaySeedCount-1)||(state.release!==null&&(!Array.isArray(state.release)||state.release.length!==2||
      !bounded(state.release[0],0,2)||!bounded(state.release[1],0,1))))
    throw Error("Replay link is invalid or belongs to a different checked field.")
  return state
}

export function flowProfileRequest(replay,identity){
  const request={
    field:replay.field,seed:flowSeedRecipe(replay.release),selected_seed:replay.seed,
    phase:replay.phase,steps:replay.steps,expected_field:replay.id,
    expected_seed_sha256:replay.seed_sha256,
  }
  if(identity)request.expected_identity=identity
  return request
}

export function flowTrackHref(base,replay,identity){
  if(!flowSha256(identity))throw Error("The checked speed profile has no replay identity.")
  return base+"?"+new URLSearchParams({track:JSON.stringify({...replay,profile:identity})})+"#flow_speed"
}

export function flowReplayHref(base,replay){
  return base+"?"+new URLSearchParams({view:JSON.stringify(replay)})+(replay.field==="cell"?"#cell":"")
}

function resolveFlowTrack(runtime,text){
  const packet=flowLinkPacket(text,530)
  if(!packet||!flowSha256(packet.profile)||!flowSha256(packet.id))
    throw Error("The speed profile link is invalid.")
  const {profile:identity,...state}=packet
  const replay=parseFlowReplay(JSON.stringify(state),state.field,state.id)
  return {profile:runtime.flowProfile(flowProfileRequest(replay,identity)),view:replay,key:text}
}

function profileReplay(profile,step){
  const request=profile.request
  return {
    format:"viz-flow-replay@1",field:profile.field,id:profile.field_id,phase:request.phase,
    steps:step,release:request.seed.kind==="cluster"?request.seed.center:null,
    seed:profile.selected_seed,seed_sha256:profile.seed_sha256,
  }
}

export function studioFlowLinks(runtime){
  const container=document.getElementById("flowLinks")
  const seed=document.getElementById("flowProfileSeed")
  const step=document.getElementById("flowProfileStep")
  const position=document.getElementById("flowProfilePosition")
  const toFlow=document.getElementById("toFlow")
  const base=location.protocol==="file:"||location.pathname.endsWith(".html")?"./viz-lang-Flow.html":"/flow"
  const display=new Intl.NumberFormat("en-US",{maximumSignificantDigits:6})
  let active

  function resolve(sample){
    const tracks=new URLSearchParams(location.search).getAll("track")
    if(!tracks.length)return {profile:sample.flow.defaultProfile(),view:null,key:""}
    try{
      if(tracks.length!==1)throw Error("The speed profile link must contain one track.")
      return resolveFlowTrack(runtime,tracks[0])
    }catch(error){
      return {profile:sample.flow.defaultProfile(),view:null,key:"",error:error.message}
    }
  }
  function hide(){
    active=null
    container.hidden=true
    toFlow.removeAttribute("href")
  }
  function select(index,inspect=false){
    if(!active||!Number.isInteger(index))return
    const {profile,view}=active
    const row=profile.rows[index],point=profile.positions[index]
    if(!row||!point||(!inspect&&index===active.index))return
    active.index=index
    const [elapsed,speed]=row
    const [x,y]=point
    const detail="Elapsed "+display.format(elapsed)+" s · Position "+display.format(x)+", "+display.format(y)+
      " m · Speed "+display.format(speed)+" m/s"
    step.value=String(index)
    step.setAttribute("aria-valuetext","Step "+index+" of "+profile.steps+". "+detail)
    position.textContent=detail
    toFlow.href=flowReplayHref(base,profileReplay(profile,index))
    if(inspect)view.inspectMark(index)
  }
  function show(doc,result,view){
    hide()
    const route=doc.flow
    if(!route||doc.changed||result.source!==doc.sample.source||result.data!==doc.originalData||
      result.arrow||result.preview||result.hidden.size)return
    const {profile}=route
    active={profile,view}
    step.max=String(profile.steps)
    const [x,y]=profile.seed_position
    seed.textContent="Seed "+display.format(profile.selected_seed+1)+" · Release "+display.format(x)+", "+display.format(y)+" m"
    container.hidden=false
    select(profile.steps,true)
  }
  function pick(hit){
    if(active&&hit)select(hit.index)
  }
  step.addEventListener("input",()=>select(Number(step.value),true))
  return {resolve,hide,show,pick}
}
