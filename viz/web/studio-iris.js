import {irisSpecimenKey,publicIrisRows} from "./samples.js"

const irisStudies = {
  petals:"Petal dimensions",
  extrema:"Petal range",
  flowers:"Iris morphology",
  iris_scores:"Iris scores",
  iris_row:"Sepals and petals",
  compare:"Paired plots",
}

export function isIrisStudy(name){
  return Object.hasOwn(irisStudies,name)
}

export function irisSpecimenIndex(key){
  if(typeof key!=="string"||!/^Iris-\d{3}$/.test(key))return null
  const index=Number(key.slice(5))-1
  return index>=0&&index<publicIrisRows().length?index:null
}

let irisGuard
function irisTableGuard(){
  if(irisGuard)return irisGuard
  const rows=publicIrisRows().map(row=>[row.sepal,row.sepal_width,row.petal,row.petal_width,row.species])
  const bytes=new TextEncoder().encode(JSON.stringify(rows))
  let hash=0xcbf29ce484222325n
  for(const byte of bytes)hash=BigInt.asUintN(64,(hash^BigInt(byte))*0x100000001b3n)
  return irisGuard="i1-"+hash.toString(16).padStart(16,"0")
}

export function setIrisSpecimen(url,key){
  url.searchParams.delete("specimen")
  url.searchParams.delete("iris")
  if(key!=null&&isIrisStudy(url.hash.slice(1))&&irisSpecimenIndex(key)!=null){
    url.searchParams.set("specimen",key)
    url.searchParams.set("iris",irisTableGuard())
  }
}

export function irisSpecimenFromURL(url){
  const values=url.searchParams.getAll("specimen")
  if(values.length!==1||!isIrisStudy(url.hash.slice(1)))return null
  const guards=url.searchParams.getAll("iris")
  if(guards.length>1||guards.length===1&&guards[0]!==irisTableGuard())return null
  return irisSpecimenIndex(values[0])!=null?values[0]:null
}

export function irisSpecimenURL(route,key){
  const url=new URL(location.href)
  url.search=""
  url.hash=route
  setIrisSpecimen(url,key)
  return url
}

export function fillIrisSpecimens(select){
  if(select.options.length)return
  const placeholder=new Option("Choose a specimen","")
  select.add(placeholder)
  let group
  for(const [index,row] of publicIrisRows().entries()){
    if(group?.label!==row.species){
      group=document.createElement("optgroup")
      group.label=row.species
      select.add(group)
    }
    const key=irisSpecimenKey(index)
    group.append(new Option(key,key))
  }
}

export function fillIrisStudies(select,current){
  select.replaceChildren(...Object.entries(irisStudies).filter(([route])=>route!==current)
    .map(([route,title])=>new Option(title,route)))
}

function irisHits(model,scene){
  const count=publicIrisRows().length
  if(!count||!["scatter","scatter3d"].includes(model.kind)||model.resident||model.execution?.sampling||
      !model.series.every(series=>series.points.length===count)||scene.hits.length!==count)return null
  const hits=new Map()
  for(const hit of scene.hits){
    if(!Number.isInteger(hit.index)||hit.index<0||hit.index>=count||hits.has(hit.index))return null
    const point=model.series[hit.series]?.points[hit.index]
    if(!point||hit.value.some((value,k)=>value!==point[k]))return null
    hits.set(hit.index,hit.series)
  }
  return hits
}

// An interval index is a group, never a specimen ordinal. Validate the
// checked chart against the public rows and retain every tied endpoint.
function irisRanges(model,scene){
  const rows=publicIrisRows()
  if(model.kind!=="interval"||model.resident||model.series.length!==1||
    !model.categories?.length||model.categories.length!==scene.hits.length||
    new Set(model.categories).size!==model.categories.length)return null
  const members=new Map(),groups=new Map()
  for(const {index,series,value} of scene.hits){
    const species=model.categories[index],point=model.series[0].points[index]
    if(series!==0||!species||!point||groups.has(index)||point[0]!==index||
      !value.every((x,k)=>x===point[k]))return null
    const indices=rows.flatMap((r,i)=>r.species===species?[i]:[])
    if(!indices.length||indices.length!==model.execution?.groups?.[index])return null
    const lengths=indices.map(i=>rows[i].petal)
    const low=Math.min(...lengths),high=Math.max(...lengths)
    // The device returns f32 endpoints. The reference path uses f64.
    const tolerance=model.execution.target==="WebGPU compute"?1e-6:1e-12
    if(!(Math.abs(point[1]-point[2]-low)<=tolerance&&Math.abs(point[1]+point[2]-high)<=tolerance))return null
    const group={index,low,high,shortest:indices.filter(i=>rows[i].petal===low),
      longest:indices.filter(i=>rows[i].petal===high)}
    groups.set(index,group)
    for(const i of indices)members.set(i,group)
  }
  return members.size===rows.length?{members,groups}:null
}

