// A link can refer only to the immutable synthetic survey in this build.
// No source rows, local paths, linked brushes or device slots go in the URL.
const ridgeGrid=/*RIDGE_GRID*/null
const ridgeFormat="viz-lang:ridge-link@1"
const ridgeFootprintFormat="viz-lang:ridge-link@2"
export const ridgeDefaultFootprint=Object.freeze({
  shape:"box",east:50,north:50,width:100,height:100,min_cm:35,max_cm:110
})
const orderedFootprint=footprint=>Object.fromEntries(
  Object.keys(ridgeDefaultFootprint).map(key=>[key,footprint[key]]))
const integer=(value,min,max)=>Number.isInteger(value)&&value>=min&&value<=max
const validRidgeFootprint=f=>f&&["box","ellipse"].includes(f.shape)&&
  [f.east,f.north].every(v=>integer(v,0,100))&&[f.width,f.height].every(v=>integer(v,10,100))&&
  integer(f.min_cm,35,110)&&integer(f.max_cm,f.min_cm,110)
const defaultRidgeFootprint=f=>Object.keys(ridgeDefaultFootprint).every(key=>f[key]===ridgeDefaultFootprint[key])
const validRidgeInterval=span=>Array.isArray(span)&&span.length===2&&
  integer(span[0],0,ridgeGrid.side-1)&&integer(span[1],span[0],ridgeGrid.side-1)

function ridgeRequest(axis,ordinal,footprint=null,interval=null){
  const {definition}=ridgeGrid.charts[axis]
  if(!interval&&(!footprint||defaultRidgeFootprint(footprint)))
    return {format:ridgeFormat,grid:ridgeGrid.grid,definition,axis,ordinal}
  return {format:ridgeFootprintFormat,grid:ridgeGrid.grid,definition,axis,ordinal,
    footprint:orderedFootprint(footprint??ridgeDefaultFootprint),...(interval&&{interval})}
}
export function ridgeLocation(url){
  const values=url.searchParams.getAll("ridge")
  if(!values.length)return null
  const text=values[0]
  let state
  try{if(values.length===1&&text.length<=480)state=JSON.parse(text)}catch{}
  if(!state||![0,1].includes(state.axis)||!Number.isInteger(state.ordinal)||state.ordinal<0||
     state.ordinal>=ridgeGrid.side**2||
     (state.format===ridgeFootprintFormat&&(!validRidgeFootprint(state.footprint)||
       (state.interval!==undefined&&!validRidgeInterval(state.interval))))||
     JSON.stringify(ridgeRequest(state.axis,state.ordinal,state.footprint,state.interval))!==text)
    throw Error("The source link is invalid or refers to a different ridge grid or chart.")
  return state
}

const ridgeHref=(page,axis,ordinal,footprint,interval)=>{
  const standalone=location.protocol==="file:"||location.pathname.endsWith(".html")
  const url=new URL(standalone?"./viz-lang-"+page+".html":"/"+page.toLowerCase(),location.href)
  url.searchParams.set("ridge",JSON.stringify(ridgeRequest(axis,ordinal,footprint,interval)))
  if(page==="Studio")url.hash=ridgeGrid.charts[axis].name
  return url.href
}

