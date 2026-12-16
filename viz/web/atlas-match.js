import {orbitMath} from "./navigation.js"

export const {atlasMatchRadius,atlasGreatCircle,atlasMatchCircle,createAtlasMatch}=(()=>{
const atlasMatchRadius=6371008.8
const {globe,lonlat,dot,cross,unit,add,mul,bound,rad}=orbitMath
const ink="#111e36",observation="#ffad77",reference="#a6e6db",tie="#fff0ae"
const format=new Intl.NumberFormat("en-US",{maximumSignificantDigits:4})
const positionFormat=new Intl.NumberFormat("en-US",{maximumFractionDigits:4})
const centre=[178.6,-18.2]

const vector=point=>globe(point.longitude,point.latitude)
const angularDistance=(a,b)=>Math.atan2(Math.hypot(...cross(a,b)),bound(dot(a,b),-1,1))
const element=(tag,text)=>{
  const el=document.createElement(tag)
  if(text!=null)el.textContent=text
  return el
}

function atlasGreatCircle(a,b,steps=32){
  const angle=angularDistance(a,b)
  if(angle<1e-12)return [a,b]
  const direction=unit(cross(unit(cross(a,b)),a))
  return Array.from({length:steps+1},(_,i)=>{
    const step=angle*i/steps
    return add(mul(a,Math.cos(step)),mul(direction,Math.sin(step)))
  })
}

function atlasMatchCircle(normal,angle,steps=96){
  const pole=Math.abs(normal[2])<.9?[0,0,1]:[1,0,0]
  const east=unit(cross(pole,normal))
  const north=cross(normal,east)
  return Array.from({length:steps+1},(_,i)=>{
    const t=2*Math.PI*i/steps
    const tangent=add(mul(east,Math.cos(t)),mul(north,Math.sin(t)))
    return add(mul(normal,Math.cos(angle)),mul(tangent,Math.sin(angle)))
  })
}

function trace(ctx,map,points,color,width,dash=[]){
  ctx.beginPath()
  let previous
  for(const direction of points){
    const p=map.project(...lonlat(direction),direction)
    if(p.depth<0||!Number.isFinite(p.x)||!Number.isFinite(p.y)){
      previous=undefined
      continue
    }
    if(previous&&(!map.flat||Math.abs(p.x-previous.x)<map.size/2))ctx.lineTo(p.x,p.y)
    else ctx.moveTo(p.x,p.y)
    previous=p
  }
  ctx.setLineDash(dash)
  ctx.lineWidth=width+2
  ctx.strokeStyle="#0c1830"
  ctx.stroke()
  ctx.lineWidth=width
  ctx.strokeStyle=color
  ctx.stroke()
  ctx.setLineDash([])
}

function coordinates(point){
  const angle=(value,positive,negative)=>positionFormat.format(Math.abs(value))+"° "+(value<0?negative:positive)
  return angle(point.longitude,"E","W")+" · "+angle(point.latitude,"N","S")
}

function distanceText(metres){
  return format.format(metres/1000)+" km · "+format.format(metres/atlasMatchRadius/rad)+"°"
}

function stylePoint(ctx,{x,y},point,isReference,selected,outcome){
  ctx.save()
  const r=selected?7:5.5
  ctx.lineWidth=2
  ctx.strokeStyle=ink
  ctx.fillStyle=isReference?reference:observation
  ctx.beginPath()
  if(isReference){
    ctx.moveTo(x,y-r-1);ctx.lineTo(x+r+1,y)
    ctx.lineTo(x,y+r+1);ctx.lineTo(x-r-1,y);ctx.closePath()
  }else ctx.arc(x,y,r,0,2*Math.PI)
  if(outcome==="unmatched")ctx.fillStyle="#17304a"
  ctx.fill();ctx.stroke()
  if(outcome==="unmatched"){
    ctx.strokeStyle=observation
    ctx.lineWidth=1.8
    ctx.stroke()
  }
  if(selected||outcome==="ambiguous"){
    ctx.beginPath()
    ctx.arc(x,y,r+4,0,2*Math.PI)
    ctx.strokeStyle=selected?"#fff8e9":tie
    ctx.lineWidth=selected?1.8:1.25
    ctx.setLineDash(outcome==="ambiguous"?[2,3]:[])
    ctx.stroke()
    ctx.setLineDash([])
  }
  ctx.font="600 11px system-ui"
  const w=ctx.measureText(point.id).width+9
  const labelX=isReference?x+9:x-w-10
  ctx.fillStyle=ink
  ctx.fillRect(labelX,y-8,w,16)
  ctx.fillStyle=isReference?reference:"#ffdbbc"
  ctx.textBaseline="middle"
  ctx.fillText(point.id,labelX+4,y+1)
  ctx.restore()
}

function createAtlasMatch(runtime,fixture,map,schedule){
  const $=id=>document.getElementById("match-"+id)
  const slider=$("radius"),controls=$("records")
  if(fixture.coordinate_reference!=="OGC:CRS84"||fixture.data_kind!=="synthetic"||
      !Array.isArray(fixture.left)||!fixture.left.length||!Array.isArray(fixture.right)||!fixture.right.length)
    throw Error("Atlas matching requires the synthetic CRS84 study.")
  const observations=fixture.left.map(point=>({...point,direction:vector(point)}))
  const references=fixture.right.map(point=>({...point,direction:vector(point)}))
  const byId=new Map(references.map(point=>[point.id,point]))
  let selected=0,hovered=null,request,result,active=false
  slider.value=String(fixture.nearest.max_m/1000)
  $("provenance").textContent=fixture.provenance

  const typeAt=i=>result.unmatched.includes(i)?"unmatched":result.ambiguous.includes(i)?"ambiguous":"matched"
  const labels={matched:"Matched",ambiguous:"Tied nearest",unmatched:"Outside radius"}
  const buttons=observations.map((point,i)=>{
    const button=element("button")
    button.type="button"
    button.dataset.ordinal=String(i)
    const id=element("small",point.id),name=element("span",point.name),outcome=element("small")
    button.append(id,name,outcome)
    button.onclick=()=>select(i)
    button.onkeydown=event=>{
      if(event.altKey||event.ctrlKey||event.metaKey||event.shiftKey)return
      const delta=event.key==="ArrowUp"?-1:event.key==="ArrowDown"?1:0
      if(!delta&&!["Home","End"].includes(event.key))return
      event.preventDefault()
      const next=event.key==="Home"?0:event.key==="End"?observations.length-1:bound(i+delta,0,observations.length-1)
      select(next)
      buttons[next].button.focus()
    }
    return {button,outcome}
  })
  controls.replaceChildren(...buttons.map(({button})=>button))

  function candidates(i){
    const row=result.rows[i]
    if(row.right)return [byId.get(row.right.id)]
    return (row.right_candidates??[]).slice().sort((a,b)=>a-b).map(index=>references[index])
  }

  function describe(){
    const point=observations[selected],row=result.rows[selected]
    const type=typeAt(selected),targets=candidates(selected)
    const heading=element("h2",point.name)
    const summary=element("p",point.id+" · "+coordinates(point))
    const badge=element("strong",labels[type])
    badge.className="match-status-label"
    badge.dataset.outcome=type
    $("detail").replaceChildren(heading,summary,badge)
    if(!targets.length){
      $("detail").append(element("p","No reference is within "+format.format(request.nearest.max_m/1000)+" km."))
      return
    }
    const list=element("ul")
    for(const target of targets){
      const item=element("li")
      const distance=row.distance_m??angularDistance(point.direction,target.direction)*atlasMatchRadius
      item.append(element("b",target.id+" · "+target.name),element("span",coordinates(target)+" · "+distanceText(distance)))
      list.append(item)
    }
    if(type==="ambiguous")$("detail").append(element("p","Equal nearest distances leave this observation unassigned."))
    $("detail").append(list)
  }

  function refresh(){
    const radius=Number(slider.value)
    slider.setAttribute("aria-valuetext",radius+" kilometres")
    $("radius-value").textContent=format.format(radius)+" km"
    request={...fixture,nearest:{...fixture.nearest,max_m:radius*1000}}
    result=runtime.match(request)
    $("matched").textContent=String(result.matched)
    $("ambiguous").textContent=String(result.ambiguous.length)
    $("unmatched").textContent=String(result.unmatched.length)
    for(const [i,{button,outcome}] of buttons.entries()){
      const type=typeAt(i)
      button.dataset.outcome=type
      outcome.textContent=labels[type]
    }
    select(selected)
  }

  function select(index){
    if(!active||!observations[index])return
    selected=index
    for(const [i,{button}] of buttons.entries())button.setAttribute("aria-pressed",String(i===selected))
    describe()
    schedule(false)
  }

  function fit(){
    map.center(...centre,map.flat?20:8)
    schedule()
  }

  slider.oninput=refresh
  $("fit").onclick=fit
  $("download").onclick=()=>{
    if(!request)return
    const uri=URL.createObjectURL(new Blob([JSON.stringify(request,null,2)+"\n"],{type:"application/json"}))
    const link=element("a")
    link.href=uri
    link.download="dateline-match.json"
    link.click()
    setTimeout(()=>URL.revokeObjectURL(uri),1000)
  }

  const meridian=Array.from({length:181},(_,i)=>globe(180,i-90))
  return {
    open(){
      active=true
      hovered=null
      $("panel").dataset.ready="false"
      refresh()
      fit()
    },
    close(){
      active=false
      $("panel").dataset.ready="false"
    },
    fit,
    select,
    hover(index){
      if(index===hovered)return
      hovered=index
      schedule(false)
    },
    draw(ctx){
      const marks=[]
      trace(ctx,map,meridian,"#a4d9d2ab",1.1,[4,5])
      const dateLine=map.project(180,-11)
      if(dateLine.visible){
        ctx.save()
        ctx.fillStyle="#cff4ed"
        ctx.shadowColor=ink
        ctx.shadowBlur=4
        ctx.font="600 11px system-ui"
        ctx.fillText("180°",dateLine.x+6,dateLine.y)
        ctx.restore()
      }
      const angle=request.nearest.max_m/atlasMatchRadius
      trace(ctx,map,atlasMatchCircle(observations[selected].direction,angle),"#fff0ae",1.45,[4,4])
      for(const [i,point] of observations.entries()){
        const tied=typeAt(i)==="ambiguous"
        for(const target of candidates(i))
          trace(ctx,map,atlasGreatCircle(point.direction,target.direction),
            i===selected?(tied?tie:"#fff2dd"):(tied?"#ffde988e":"#c6f5e6aa"),i===selected?2.65:1.25,tied?[3,4]:[])
      }
      for(const target of references){
        const projected=map.project(target.longitude,target.latitude,target.direction)
        if(projected.visible)stylePoint(ctx,projected,target,true,false)
      }
      for(const [i,point] of observations.entries()){
        const projected=map.project(point.longitude,point.latitude,point.direction)
        if(!projected.visible)continue
        stylePoint(ctx,projected,point,false,i===selected||i===hovered,typeAt(i))
        marks.push({x:projected.x,y:projected.y,r:17,matchOrdinal:i})
      }
      if($("panel").dataset.ready!=="true")$("panel").dataset.ready="true"
      return marks
    },
    snapshot(){
      return active?structuredClone({request,result,selected,renderer:"checked Wasm matching · WebGPU Atlas with map overlay"}):null
    },
  }
}

return {atlasMatchRadius,atlasGreatCircle,atlasMatchCircle,createAtlasMatch}
})()
