import {createRuntime,showWebGPUError} from "./engine.js"
import {createView} from "./view.js"
import {applyPalette} from "./palettes.js"

async function buoyWatch(){
  const source=/*BUOY_SOURCE*/""
  const data=/*BUOY_DATA*/null
  const el=id=>document.getElementById("buoy"+id)
  const main=el("Study"),plot=el("Plot"),slider=el("Snapshot"),body=el("Rows")
  const reduced=matchMedia("(prefers-reduced-motion: reduce)")
  const colors=applyPalette("coast")
  const fixedDomains=[[13,19],[6.5,9.5]]
  const number=new Intl.NumberFormat("en-US",{minimumFractionDigits:1,maximumFractionDigits:1})
  const format=value=>value===null?"—":number.format(value)
  const text=(id,value)=>{el(id).textContent=value}
  const gallery=el("Gallery")
  if(location.protocol==="file:"){gallery.href="./viz-lang-Studio.html";gallery.textContent="Studio"}
  else if(location.pathname.endsWith(".html"))gallery.href="./examples.html"
  let runtime,view,models,stations,current=0,version=0,closed=false,changing=false,animate=true

  function dispose(){
    if(closed)return
    closed=true
    version++
    reduced.removeEventListener("change",motionPolicy)
    view?.destroy()
    runtime?.destroy()
    main.dataset.ready="false"
  }
  function failure(error){
    if(closed)return
    dispose()
    main.dataset.unavailable=""
    for(const input of main.querySelectorAll("button,input"))input.disabled=true
    if(error.code==="E_WEBGPU"){
      if(!plot.querySelector("[data-webgpu-error]"))showWebGPUError(plot,error)
      el("Status").hidden=true
    }else{
      text("Status",error.message)
      el("Status").hidden=false
    }
  }
  function motionPolicy(){
    const button=el("Motion")
    button.disabled=closed||!view||reduced.matches
    button.setAttribute("aria-pressed",String(animate&&!reduced.matches))
    button.textContent=reduced.matches?"Reduced motion":animate?"Motion on":"Motion off"
  }
  function selectionKey(value){return {column:"station",kind:"string",value}}
  function stationName(key){return stations.get(key)??key}
  function renderSelection(pinned){
    const key=pinned?.key.value
    text("Pinned",key?stationName(key):"No station pinned")
    text("Reading",pinned?
      key+" · "+format(pinned.value[0])+" °C · "+format(pinned.value[1])+" mg/L O₂":
      "Select a station in the plot or table.")
    main.dataset.station=key??""
    for(const button of body.querySelectorAll("button")){
      const active=button.dataset.station===key
      button.setAttribute("aria-pressed",String(active))
      button.closest("tr").dataset.pinned=String(active)
    }
  }
  function onSelect(pinned){
    if(closed||changing)return
    renderSelection(pinned)
    text("Transition",pinned?"Input row "+(pinned.index+1)+" at "+data.snapshots[current].time+" UTC.":"Pin cleared.")
  }
  function drawRows(rows){
    const focus=body.contains(document.activeElement)?document.activeElement.dataset.station:undefined
    let restore
    const items=rows.map(([key,temperature,oxygen])=>{
      const tr=document.createElement("tr")
      const station=document.createElement("th")
      station.scope="row"
      const button=document.createElement("button")
      button.type="button"
      button.dataset.station=key
      button.disabled=temperature===null||oxygen===null
      button.setAttribute("aria-pressed","false")
      if(button.disabled)button.setAttribute("aria-label",stationName(key)+" "+key+", missing measurement")
      const tag=document.createElement("span")
      tag.className="buoy-id"
      tag.textContent=key
      button.append(tag,stationName(key))
      station.append(button)
      tr.append(station)
      for(const value of [temperature,oxygen]){
        const cell=document.createElement("td")
        cell.textContent=format(value)
        if(value===null)cell.setAttribute("aria-label","Missing measurement")
        tr.append(cell)
      }
      if(!button.disabled&&key===focus)restore=button
      return tr
    })
    body.replaceChildren(...items)
    if(focus)(restore??slider).focus({preventScroll:true})
  }
  function selectionNote(previous,next,snapshot){
    if(!previous)return "Choose a station to follow it across snapshots."
    const key=previous.key.value
    const name=stationName(key)
    if(!next)return snapshot.rows.some(row=>row[0]===key)?
      name+" has a missing measurement at "+snapshot.time+" UTC. Pin cleared.":
      name+" is absent at "+snapshot.time+" UTC. Pin cleared."
    const moved=previous.value.some((value,i)=>value!==next.value[i])
    if(previous.index!==next.index)return name+" moved from input row "+(previous.index+1)+" to "+(next.index+1)+
      (moved?" and its reading changed.":" with the same reading.")
    return name+(moved?" has a new reading.":" keeps the same reading.")+" Input row "+(next.index+1)+"."
  }
  function describeChanges(previous,snapshot){
    const valid=row=>row&&row[1]!==null&&row[2]!==null
    const observations=new Map(snapshot.rows.map(row=>[row[0],row]))
    const missing=snapshot.rows.filter(row=>!valid(row)).map(row=>stationName(row[0]))
    if(!previous)return observations.size+" stations in the first snapshot."
    const prior=new Map(previous.rows.map(row=>[row[0],row]))
    let moved=0
    const entered=[],absent=[]
    for(const [key,row] of observations){
      if(!valid(row))continue
      const before=prior.get(key)
      if(!valid(before))entered.push(stationName(key))
      else if(before[1]!==row[1]||before[2]!==row[2])moved++
    }
    for(const key of prior.keys())if(!observations.has(key))absent.push(stationName(key))
    return [
      moved===1?"1 station changed position":moved+" stations changed position",
      missing.length?"Missing reading: "+missing.join(", "):"",
      entered.length?"New reading: "+entered.join(", "):"",
      absent.length?"Absent: "+absent.join(", "):"",
    ].filter(Boolean).join(" · ")+"."
  }
  async function show(index,{initial=false,announce=true}={}){
    if(closed||!view||!Number.isInteger(index)||!models[index])return
    const token=++version
    const before=view.selectedMark
    const previous=data.snapshots[current]
    const snapshot=data.snapshots[index]
    const chart=models[index]
    changing=true
    main.dataset.ready="false"
    try{
      current=index
      const motion=animate&&!reduced.matches
      view.update(motion?chart:{...chart,interaction:{...chart.interaction,animation:null,update:null}},true)
      if(initial&&!view.selectKey(selectionKey("N-04")))throw Error("North Jetty is missing from the first checked snapshot.")
      const after=view.selectedMark
      slider.value=String(index)
      slider.setAttribute("aria-valuetext",snapshot.time+" UTC, snapshot "+(index+1)+" of "+models.length)
      text("Time",snapshot.time)
      el("Back").disabled=index===0
      el("Next").disabled=index===models.length-1
      drawRows(snapshot.rows)
      renderSelection(after)
      if(announce){
        text("Transition",initial?"North Jetty is pinned. Move to 09:00 to see its key stay selected.":
          selectionNote(before,after,snapshot))
        text("Changes",describeChanges(initial?null:previous,snapshot))
      }
    }catch(error){failure(error);return}
    finally{changing=false}
    try{
      await view.ready()
      if(!closed&&token===version){
        main.dataset.ready="true"
        el("Status").hidden=true
      }
    }catch(error){if(token===version)failure(error)}
  }

  function checkedModels(){
    if(data?.format!=="viz-buoy-watch@1"||typeof data.provenance!=="string"||
      !Array.isArray(data.stations)||!Array.isArray(data.snapshots)||data.snapshots.length!==4)
      throw Error("Invalid bundled buoy observations.")
    stations=new Map(data.stations.map(({key,name})=>[key,name]))
    if(stations.size!==data.stations.length)throw Error("Bundled station keys must be unique.")
    return data.snapshots.map(({rows})=>{
      const chart=runtime.bind(source,"buoy_watch",rows)
      const keys=chart.selection_keys
      if(chart.kind!=="scatter"||chart.interaction?.key!=="station"||
        chart.interaction.update?.duration_ms!==700||chart.interaction.update.easing!=="smoothstep"||
        keys?.column!=="station"||
        keys.kind!=="string"||keys.values.length!==rows.length||
        chart.axes[0]!=="Temperature (°C)"||chart.axes[1]!=="Dissolved oxygen (mg/L)"||
        rows.some(([key,x,y],i)=>{
          const point=chart.series[0].points[i]
          return !stations.has(key)||keys.values[i]!==key||
            (x===null||y===null?point!==null:point?.[0]!==x||point?.[1]!==y)
        }))throw Error("The checked buoy chart differs from its input observations.")
      return {...chart,domains:fixedDomains}
    })
  }

  text("Code",source)
  addEventListener("pagehide",event=>{if(!event.persisted)dispose()})
  try{
    const instance=await createRuntime(wasmBytes(),{compute:"wasm"})
    if(closed){instance.destroy();return}
    runtime=instance
    models=checkedModels()
    text("Provenance",data.provenance)
    const mounted=await createView(plot,runtime,{colors,onSelect,onError:failure})
    if(closed){mounted.destroy();return}
    view=mounted
    reduced.addEventListener("change",motionPolicy)
    motionPolicy()
    slider.max=String(models.length-1)
    slider.disabled=false
    slider.oninput=()=>void show(slider.valueAsNumber)
    el("Back").onclick=()=>void show(current-1)
    el("Next").onclick=()=>void show(current+1)
    el("Motion").onclick=()=>{
      if(closed||reduced.matches)return
      animate=!animate
      motionPolicy()
      void show(current,{announce:false})
    }
    body.onclick=event=>{
      const button=event.target.closest("button[data-station]")
      if(!closed&&button&&!button.disabled)view.selectKey(selectionKey(button.dataset.station))
    }
    window.vizBuoys=Object.freeze({
      get selection(){return closed?null:view?.selectedMark},
      get animating(){return !closed&&(!!view?.updateAnimating||!!view?.selectionAnimating)},
      get motion(){
        return {updating:!closed&&!!view?.updateAnimating,pinning:!closed&&!!view?.selectionAnimating,
          progress:closed?null:view?.updateProgress}
      },
      motionPoint(key){
        if(closed)return null
        const index=models[current].selection_keys.values.indexOf(key)
        const i=view.scene.hits.findIndex(hit=>hit.series===0&&hit.index===index)
        if(i===-1)return null
        const target=Array.from(view.scene.dots.subarray(i*5,i*5+2))
        const origin=view.scene.dotOrigins?Array.from(view.scene.dotOrigins.subarray(i*2,i*2+2)):target.slice()
        const progress=Math.fround(view.scene.dotProgress??1)
        const position=origin.map((value,i)=>Math.fround(value+(target[i]-value)*progress))
        return {origin,target,position}
      },
      point(key){
        if(closed)return null
        const index=models[current].selection_keys.values.indexOf(key)
        const hit=view.scene.hits.find(hit=>hit.series===0&&hit.index===index)
        if(!hit)return null
        const rect=plot.getBoundingClientRect(),[w,h]=view.layoutSize
        return [rect.left+hit.pos[0]*rect.width/w,rect.top+hit.pos[1]*rect.height/h]
      },
    })
    await show(0,{initial:true})
  }catch(error){failure(error)}
}
buoyWatch()