export function streamRidgeLinks(){
  const section=document.getElementById("stream-ridge-links")
  const warning=document.getElementById("stream-ridge-notice")
  const destinations=["east","north"].map(axis=>document.getElementById("stream-ridge-"+axis))
  let state,error,ordinal=null,footprint=null,interval=null,intervalAxis=null,cut=null
  const transectIndex=(axis,ordinal)=>axis===0?Math.floor(ordinal/ridgeGrid.side):ordinal%ridgeGrid.side
  try{state=ridgeLocation(new URL(location.href))}
  catch(e){error=e.message}
  function reset(){
    section.hidden=true
    for(const link of destinations)link.removeAttribute("href")
    warning.textContent=error??""
    warning.hidden=!error
  }
  function attach(input){
    reset()
    if(input.ipc_sha256!==ridgeGrid.arrow){
      warning.textContent="This stream differs from the published ridge. Cross-sections and saved source links are unavailable."
      warning.hidden=false
      return false
    }
    section.hidden=false
    return true
  }
  function update(){
    if(section.hidden)return
    if(ordinal==null)return
    destinations.forEach((link,axis)=>{
      const sameCut=axis===intervalAxis&&transectIndex(axis,ordinal)===cut
      link.href=ridgeHref("Studio",axis,ordinal,footprint,sameCut?interval:null)
    })
    document.getElementById("stream-ridge-ordinal").textContent=String(ordinal)
  }
  return {
    reset,attach,requested:!!state,ordinal:state?.ordinal,initialFootprint:state?.footprint,
    restoreInterval(){
      interval=state?.interval??null
      intervalAxis=state?.axis
      if(interval)cut=transectIndex(intervalAxis,state.ordinal)
    },
    get interval(){return !section.hidden&&interval?{axis:intervalAxis,indices:interval,cut}:null},
    setOrdinal(next){ordinal=next;update()},
    setFootprint(next){footprint=next;update()},
    clearInterval(){interval=null;update()},
  }
}

