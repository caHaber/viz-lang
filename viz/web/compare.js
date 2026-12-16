import {showWebGPUError} from "./engine.js"
import {fillIrisSpecimens,fillIrisStudies,irisSpecimenIndex,irisSpecimenURL} from "./studio-iris.js"
import {publicIrisRows} from "./samples.js"
import {checkedPair,createPairEditor} from "./compare-editor.js"

export function createComparison({runtime,viewFactory,demo,stations,colors,download,onClose,onRoute,onSpecimen,onIrisStudy}){
  const dialog=document.getElementById("compareDialog")
  const find=id=>dialog.querySelector("#compare"+id)
  const groups=find("Groups"),details=find("Details"),choices=find("Selected")
  const specimen=find("Specimen"),irisDestination=find("IrisStudy"),irisLink=find("IrisOpen")
  const setup=find("Setup"),compact=matchMedia("(max-width:700px)")
  const plots=dialog.querySelector(".compare-plots")
  const switches=[find("SharedX"),find("SharedY")]
  const panes=["Left","Right"].map((label,i)=>{
    const root=find(label+"Plot")
    return {label,i,root,wrap:root.parentElement,box:root.nextElementSibling}
  })
  let comparison=demo,result,enabled=new Set(),selected=new Set()
  let study="compare",pending,publicIris=false
  const privateStudies=new Map()
  const editor=createPairEditor({runtime,find,download,show:next=>check(comparison,true,next)})
  let palette,categoryColors=new Map()
  let hover,inspection,brushMode=false,generation=0,request=0

  function arrange(){
    const focused=document.activeElement
    setup.open=!compact.matches
    if(compact.matches)plots.before(details)
    else find("Announcement").before(details)
    if(!dialog.open)return
    const summary=find("SetupSummary")
    if(compact.matches&&setup.contains(focused)&&focused!==summary)summary.focus()
    else if(!compact.matches&&focused===summary)find("Study").focus()
  }
  compact.addEventListener("change",()=>{if(dialog.open)arrange()})

  function element(tag,text,cls){
    const node=document.createElement(tag)
    if(text!==undefined)node.textContent=text
    if(cls)node.className=cls
    return node
  }
  function error(message){
    find("Error").textContent=message||""
    find("Error").hidden=!message
  }
  function axisName(chart,i){
    const label=chart.model.axes[i]||["X","Y"][i]
    const unit=chart.units[i]
    return unit&&!label.includes("("+unit+")")?label+" ("+unit+")":label
  }
  const format=value=>value.toLocaleString("en-US",{maximumSignificantDigits:6})
  function isVisible(pane,index){
    return pane.points[index]!=null&&(!result.categories.length||enabled.has(pane.chart.groups[index]))
  }
  function observation(pane,key){
    const point=pane.indices.get(key)
    if(point===undefined)return null
    return {chart:pane.chart.name,chart_id:pane.chart.id,data_id:pane.chart.data_id,group:pane.chart.groups[point],
      axes:[0,1].map(i=>({name:pane.chart.model.axes[i]||["X","Y"][i],unit:pane.chart.units[i],value:pane.points[point][i]}))}
  }
  function observationText(data){
    return data.axes.map((axis,i)=>{
      const label=axis.name||["X","Y"][i]
      const unit=axis.unit&&!label.includes("("+axis.unit+")")?" "+axis.unit:""
      return label+" "+format(axis.value)+unit
    }).join(" · ")
  }
  function showDetails(key){
    details.replaceChildren()
    if(key===undefined){
      details.textContent="Inspect a mark to see the paired values for its key."
      return
    }
    const group=panes.map(pane=>observation(pane,key)?.group).find(Boolean)
    details.append(element("p","Key "+key+(group?" · "+group:""),"compare-key"))
    const pair=element("div",undefined,"compare-pair")
    for(const pane of panes){
      const observationData=observation(pane,key)
      const panel=element("div",undefined,"compare-observation")
      panel.append(element("b",pane.chart.model.title||pane.chart.name))
      if(observationData){
        const text=observationText(observationData)
        panel.append(element("span",text))
        if(!isVisible(pane,pane.indices.get(key)))panel.append(element("span"," · Hidden by category"))
      }else panel.append(element("span","No plotted observation for this key"))
      pair.append(panel)
    }
    details.append(pair)
  }
  function highlight(){
    if(!result)return
    const keys=new Set(selected)
    if(hover)keys.add(hover.key)
    else if(inspection!==undefined)keys.add(inspection)
    for(const pane of panes){
      const indices=[]
      for(const key of keys){
        const index=pane.indices.get(key)
        if(index!==undefined&&isVisible(pane,index))indices.push(index)
      }
      pane.view?.emphasize(indices)
    }
    showDetails(hover?.key??inspection)
  }
  function publicSpecimen(){
    if(!publicIris||study!=="compare"||selected.size!==1||enabled.size!==result.categories.length)return null
    return selected.values().next().value
  }
  function updateIrisControl(){
    const available=publicIris&&study==="compare"&&enabled.size===result.categories.length
    find("Iris").hidden=!available
    if(!available){
      irisLink.hidden=true
      irisLink.removeAttribute("href")
      specimen.value=""
      return
    }
    fillIrisSpecimens(specimen)
    if(!irisDestination.options.length){
      fillIrisStudies(irisDestination,"compare")
      irisDestination.value="iris_scores"
    }
    const key=publicSpecimen()
    specimen.value=key??""
    irisLink.hidden=!key
    if(key)irisLink.href=irisSpecimenURL(irisDestination.value,key)
    else irisLink.removeAttribute("href")
  }
  specimen.onchange=()=>commit(specimen.value?[specimen.value]:[])
  irisDestination.onchange=updateIrisControl
  irisLink.onclick=event=>{
    if(!onIrisStudy||event.button!==0||event.altKey||event.ctrlKey||event.metaKey||event.shiftKey)return
    event.preventDefault()
    onIrisStudy(irisDestination.value,publicSpecimen())
  }
  function updateSelection(){
    if(!selected.has(inspection))inspection=[...selected].at(-1)
    const [left]=panes
    const paired=[...selected].filter(key=>{
      const index=left.indices.get(key)
      return index!==undefined&&left.chart.peer[index]!=null
    }).length
    find("SelectionStatus").textContent=selected.size?
      selected.size+" selected "+(selected.size===1?"key":"keys")+" · "+paired+" paired":"No keys selected"
    find("Clear").disabled=!selected.size
    find("Export").disabled=!selected.size
    find("SelectedControl").hidden=!selected.size
    choices.replaceChildren(...[...selected].map(key=>{
      const option=element("option",key)
      option.value=key
      return option
    }))
    if(inspection!==undefined)choices.value=inspection
    highlight()
    updateIrisControl()
  }
  function showHover(pane,index,announce=false){
    if(!result)return
    const key=pane.chart.keys[index]
    if(typeof key==="string"&&isVisible(pane,index)){
      pane.cursor=index
      hover={pane,index,key}
      if(announce){
        const paired=panes.map(side=>{
          const data=observation(side,key)
          return data?observationText(data):"No plotted observation"
        })
        find("Announcement").textContent="Key "+key+". Left "+paired[0]+". Right "+paired[1]+"."
      }
    }else if(hover?.pane===pane)hover=undefined
    highlight()
  }
  function commit(keys,add=false,toggle=false,reflect=true){
    if(!add)selected.clear()
    for(const key of keys){
      if(toggle&&selected.has(key))selected.delete(key)
      else selected.add(key)
    }
    inspection=[...selected].at(-1)
    hover=undefined
    updateSelection()
    if(reflect)onSpecimen?.(publicSpecimen())
  }
  function renderGroups(){
    groups.replaceChildren(...result.categories.map(category=>{
      const button=element("button",category)
      button.type="button"
      if(categoryColors.has(category))button.style.setProperty("--group-color",palette[categoryColors.get(category)])
      button.setAttribute("aria-pressed",String(enabled.has(category)))
      button.onclick=()=>{
        if(enabled.has(category))enabled.delete(category)
        else enabled.add(category)
        button.setAttribute("aria-pressed",String(enabled.has(category)))
        for(const key of selected){
          if(!panes.some(pane=>isVisible(pane,pane.indices.get(key))))selected.delete(key)
        }
        hover=undefined
        renderPlots()
        onSpecimen?.(null)
      }
      return button
    }))
  }
  function renderPlots(){
    for(const pane of panes){
      const {chart,points}=pane
      const visible=points.reduce((sum,_,i)=>sum+Number(isVisible(pane,i)),0)
      const title=chart.model.title||chart.name
      find(pane.label+"Title").textContent=title
      const scales=chart.domains.map(pair=>pair.map(format).join("–"))
      find(pane.label+"Axes").textContent=axisName(chart,0)+" "+scales[0]+" · "+axisName(chart,1)+" "+scales[1]
      pane.view?.update(pane.model)
      const canvas=pane.root.querySelector("canvas[role=img]")
      if(canvas){
        canvas.setAttribute("aria-label",title+", "+visible+" plotted observations")
        canvas.setAttribute("aria-describedby","compareInstructions")
      }
      if(pane.view)find(pane.label+"Renderer").textContent="Reference layout · "+pane.view.renderer+" draw"
    }
    updateSelection()
  }
  function verifyPublicIris(next){
    if(next.source!==demo.source||next.spec.left!==demo.spec.left||next.spec.right!==demo.spec.right)return false
    const rows=publicIrisRows(),[left,right]=panes
    if(!rows.length||left.indices.size!==rows.length||right.indices.size!==rows.length)return false
    for(const [key,i] of left.indices){
      const row=rows[irisSpecimenIndex(key)],j=right.indices.get(key)
      if(!row||j===undefined||left.chart.peer[i]!==j||right.chart.peer[j]!==i||
          left.chart.groups[i]!==row.species||right.chart.groups[j]!==row.species||
          left.points[i][0]!==row.sepal||left.points[i][1]!==row.sepal_width||
          right.points[j][0]!==row.petal||right.points[j][1]!==row.petal_width)return false
    }
    return true
  }
  function check(next,keep=false,prepared){
    const checked=prepared??runtime.compare(next.source,next.spec)
    comparison=next
    result=checked
    // Reserve the accent for active selection. Many categories still
    // have explicit named controls, never cycle ambiguous color keys.
    const indices=[0,1,2,7]
    categoryColors=new Map(checked.categories.length<=indices.length?
      checked.categories.map((group,i)=>[group,indices[i]]):[])
    hoveredOff()
    if(!keep){
      selected=new Set()
      inspection=undefined
      enabled=new Set(checked.categories)
    }
    switches.forEach((input,i)=>{
      input.checked=next.spec.shared[i]===true
      input.disabled=!!next.evidence
      input.title=next.evidence?"Shared scales are required by this comparison.":""
    })
    find("Title").textContent=next.title
    find("Provenance").textContent=next.provenance
    find("Counts").textContent=checked.matched+(checked.matched===1?" matched key · ":" matched keys · ")+checked.only_left+" left only · "+checked.only_right+" right only"
    for(const pane of panes){
      if(!keep)pane.cursor=undefined
      pane.chart=pane.i===0?checked.left:checked.right
      pane.model={...pane.chart.model,domains:pane.chart.domains}
      pane.points=pane.chart.model.series[0].points
      pane.indices=new Map(pane.chart.keys.flatMap((key,i)=>typeof key==="string"&&pane.points[i]!=null?[[key,i]]:[]))
    }
    publicIris=verifyPublicIris(next)
    renderGroups()
    renderPlots()
    error()
  }
  function hoveredOff(){
    hover=undefined
    find("Announcement").textContent=""
  }

  function pointerPoint(pane,event){
    const rect=pane.root.getBoundingClientRect()
    return [
      (event.clientX-rect.left)*Math.max(280,pane.root.clientWidth)/rect.width,
      (event.clientY-rect.top)*Math.max(240,pane.root.clientHeight)/rect.height,
    ]
  }
  function hitKey(pane,[x,y]){
    let nearest,distance=18**2
    for(const hit of pane.view.scene.hits){
      if(!hit||!isVisible(pane,hit.index))continue
      const [a,b]=hit.pos
      const d=(a-x)**2+(b-y)**2
      if(d<distance){distance=d;nearest=pane.chart.keys[hit.index]}
    }
    return nearest
  }
  function finishPointer(pane,event){
    const gesture=pane.gesture
    if(!gesture||event.pointerId!==gesture.id)return
    pane.gesture=undefined
    pane.box.hidden=true
    if(event.type!=="pointerup")return
    const [x,y]=pointerPoint(pane,event)
    const add=event.shiftKey||event.ctrlKey||event.metaKey
    if(!gesture.moved){
      const key=hitKey(pane,[x,y])
      if(key!==undefined){pane.cursor=pane.indices.get(key);commit([key],add,add)}
      else if(!add)commit([])
      return
    }
    const [startX,startY]=gesture.start
    const keys=pane.view.scene.hits.filter(hit=>hit&&isVisible(pane,hit.index)&&
      hit.pos[0]>=Math.min(x,startX)&&hit.pos[0]<=Math.max(x,startX)&&
      hit.pos[1]>=Math.min(y,startY)&&hit.pos[1]<=Math.max(y,startY))
      .map(hit=>pane.chart.keys[hit.index])
    if(keys.length)pane.cursor=pane.indices.get(keys.at(-1))
    commit(keys,add)
  }
  for(const pane of panes){
    pane.wrap.addEventListener("pointerdown",event=>{
      if(!pane.view||!result||pane.gesture||event.button!==0)return
      pane.gesture={id:event.pointerId,start:pointerPoint(pane,event),
        client:[event.clientX,event.clientY],canDrag:event.pointerType!=="touch"||brushMode,moved:false}
    },true)
    pane.wrap.addEventListener("pointermove",event=>{
      const gesture=pane.gesture
      if(!gesture?.canDrag||event.pointerId!==gesture.id||!pane.view)return
      const [clientX,clientY]=gesture.client
      if(!gesture.moved){
        if(Math.hypot(event.clientX-clientX,event.clientY-clientY)<6)return
        gesture.moved=true
        pane.wrap.setPointerCapture(event.pointerId)
        hover=undefined
        highlight()
      }
      const rect=pane.wrap.getBoundingClientRect()
      const x=Math.min(Math.max(event.clientX,rect.left),rect.right)
      const y=Math.min(Math.max(event.clientY,rect.top),rect.bottom)
      Object.assign(pane.box.style,{left:Math.min(x,clientX)-rect.left+"px",top:Math.min(y,clientY)-rect.top+"px",
        width:Math.abs(x-clientX)+"px",height:Math.abs(y-clientY)+"px"})
      pane.box.hidden=false
    },true)
    for(const event of ["pointerup","pointercancel","lostpointercapture","pointerleave"]){
      pane.wrap.addEventListener(event,e=>{
        if(event==="pointerleave"&&pane.gesture?.moved)return
        if(event==="lostpointercapture"&&e.target!==pane.wrap)return
        finishPointer(pane,e)
      },true)
    }
    pane.wrap.addEventListener("keydown",event=>{
      if(!pane.view||!result||event.ctrlKey||event.metaKey||event.altKey)return
      const {key}=event
      if(key==="Escape"){event.stopPropagation();return}
      if(!["ArrowLeft","ArrowRight","ArrowUp","ArrowDown","Home","End","Enter"," "].includes(key))return
      event.preventDefault()
      event.stopPropagation()
      const visible=pane.view.scene.hits.filter(hit=>hit&&isVisible(pane,hit.index))
      if(!visible.length)return
      const pos=visible.findIndex(hit=>hit.index===pane.cursor)
      if(key==="Enter"||key===" "){
        const hit=visible[pos<0?0:pos]
        pane.cursor=hit.index
        commit([pane.chart.keys[hit.index]],key===" "||event.shiftKey,key===" "||event.shiftKey)
      }else{
        const delta=key==="ArrowRight"||key==="ArrowDown"?1:-1
        const index=key==="Home"?0:key==="End"?visible.length-1:
          Math.min(visible.length-1,Math.max(0,pos+delta))
        showHover(pane,visible[index].index,true)
      }
    },true)
  }

  function install(key,inherited,requestedSpecimen){
    const privatePair=privateStudies.get(key)
    const next=privatePair??(key==="station_shift"?checkedPair(runtime,stations,true):demo)
    check(next,false,next.comparison)
    editor.open(next.evidence?next:null,key,inherited)
    study=key
    find("Study").value=key
    if(publicIris&&study==="compare"&&irisSpecimenIndex(requestedSpecimen)!=null)
      commit([requestedSpecimen],false,false,false)
    else updateIrisControl()
    onRoute?.(privatePair?"local":key,publicSpecimen())
  }
  function importComparison(packet){
    if(privateStudies.size>=16)throw Error("This tab has 16 private comparison files open.")
    if(!packet.comparison)packet={...packet,comparison:runtime.compare(packet.source,packet.spec)}
    function openPrivate(edits){
      const number=privateStudies.size+1,key="local-"+number
      privateStudies.set(key,packet)
      find("Study").add(new Option(packet.title+" · file "+number,key))
      install(key,edits)
      if(edits){
        find("Editor").open=true
        find("Preview").focus()
      }else find("Study").focus()
    }
    if(packet.evidence&&comparison.evidence&&!comparison.example){
      editor.review(packet,()=>openPrivate(),openPrivate)
    }else openPrivate()
  }
  function openRequested(key,packet,specimen){
    if(packet)importComparison(packet)
    else install(key,undefined,specimen)
  }
  find("Study").onchange=()=>{
    open(find("Study").value).catch(e=>{find("Study").value=study;error(e.message)})
  }
  switches.forEach(input=>input.onchange=()=>{
    if(comparison.evidence)return
    try{check({...comparison,spec:{...comparison.spec,shared:switches.map(control=>control.checked)}},true)}
    catch(e){
      switches.forEach((control,i)=>control.checked=comparison.spec.shared[i]===true)
      error(e.message)
    }
  })
  find("Brush").onclick=()=>{
    brushMode=!brushMode
    dialog.dataset.brush=String(brushMode)
    find("Brush").setAttribute("aria-pressed",String(brushMode))
  }
  find("Clear").onclick=()=>commit([])
  choices.onchange=()=>{hover=undefined;inspection=choices.value;highlight()}
  find("Export").onclick=()=>{
    if(!selected.size)return
    const data={format:"viz-lang.comparison-selection@1",title:comparison.title,provenance:comparison.provenance,shared:comparison.spec.shared,
      selected:[...selected].map(key=>({key,left:observation(panes[0],key),right:observation(panes[1],key)}))}
    download("comparison-selection.json",new Blob([JSON.stringify(data,null,2)],{type:"application/json"}))
  }
  find("File").onchange=async event=>{
    const [file]=event.target.files
    event.target.value=""
    if(!file)return
    const token=++request,opened=generation
    try{
      if(file.size>16*1024*1024)throw Error("Choose a comparison JSON file up to 16 MiB.")
      const next=JSON.parse(await file.text())
      if(token!==request||opened!==generation)return
      if(next?.format==="viz-project-comparison-1"){
        importComparison(checkedPair(runtime,next))
        return
      }
      if(!next||typeof next.title!=="string"||!next.title.trim()||next.title.length>120||
          typeof next.provenance!=="string"||!next.provenance.trim()||next.provenance.length>600||
          typeof next.source!=="string"||!next.spec||!Array.isArray(next.spec.shared))
        throw Error("Provide a comparison JSON with title, provenance, source and spec.shared.")
      const {title,provenance,source,spec}=next
      importComparison({title,provenance,source,spec})
    }catch(e){if(token===request&&opened===generation)error(e.message)}
  }
  function unavailable(reason){
    dispose()
    dialog.dataset.webgpuUnavailable="true"
    for(const pane of panes){
      if(!pane.root.querySelector("[data-webgpu-error]"))showWebGPUError(pane.root,reason)
      find(pane.label+"Renderer").textContent=""
    }
    find("Brush").disabled=true
    find("Instructions").hidden=true
  }
  function dispose(){
    for(const pane of panes){
      pane.view?.destroy()
      pane.view=undefined
      pane.gesture=undefined
      pane.box.hidden=true
    }
  }
  function close(){if(dialog.open)dialog.close()}
  find("Close").onclick=close
  dialog.addEventListener("close",()=>{
    if(dialog.open)return
    generation++
    pending=undefined
    editor.dismiss()
    dispose()
    onClose?.()
  })
  async function open(key="compare",input,specimen){
    const packet=input?checkedPair(runtime,input):undefined
    request++
    if(dialog.open&&dialog.getAttribute("aria-busy")!=="true"){
      openRequested(key,packet,specimen)
      return
    }
    pending={key,packet,specimen}
    if(dialog.open)return
    const opened=++generation
    dispose()
    delete dialog.dataset.webgpuUnavailable
    find("Brush").disabled=false
    find("Instructions").hidden=false
    brushMode=false
    dialog.dataset.brush="false"
    find("Brush").setAttribute("aria-pressed","false")
    arrange()
    dialog.showModal()
    dialog.setAttribute("aria-busy","true")
    find("File").disabled=true
    find("Iris").hidden=true
    error()
    for(const pane of panes)find(pane.label+"Renderer").textContent="Preparing checked view"
    palette=[...(typeof colors==="function"?colors():colors)]
    // Higher contrast on the paper background than the pale surface ramp.
    palette[1]="#14766f"
    palette[2]="#a35915"
    const settled=await Promise.allSettled(panes.map(pane=>viewFactory(pane.root,runtime,{
      renderer:"webgpu",colors:palette,
      scatterStyle:index=>isVisible(pane,index)?categoryColors.get(pane.chart.groups[index])??0:null,
      onPick:hit=>{if(!pane.gesture?.moved&&opened===generation)showHover(pane,hit?.index)},
      onError:failure=>{
        if(!dialog.open||opened!==generation)return
        if(failure.code==="E_WEBGPU")unavailable(failure.message)
        else error(failure.message)
      },
      onChange:({renderer})=>{
        if(opened!==generation)return
        const label=find(pane.label+"Renderer"),text="Reference layout · "+renderer+" draw"
        if(label.textContent!==text)label.textContent=text
      },
    })))
    if(!dialog.open||opened!==generation){
      for(const entry of settled)if(entry.status==="fulfilled")entry.value.destroy()
      return
    }
    try{
      for(const [i,entry] of settled.entries()){
        if(entry.status==="fulfilled")panes[i].view=entry.value
      }
      const failed=settled.find(entry=>entry.status==="rejected")
      if(failed&&failed.reason?.code!=="E_WEBGPU")throw failed.reason
      if(failed)unavailable(failed.reason.message)
      // A later route can arrive while the previous GPU frame completes.
      // Keep just the latest request, scoped to this opening of the dialog.
      while(pending&&dialog.open&&opened===generation){
        const next=pending
        pending=undefined
        openRequested(next.key,next.packet,next.specimen)
        await Promise.all(panes.map(pane=>pane.view?.ready()))
      }
    }catch(e){
      if(dialog.open&&opened===generation){
        if(e.code==="E_WEBGPU")unavailable(e.message)
        else{dispose();error(e.message)}
      }
    }
    finally{
      if(opened===generation){
        dialog.setAttribute("aria-busy","false")
        find("File").disabled=false
      }
    }
  }
  return {open,close}
}