export function studioIrisLinks({read,write,jump}){
  const $=id=>document.getElementById(id)
  const strip=$("irisLinks"),plot=$("plot"),select=$("irisSpecimen"),target=$("irisStudy"),link=$("irisOpen")
  const output=$("irisDetails")
  const shortest=$("irisMinimum"),longest=$("irisMaximum"),hint=$("irisHint")
  const originalHint=hint.textContent
  let view,study,hits,candidate,chosen,gesture,ranges
  function stepEndpoint(end,group=ranges?.members.get(chosen)){
    const indices=group?.[end]
    if(indices?.length)choose(indices[(indices.indexOf(chosen)+1)%indices.length],true)
  }
  shortest.onclick=()=>stepEndpoint("shortest")
  longest.onclick=()=>stepEndpoint("longest")

  function describe(){
    const group=ranges?.members.get(chosen)
    shortest.hidden=longest.hidden=!group
    link.hidden=chosen==null
    if(chosen==null){
      link.removeAttribute("href")
      output.textContent=""
      return
    }
    const key=irisSpecimenKey(chosen),row=publicIrisRows()[chosen]
    link.href=irisSpecimenURL(target.value,key)
    output.textContent=key+" · "+row.species+" · UCI row "+(chosen+1)+
      " · Sepal "+row.sepal+" × "+row.sepal_width+" cm · Petal "+row.petal+" × "+row.petal_width+" cm"
    if(group){
      output.textContent+=" · Observed range "+group.low+"–"+group.high+" cm"
      for(const [button,label,indices] of [[shortest,"Shortest",group.shortest],[longest,"Longest",group.longest]]){
        const position=indices.indexOf(chosen)
        button.textContent=label+" · "+publicIrisRows()[indices[0]].petal+" cm"+(indices.length>1?" · "+indices.length+" tied":"")
        if(position!==-1)output.textContent+=" · "+label.toLowerCase()+
          (indices.length>1?" "+(position+1)+" of "+indices.length:"")
      }
    }
  }

  function choose(index,updateURL=false){
    chosen=hits?.has(index)?index:null
    select.value=chosen==null?"":irisSpecimenKey(chosen)
    const mark=ranges?.members.get(chosen)?.index??chosen
    view?.emphasize(mark==null?[]:[mark])
    if(mark!=null)view.inspectMark(mark,hits.get(chosen))
    describe()
    if(updateURL)write(chosen==null?null:irisSpecimenKey(chosen))
  }

  select.onchange=()=>choose(irisSpecimenIndex(select.value),true)
  target.onchange=describe
  link.onclick=event=>{
    if(event.button!==0||event.altKey||event.ctrlKey||event.metaKey||event.shiftKey)return
    event.preventDefault()
    jump(target.value,irisSpecimenKey(chosen))
  }

  const canvasEvent=event=>event.target.matches("canvas[role=img]")
  plot.addEventListener("pointerdown",event=>{
    if(!hits||!canvasEvent(event)||!event.isPrimary||event.button!==0)return
    gesture={id:event.pointerId,x:event.clientX,y:event.clientY,moved:false}
  },true)
  plot.addEventListener("pointermove",event=>{
    if(event.pointerId!==gesture?.id)return
    if(Math.hypot(event.clientX-gesture.x,event.clientY-gesture.y)>5)gesture.moved=true
  },true)
  plot.addEventListener("pointercancel",event=>{
    if(event.pointerId===gesture?.id)gesture=undefined
  },true)
  plot.addEventListener("pointerup",event=>{
    if(event.pointerId!==gesture?.id)return
    if(hits&&!gesture.moved&&canvasEvent(event)&&Math.hypot(event.clientX-gesture.x,event.clientY-gesture.y)<=5&&candidate!=null){
      const group=ranges?.members.get(candidate)
      if(group){
        // Whisker positions are in layout coordinates and can change after
        // every resize. Read the current hit instead of retaining a pixel.
        const hit=view.scene.hits.find(hit=>hit.index===group.index)
        const rect=event.target.getBoundingClientRect()
        const y=(event.clientY-rect.top)*view.layoutSize[1]/rect.height
        if(hit)stepEndpoint(y<hit.pos[1]-1?"longest":"shortest",group)
      }else choose(candidate,true)
    }
    gesture=undefined
  })
  plot.addEventListener("keydown",event=>{
    if(!hits||!canvasEvent(event)||event.key!=="Enter"||event.altKey||event.ctrlKey||event.metaKey)return
    if(candidate!=null){
      event.preventDefault()
      choose(candidate,true)
    }
  })

  function hide(clear=false){
    if(view&&view.scene&&!view.scene.resident)view.emphasize([])
    if(clear)write(null)
    view=study=hits=candidate=chosen=gesture=ranges=undefined
    shortest.hidden=longest.hidden=true
    hint.textContent=originalHint
    strip.hidden=true
    link.hidden=true
    link.removeAttribute("href")
    select.value=""
    output.textContent=""
  }

  return {
    hide,
    show(doc,result,plotView){
      const name=doc.sample.name
      const eligible=isIrisStudy(name)&&name!=="compare"&&!doc.sample.snapshot&&!doc.changed&&!doc.arrow&&!doc.privateIrisInput&&
        !result.preview&&result.source===doc.sample.source&&result.data===doc.originalData&&!result.hidden.size
      ranges=eligible&&name==="extrema"?irisRanges(result.model,plotView.scene):null
      const nextHits=ranges?new Map([...ranges.members.keys()].map(index=>[index,0])):
        eligible?irisHits(result.model,plotView.scene):null
      if(!nextHits){hide(name===location.hash.slice(1));return}
      view=plotView
      hits=nextHits
      candidate=undefined
      if(study!==name){
        study=name
        fillIrisStudies(target,name)
      }
      fillIrisSpecimens(select)
      hint.textContent=ranges?"Select the top or bottom of a whisker to follow a flower. Press the same end again to cycle through ties.":originalHint
      strip.hidden=false
      choose(irisSpecimenIndex(read()))
    },
    pick(hit){
      if(ranges)candidate=hit?.series===0?ranges.groups.get(hit.index)?.shortest[0]:undefined
      else candidate=hits?.get(hit?.index)===hit?.series?hit?.index:undefined
    },
  }
}
