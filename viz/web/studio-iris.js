import {irisSpecimenKey,publicIrisRows} from "./samples.js"

const irisStudies = {
  petals:"Petal dimensions",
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

export function studioIrisLinks({read,write,jump}){
  const $=id=>document.getElementById(id)
  const strip=$("irisLinks"),plot=$("plot"),select=$("irisSpecimen"),target=$("irisStudy"),link=$("irisOpen")
  const output=$("irisDetails")
  let view,study,hits,candidate,chosen,gesture

  function describe(){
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
  }

  function choose(index,updateURL=false){
    chosen=hits?.has(index)?index:null
    select.value=chosen==null?"":irisSpecimenKey(chosen)
    view?.emphasize(chosen==null?[]:[chosen])
    if(chosen!=null)view.inspectMark(chosen,hits.get(chosen))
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
      choose(candidate,true)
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
    view=study=hits=candidate=chosen=gesture=undefined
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
      const nextHits=eligible?irisHits(result.model,plotView.scene):null
      if(!nextHits){hide(name===location.hash.slice(1));return}
      view=plotView
      hits=nextHits
      candidate=undefined
      if(study!==name){
        study=name
        fillIrisStudies(target,name)
      }
      fillIrisSpecimens(select)
      strip.hidden=false
      choose(irisSpecimenIndex(read()))
    },
    pick(hit){
      candidate=hits?.get(hit?.index)===hit?.series?hit?.index:undefined
    },
  }
}