export function studioRidgeLinks(onLocation,changeAxis){
  const container=document.getElementById("ridgeLinks")
  const slider=document.getElementById("ridgeRecord")
  const caption=document.getElementById("ridgeDetails")
  const back=document.getElementById("toStream")
  const crossing=document.getElementById("ridgeCrossing")
  const measure=document.getElementById("ridgeMeasure")
  const bounds=[document.getElementById("ridgeFrom"),document.getElementById("ridgeTo")]
  const spanOutput=document.getElementById("ridgeSpanReport")
  const membership=document.getElementById("ridgeMembership")
  const strip=document.getElementById("ridgeSpanStrip")
  const display=value=>value.toLocaleString("en-US",{maximumSignificantDigits:7})
  let active
  function resolve(sample){
    const standard=sample.ridge.defaultProfile()
    try{
      const state=ridgeLocation(new URL(location.href))
      if(!state)return {profile:standard,key:""}
      if(state.axis!==sample.ridge.axis||state.definition!==standard.definition)
        throw Error("The source link is for the other transect.")
      const profile=sample.ridge.profile(state.ordinal,state.grid,state.footprint)
      return {profile,interval:state.interval,key:JSON.stringify(state)}
    }catch(error){
      return {profile:standard,key:"",error:error.message}
    }
  }
  function hide(){
    active=null
    container.hidden=true
    back.removeAttribute("href")
  }
  function route(save=false){
    const {profile,index,interval}=active
    const ordinal=profile.ordinals[index]
    const footprint=profile.footprint?.controls
    back.href=ridgeHref("Stream",profile.axis,ordinal,footprint,interval)
    if(save){
      const url=new URL(location.href)
      url.searchParams.set("ridge",JSON.stringify(ridgeRequest(profile.axis,ordinal,footprint,interval)))
      history.replaceState(history.state,"",url)
      onLocation()
    }
  }
  function updateSpan(){
    const {profile,interval}=active
    const [start,end]=interval??[0,profile.rows.length-1]
    const retained=profile.footprint?.retained
    const count=retained?.slice(start,end+1).filter(Boolean).length
    const [a,z]=profile.rows[start], [b,w]=profile.rows[end]
    const coordinates=profile.axis===0?"E":"N"
    const number=end-start+1
    const rise=((w-z)/100).toLocaleString("en-US",{maximumSignificantDigits:4,signDisplay:"exceptZero"})
    bounds.forEach((control,i)=>{
      const row=interval?.[i]??(i?end:start)
      control.value=String(row)
      control.setAttribute("aria-valuetext",coordinates+" "+display(profile.rows[row][0])+" km")
    })
    spanOutput.textContent=coordinates+" "+display(a)+" to "+display(b)+" km · "+number+
      (number===1?" sample":" samples")+" · "+display(b-a)+" km long · "+
      rise+" m elevation change"+(count==null?"":" · "+count+" retained")
    for(const [i,tick] of Array.from(strip.children).entries())
      tick.toggleAttribute("data-in-span",i>=start&&i<=end)
    membership.textContent=retained?"Filled ticks pass the Stream footprint and elevation range. Hollow ticks are excluded.":
      "All 49 original survey samples are shown."
    active.view.emphasize(interval?[...new Set(interval)]:[])
  }
  function setupStrip(){
    const {profile}=active
    strip.replaceChildren(...profile.rows.map((_,i)=>{
      const tick=document.createElement("span")
      tick.toggleAttribute("data-excluded",profile.footprint?.retained[i]===false)
      return tick
    }))
  }
  function updatePointReadout(){
    const {profile,index}=active
    const {axis,ordinals,rows,selected}=profile
    const ordinal=ordinals[index]
    const [position,cm]=rows[index]
    const east=axis===0?position:selected.east_km
    const north=axis===1?position:selected.north_km
    slider.value=String(index)
    const retained=profile.footprint?.retained[index]
    const match=retained===undefined?"":retained?" · retained":" · outside footprint or elevation range"
    const text="Ordinal "+ordinal+" · E "+display(east)+" km · N "+display(north)+" km · "+display(cm/100)+" m"+match
    slider.setAttribute("aria-valuetext",text)
    caption.textContent=text
  }
  function select(index,inspect=false){
    if(!active||active.index===index||!active.profile.rows[index])return
    const initial=active.index==null
    active.index=index
    active.state.index=index
    updatePointReadout()
    route(!initial)
    if(inspect)active.view.inspectMark(index)
  }
  function show(doc,result,view){
    hide()
    if(!doc.ridge||doc.changed||result.preview||result.arrow||result.hidden.size||
      result.source!==doc.sample.source||result.data!==doc.originalData)return
    const {profile}=doc.ridge
    active={profile,view,sample:doc.sample,state:doc.ridge,interval:doc.ridge.interval}
    measure.open=!!active.interval||!!profile.footprint
    setupStrip()
    updateSpan()
    slider.max=String(profile.rows.length-1)
    crossing.textContent=profile.axis===0?"Follow north":"Follow east"
    container.hidden=false
    select(doc.ridge.index??profile.selected_row,true)
  }
  measure.ontoggle=()=>{
    if(!active||!measure.open||active.profile.footprint)return
    const {sample,profile}=active
    try{
      active.profile=sample.ridge.profile(profile.ordinal,profile.grid,ridgeDefaultFootprint)
      setupStrip()
      updateSpan()
      updatePointReadout()
    }catch(error){
      membership.textContent=error.message
    }
  }
  bounds.forEach((input,i)=>input.oninput=()=>{
    if(!active)return
    const value=input.valueAsNumber
    if(!integer(value,0,active.profile.rows.length-1))return
    const next=active.interval?.slice()??[0,active.profile.rows.length-1]
    next[i]=value
    if(next[0]>next[1])next[1-i]=value
    active.interval=active.state.interval=next
    updateSpan()
    route(true)
  })
  document.getElementById("ridgeResetSpan").onclick=()=>{
    if(!active)return
    active.interval=active.state.interval=null
    updateSpan()
    route(true)
  }
  slider.oninput=()=>select(slider.valueAsNumber,true)
  crossing.onclick=()=>{
    if(!active)return
    const {profile,index}=active
    const axis=1-profile.axis
    changeAxis(ridgeGrid.charts[axis].name,ridgeRequest(axis,profile.ordinals[index],profile.footprint?.controls))
  }
  return {resolve,show,hide,pick(hit){if(hit)select(hit.index)}}
}
