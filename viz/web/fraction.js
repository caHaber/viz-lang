// Match the checked equal-width bin on an inclusive f32 slice. The boundary
// need not be representable as i / n (including on the 28-bin ridge).
export function fractionSlice(index,bins){
  if(!Number.isInteger(index)||!Number.isInteger(bins)||bins<4||bins>128||index<0||index>=bins)
    throw RangeError("Expected a checked histogram bin")
  const value=new Float32Array(1),word=new Uint32Array(value.buffer)
  const first=target=>{
    let lo=0,hi=0x3f800000
    while(lo<hi){
      const mid=(lo+hi)>>>1
      word[0]=mid
      if(Math.fround(value[0]*bins)<target)lo=mid+1
      else hi=mid
    }
    return lo
  }
  word[0]=first(index)
  const start=value[0]
  word[0]=index+1===bins?0x3f800000:first(index+1)-1
  return [start,value[0]]
}

const selectedFraction={name:"brush_fraction",source:"use std::charts::brush_fraction;",label:"Selected fraction",outside:false}
const unselectedFraction={
  name:"brush_complement",label:"Unselected fraction",outside:true,
  source:`chart brush_complement(bin: f64, bins: f64, total: f64, selected: f64) {
    compute gpu;
    missing reject;
    title "Unselected fraction by bin";
    axes "Normalized histogram axis", "Unselected fraction";
    scatter((bin + 0.5) / bins, (total - selected) / total) when total > 0.0;
}`,
}

export function createFractionControls({changed=()=>{},replacementProducer=null}={}){
  const $=name=>document.getElementById("fraction-"+name)
  const toggle=$("toggle"),panel=$("panel"),plot=$("chart"),slider=$("bin")
  const standalone=location.protocol==="file:"||location.pathname.endsWith(".html")
  $("example").href=(standalone?"./viz-lang-Studio.html":"/studio")+"#std_brush_fraction"
  let runtime,chart,view,child,plan,canvas,generation=0,request=0,busy=false,pending=false,inspection=null
  let producer=replacementProducer,independentPeer=false,histogramBin=null
  let density,direction=null,movement=0,moving=false,sharedBin=null
  let variant=selectedFraction,staged=null,swapBusy=false,swapCanvas=null,swapAbort=null,lastSwap=null
  const replacementAvailable=()=>!!producer&&typeof runtime?.replaceHistogramChart==="function"
  const portAvailable=()=>replacementAvailable()&&typeof runtime.replaceLinkedChart==="function"&&
    !!chart?.resident?.projectionDensity&&(!!direction||!!density?.cell)
  const portOrientation=$("swap-orientation"),portIndex=$("swap-index")
  const sharedPeer=()=>!!direction&&!independentPeer
  const fixedIndex=()=>direction==="row"?1:0
  const slotName=()=>direction==="row"?"Column":"Row"
  const fixedName=()=>direction==="row"?"Row":"Column"
  const selector=cell=>({[direction]:cell[fixedIndex()]})
  const axisName=axis=>chart.axes["xyz".indexOf(axis)]||axis.toUpperCase()
  const half=()=>direction==="column"?[0,0,1,.5]:[0,0,.5,1]
  const bin=()=>slider.valueAsNumber
  const eligible=()=>!!chart?.resident?.distribution?.equalTailRecipe
  const stable=()=>!!child&&!busy&&!child.state().closed&&(!direction||!!density.cell)
  const number=new Intl.NumberFormat("en-US")
  // Each output keeps its own guard, marks and revision. Two density lines
  // share a sample index, while a histogram and a line have independent axes.
  const peerPlot=$("peer-chart"),peerPanel=$("peer"),pin=$("pin")
  const addLine=$("add-line")
  const peerLine=$("peer-line"),peerDirection=$("peer-direction")
  const peerSlider=$("peer-bin")
  const peerBin=()=>sharedPeer()?bin():peerSlider.valueAsNumber
  let peer=null,peerCanvas=null,peerInspection=null,peerOpening=false,peerMoving=false
  let peerReading=false,peerGeneration=0,peerMovement=0,peerRequest=0
  function clearPeerRead(){
    peerRequest++
    peerReading=false
    peerInspection=null
    $("peer-result").textContent=""
  }
  function closePeer(){
    peerGeneration++
    peerMovement++
    peerOpening=peerMoving=false
    clearPeerRead()
    peer?.destroy()
    peer=null
    if(peerCanvas){
      observer.unobserve(peerPlot)
      peerCanvas.remove()
      peerCanvas=null
    }
    peerPanel.hidden=true
    $("plots").classList.remove("has-peer")
    for(const button of [pin,addLine])button.setAttribute("aria-expanded","false")
    $("peer-error").textContent=""
  }
  function describePeer(){
    const row=peerDirection.value==="row"
    const i=peerLine.valueAsNumber
    const name=(row?"Row ":"Column ")+i
    $("peer-fixed").textContent=String(i)
    peerLine.setAttribute("aria-valuetext",name+" of 0–31")
    const axes=peer?.plan().projectionAxes??plan.projectionAxes
    const slot=(row?"Column ":"Row ")+peerBin()
    $("peer-axis").textContent=axisName(axes[row?0:1])+" · normalized"
    $("peer-label").textContent=name+" · "+axisName(axes[row?1:0])
    $("peer-index").textContent=slot+" of 0–31"
    peerSlider.setAttribute("aria-valuetext",slot+" of 0–31")
    $("peer-guide").style.left=(peerBin()+.5)/32*100+"%"
    $("peer-read").textContent="Read "+slot.toLowerCase()
  }
  function describePeerMode(){
    $("peer-selector").hidden=sharedPeer()
    $("peer-help").textContent=sharedPeer()?
      "Both guides follow the same index. Move this line independently. Reading one cell transfers 32 B.":
      "Choose the comparison cell independently. The panels may show different axes. Both use the same brush and slice. Reading one cell transfers 32 B."
  }
  function peerSelector(){
    return {[peerDirection.value]:peerLine.valueAsNumber}
  }
  async function pinLine(orientation,index,focus,sample=16){
    if(!stable()||(!direction&&!density.cell)||peer||peerOpening)return
    const token=++peerGeneration
    peerOpening=true
    peerDirection.value=orientation
    peerLine.value=String(index)
    peerSlider.value=String(sample)
    describePeerMode()
    peerPanel.hidden=false
    $("plots").classList.add("has-peer")
    const trigger=direction?pin:addLine
    trigger.setAttribute("aria-expanded","true")
    peerCanvas=document.createElement("canvas")
    peerCanvas.setAttribute("aria-hidden","true")
    peerPlot.append(peerCanvas)
    describePeer()
    sizeCanvas(peerCanvas,peerPlot)
    controls()
    try{
      if(!direction)await view.ready()
      if(token!==peerGeneration)return
      const handle=await runtime.attachHistogramChart(chart,{slot:"secondary",canvas:peerCanvas,line:peerSelector()})
      if(token!==peerGeneration){handle.destroy();return}
      peer=handle
      observer.observe(peerPlot)
      view.redraw()
      await view.ready()
      if(token!==peerGeneration)return
      peerOpening=false
      describePeer()
      controls()
      changed()
      if(focus)peerLine.focus()
    }catch(error){
      if(token!==peerGeneration)return
      closePeer()
      $("peer-error").textContent=error.message
      controls()
      changed()
    }
  }
  async function movePeer(){
    if(!peer||!stable())return
    const token=++peerMovement
    clearPeerRead()
    peerMoving=true
    describePeer()
    controls()
    try{
      await peer.setLine(peerSelector())
    }catch(error){
      if(token!==peerMovement)return
      closePeer()
      $("peer-error").textContent=error.message
      controls()
      changed()
    }finally{
      if(token===peerMovement){peerMoving=false;controls();changed()}
    }
  }
  peerLine.oninput=peerDirection.onchange=movePeer
  pin.onclick=()=>{if(direction&&stable())void pinLine(direction,density.cell[fixedIndex()],true)}
  addLine.onclick=()=>{
    if(!stable())return
    const cell=density.enableForLine()
    if(cell)void pinLine("row",cell[1],true,cell[0])
  }
  function choosePeer(){
    if(!stable()||sharedPeer()||!peer)return
    clearPeerRead()
    describePeer()
    controls()
    changed()
  }
  peerSlider.oninput=choosePeer
  $("peer-close").onclick=()=>{
    closePeer()
    controls()
    changed()
    const trigger=direction?pin:addLine
    trigger.focus()
  }
  $("peer-read").onclick=async()=>{
    if(!peer||peerReading||peerMoving||!stable())return
    const token=++peerRequest
    peerReading=true
    controls()
    $("peer-result").textContent="Reading comparison…"
    try{
      await view.ready()
      if(token!==peerRequest)return
      const read=await peer.inspect({bin:peerBin(),counts:true})
      if(token!==peerRequest)return
      peerInspection=read
      const i=peerLine.valueAsNumber
      const cell=peerDirection.value==="row"?[peerBin(),i]:[i,peerBin()]
      $("peer-result").textContent=read?shareText(read,"Cell ("+cell.join(", ")+")",true):""
    }catch(error){if(token===peerRequest)$("peer-result").textContent=error.message}
    finally{if(token===peerRequest){peerReading=false;controls();changed()}}
  }
  function shareText(read,label,cell,outside=false){
    const amount=outside?read.total-read.selected:read.selected
    const message=read.guard?"The device guard suppressed these marks.":
      read.total?number.format(amount)+" of "+number.format(read.total)+(outside?" unselected · ":" selected · ")+
        (read.marks[0][1]*100).toFixed(1)+"%":cell?"Empty cell":"Empty bin"
    return label+" · "+message+" · "+read.bytes+" B read"
  }
  function controls(){
    toggle.hidden=!eligible()
    toggle.disabled=!eligible()||busy
    toggle.setAttribute("aria-pressed",String(!panel.hidden))
    const disabled=!stable()
    for(const name of ["inspect","slice","half","reset","bin","direction","line"])$(name).disabled=disabled
    if(pending||moving)$("inspect").disabled=true
    if(direction)$("title").textContent=independentPeer?
      (variant.outside?"Unselected":"Selected")+" share along a density line":
      peer||peerOpening?"Compare selected shares":"Selected share by "+slotName().toLowerCase()
    pin.hidden=!direction||peerOpening||!!peer
    addLine.hidden=!!direction||!chart?.resident?.projectionDensity||peerOpening||!!peer
    pin.disabled=addLine.disabled=disabled||moving
    peerLine.disabled=peerDirection.disabled=disabled||peerOpening||!peer
    peerSlider.disabled=peerLine.disabled
    $("peer-read").disabled=peerLine.disabled||peerReading||peerMoving
    const port=portAvailable()
    $("swap").hidden=!child||(!replacementAvailable()||!!direction)&&!port
    $("swap-summary").textContent=port?"Replace the main chart":"Replace the histogram calculation"
    $("swap-stage").hidden=!!direction
    $("swap-port").hidden=!port
    $("swap-port-coordinates").hidden=!!direction
    $("swap-port-stage").textContent=direction?"Stage histogram":"Stage density line"
    $("swap-port-stage").disabled=disabled||swapBusy||moving||(!direction&&
      (!portIndex.validity.valid||!Number.isInteger(portIndex.valueAsNumber)))
    portOrientation.disabled=portIndex.disabled=swapBusy
    $("swap-stage").disabled=disabled||swapBusy
    $("swap-stage").textContent="Stage "+(variant.outside?"selected share":"unselected share")
    $("swap-apply").disabled=disabled||swapBusy||!staged
    $("swap-discard").disabled=swapBusy||!staged
  }
  function invalidate(clearComparison=true){
    request++
    if(clearComparison)clearPeerRead()
    pending=false
    inspection=null
    if($("result").textContent)$("result").textContent=""
    if(child)controls()
  }
  function sizeCanvas(canvas,plot){
    if(!canvas)return false
    const scale=Math.min(2,window.devicePixelRatio||1)
    const width=Math.max(128,Math.round(plot.clientWidth*scale))
    const height=Math.max(128,Math.round(plot.clientHeight*scale))
    if(canvas.width===width&&canvas.height===height)return false
    canvas.width=width
    canvas.height=height
    return true
  }
  const observer=new ResizeObserver(()=>{
    if(!child)return
    const mainResized=sizeCanvas(canvas,plot)
    sizeCanvas(swapCanvas,plot)
    if(sizeCanvas(peerCanvas,peerPlot)||mainResized){view.redraw();changed()}
  })
  function close(){
    generation++
    movement++
    moving=false
    swapAbort?.abort()
    swapAbort=null
    swapCanvas?.remove()
    swapCanvas=null
    staged=lastSwap=null
    swapBusy=false
    variant=selectedFraction
    independentPeer=false
    histogramBin=null
    portOrientation.value="row"
    portIndex.value="11"
    $("swap").open=false
    $("swap-status").textContent=""
    $("swap-preview").hidden=true
    $("swap-cost").textContent=""
    if(direction){
      density.comparing(false)
      view.setProjectionLine(null)
      direction=null
    }
    closePeer()
    observer.disconnect()
    child?.destroy()
    child=null
    plan=null
    canvas?.remove()
    canvas=null
    panel.hidden=$("live").hidden=true
    invalidate()
    controls()
  }
  function choose(value){
    if(!plan)return
    slider.value=String(value)
    // The range input already contains the new value for a keyboard or touch
    // edit. Remember the previous shared bin independently of the thumb.
    const binChanged=sharedBin!==bin()
    sharedBin=bin()
    const label=(direction?slotName():"Bin")+" "+bin()+" of 0–"+(plan.bins-1)
    $("index").textContent=label
    slider.setAttribute("aria-valuetext",label)
    if(peer&&sharedPeer())describePeer()
    $("guide").style.left=(bin()+.5)/plan.bins*100+"%"
    invalidate(sharedPeer()&&binChanged)
    changed()
  }
  function note(text){
    panel.hidden=false
    $("note").textContent=text
    controls()
  }
  function describeLine(cell){
    const fixed=cell[fixedIndex()]
    const [u,v]=plan.projectionAxes
    const along=axisName(direction==="row"?u:v)
    const across=axisName(direction==="row"?v:u)
    const extent="["+fixed/32+", "+(fixed+1)/32+(fixed===31?"]":")")
    $("direction").value=direction
    $("line").value=String(fixed)
    $("line").setAttribute("aria-label","Choose a density "+direction)
    $("line").setAttribute("aria-valuetext",fixedName()+" "+fixed+" of 0–31")
    $("fixed").textContent=String(fixed)
    $("axis").textContent=along+" · normalized"
    $("note").textContent=fixedName()+" "+fixed+" · "+across+" · normalized interval "+extent+"."
    $("half").textContent=direction==="column"?"Brush lower half":"Brush left half"
    slider.setAttribute("aria-label","Choose a density "+slotName().toLowerCase())
    view.setProjectionLine(direction)
    choose(cell[1-fixedIndex()])
  }
  // Changing the fixed coordinate moves just the companion. Changing its
  // inspected slot only updates the crosshair on the annotation canvas.
  async function followCell(cell){
    if(!child)return
    if(!direction){controls();return}
    if(!cell){invalidate();return}
    const token=++movement
    const fixed=cell[fixedIndex()]
    const needsMove=moving||child.state().densityLine[direction]!==fixed
    moving=needsMove
    describeLine(cell)
    if(!needsMove)return
    try{
      await child.setLine(selector(cell))
    }catch(error){
      if(token===movement){close();note(error.message)}
    }finally{
      if(token===movement){moving=false;controls();changed()}
    }
  }
  function select(index,slot){
    if(!stable())return
    if(!direction){choose(slot);return}
    const cell=density.cell
    cell[index]=slot
    density.select(cell)
    void followCell(cell)
  }
  function describeHistogram(){
    $("title").textContent=plan.title
    $("axis").textContent=axisName(plan.axis)+" · normalized"
    $("note").textContent=axisName(plan.axis)+" · "+plan.bins+" bins · "+
      (variant.outside?"Dots show the fraction excluded by the brush or slice.":"Dots show the share of each bin inside the brush and slice.")
  }
  function portLabel(line){
    if(!line)return "Histogram"
    const [axis,index]=Object.entries(line)[0]
    return "Density "+axis+" "+index
  }
  async function stageReplacement(crossPort=false){
    if(!stable()||swapBusy||moving||
      (crossPort?!portAvailable():!replacementAvailable()||!!direction))return
    const token=generation
    const candidate=crossPort?variant:variant.outside?selectedFraction:unselectedFraction
    const line=crossPort&&!direction?{[portOrientation.value]:portIndex.valueAsNumber}:undefined
    if(line&&(!portIndex.validity.valid||!Number.isInteger(portIndex.valueAsNumber)))return
    const label=crossPort?portLabel(line)+" · "+candidate.label.toLowerCase():candidate.label
    staged=null
    swapBusy=true
    $("swap-preview").hidden=true
    $("swap-status").textContent="Checking the proposed "+(line?"density line":"histogram")+"…"
    controls()
    try{
      await view.ready()
      if(token!==generation)return
      const expected=child.state().revision
      if(!expected)throw Error("Draw the current chart before staging a replacement.")
      const {source,name,rows,counted}=producer
      const planned=runtime.compiler.histogramChart(source,name,rows,{
        counted,source:candidate.source,name:candidate.name,...(line?{port:"density-line"}:{})
      })
      const closure=runtime.compiler.closure(candidate.source,candidate.name)
      if(planned.definition!==closure.id)throw Error("The checked replacement source differs from the plan.")
      staged={candidate,expected,id:planned.id,definition:planned.definition,source:closure.source,crossPort,line,label}
      $("swap-revision").textContent=(direction?"Density revision "+expected.density+" · selector "+expected.line:
        "Histogram revision "+expected.histogram)+" · attachment "+expected.attachment
      $("swap-source").textContent=closure.source
      $("swap-preview").hidden=false
      $("swap-status").textContent=label+" staged. Apply uses the exact rendered revision shown below."
    }catch(error){if(token===generation)$("swap-status").textContent=error.message}
    finally{if(token===generation){swapBusy=false;controls()}}
  }
  function presentPrimary(initial){
    $("line-controls").hidden=!direction
    slider.max=String(plan.bins-1)
    $("inspect").textContent=direction?"Read share":"Inspect bin"
    $("slice").textContent=direction?"Brush this cell":"Slice this bin"
    $("reset").textContent=direction?"Brush all":"Clear slice"
    $("cost").textContent=number.format(plan.storageBytes)+" B of additional storage and 176 B of display settings. "+
      (direction?"The density map is shared. Moving the line writes only 4 B to its selector. ":"")+
      "Three GPU compute passes per update. No automatic readback. "+$("inspect").textContent+" reads 32 B."
    $("help").textContent=direction?
      "Each dot shows the "+(variant.outside?"unselected":"selected")+" share of that cell. Empty cells have no dot. Tap the plot or use the sliders to focus a cell on the map.":
      "Tap the plot or use the slider. An empty bin has no dot. Inspect bin reads its counts from the GPU."
    if(direction)describeLine(density.cell)
    else{
      describeHistogram()
      $("half").textContent="Brush left half"
      slider.setAttribute("aria-label","Choose a histogram bin")
      choose(Math.min(plan.bins-1,initial??Math.floor(plan.bins/2)))
    }
  }
  function applyPort(line){
    if(!direction)histogramBin=bin()
    if(peer&&sharedPeer())peerSlider.value=String(peerBin())
    direction=line?Object.keys(line)[0]:null
    independentPeer=true
    density.comparing(!!direction)
    if(direction){
      const cell=density.cell
      cell[fixedIndex()]=line[direction]
      density.select(cell)
    }else view.setProjectionLine(null)
    if(peer){describePeerMode();describePeer()}
    presentPrimary(histogramBin)
  }
  async function applyReplacement(){
    if(!staged||!stable()||swapBusy||moving||(!staged.crossPort&&direction))return
    const token=generation
    const {candidate,expected,id,definition,source,crossPort,line,label}=staged
    const before=plan.id
    const returnFocus=document.activeElement===$("swap-apply")
    const target=document.createElement("canvas")
    target.className="fraction-swap-candidate"
    target.setAttribute("aria-hidden","true")
    plot.append(target)
    sizeCanvas(target,plot)
    swapCanvas=target
    const controller=new AbortController()
    swapAbort=controller
    swapBusy=true
    $("swap-cost").textContent=""
    $("swap-status").textContent="Submitting the checked replacement. The current chart stays live until the GPU finishes."
    controls()
    try{
      const replace=crossPort?runtime.replaceLinkedChart:runtime.replaceHistogramChart
      const next=await replace(chart,{
        canvas:target,source:candidate.source,name:candidate.name,expected,expectedId:id,line,signal:controller.signal,
      })
      if(token!==generation){next.destroy();return}
      canvas.remove()
      target.classList.remove("fraction-swap-candidate")
      canvas=target
      child=next
      variant=candidate
      plan=child.plan()
      $("source").textContent=source
      if(crossPort)applyPort(line)
      else describeHistogram()
      invalidate(false)
      const activity=next.state()
      const receipt=next.replacement()
      const {work}=receipt
      const chartIds=crossPort?{fromChart:before,toChart:plan.id}:{before,after:plan.id}
      lastSwap={...receipt,...chartIds,definition,expected,revision:activity.revision}
      $("swap-status").textContent=label+" is live. The brush and slice are preserved."+
        (peer?(crossPort?" The comparison line is unchanged.":" The density line is unchanged."):"")
      $("swap-cost").textContent=work.submissions+" child submission · "+work.computePasses+" compute passes · "+
        work.draws+" draw · "+work.settingsUploadBytes+" B settings upload · "+
        (crossPort?work.selectorUploadBytes+" B selector upload · "+work.completedSubmissions+" queue completion · ":"")+
        work.automaticReadbackBytes+" B automatic readback"
    }catch(error){
      target.remove()
      if(token!==generation)return
      lastSwap={status:"rejected",...error.replacement,...(crossPort?{fromChart:before}:{before}),proposed:id,definition,expected,
        code:error.code??null,message:error.message}
      $("swap-status").textContent=error.code==="E_STALE"?
        (crossPort?"The chart or its source changed after staging.":"The histogram changed after staging.")+
          " The current chart is still live. Stage again to use its latest revision.":
        "Replacement rejected. "+error.message
      if(error.replacement){
        const {work}=error.replacement
        $("swap-cost").textContent=work.submissions+" discarded child submission · "+work.computePasses+
          " compute passes · "+work.settingsUploadBytes+" B settings upload · "+
          (crossPort?work.selectorUploadBytes+" B selector upload · ":"")+"0 B automatic readback"
      }
    }finally{
      if(token===generation){
        staged=null
        swapAbort=null
        swapCanvas=null
        swapBusy=false
        $("swap-preview").hidden=true
        controls()
        if(returnFocus&&(document.activeElement===document.body||document.activeElement===$("swap-apply")))
          $(crossPort?"swap-port-stage":"swap-stage").focus({preventScroll:true})
        changed()
      }
    }
  }
  $("swap-stage").onclick=()=>void stageReplacement()
  $("swap-port-stage").onclick=()=>void stageReplacement(true)
  const updatePortSelector=()=>{
    if(staged?.crossPort){
      staged=null
      $("swap-preview").hidden=true
      $("swap-status").textContent="The proposed selector changed. Stage it again before applying."
    }
    controls()
  }
  portOrientation.onchange=portIndex.oninput=updatePortSelector
  $("swap-apply").onclick=()=>void applyReplacement()
  $("swap-discard").onclick=()=>{
    if(!staged||swapBusy)return
    const crossPort=staged.crossPort
    staged=null
    $("swap-preview").hidden=true
    $("swap-status").textContent="Staged replacement discarded."
    controls()
    $(crossPort?"swap-port-stage":"swap-stage").focus({preventScroll:true})
  }
  async function open(initial=null,line=null,replayBrush=initial!==null){
    if(!eligible()||busy||!panel.hidden)return
    const token=++generation
    direction=line
    if(direction)density.comparing(true)
    $("line-controls").hidden=!direction
    $("title").textContent=direction?"Selected share by cell":"Selected fraction by bin"
    note("Checking the linked chart…")
    $("live").hidden=false
    canvas=document.createElement("canvas")
    canvas.setAttribute("aria-hidden","true")
    plot.append(canvas)
    sizeCanvas(canvas,plot)
    try{
      if(direction)await view.ready()
      if(token!==generation)return
      if(direction&&!density.cell){close();return}
      const handle=await runtime.attachHistogramChart(chart,{canvas,line:direction?selector(density.cell):undefined})
      if(token!==generation){handle.destroy();return}
      child=handle
      plan=handle.plan()
      const source=runtime.compiler.closure("use std::charts::brush_fraction;","brush_fraction")
      if(source.id!==plan.definition)throw Error("Histogram chart definition changed")
      $("source").textContent=source.source
      if(direction&&!density.cell){close();return}
      presentPrimary(initial)
      observer.observe(plot)
      if(replayBrush)view.brush(half())
      else view.redraw()
      await view.ready()
      if(token!==generation)return
      if(direction)await followCell(density.cell)
      controls()
      changed()
      if(!replayBrush)panel.scrollIntoView({block:"nearest"})
    }catch(error){
      if(token!==generation)return
      close()
      note(error.message)
    }
  }
  function attach(nextRuntime,nextView,nextChart,disabled=false,nextProducer=replacementProducer){
    if(chart!==nextChart||view!==nextView){
      close()
      chart=nextChart
      runtime=nextRuntime
      view=nextView
    }
    producer=nextProducer
    busy=disabled
    controls()
  }
  async function openFromURL(){
    const query=new URLSearchParams(location.search)
    const [raw,...bins]=query.getAll("fraction")
    const [line,...lines]=query.getAll("line")
    if(line!==undefined){
      const [value,...cells]=query.getAll("density")
      if(lines.length||cells.length||raw!==undefined||!["row","column","histogram"].includes(line)||
         !/^\d{1,2},\d{1,2}$/.test(value)||!value.split(",").every(n=>Number(n)<32))return
      const mixed=line==="histogram"
      const [comparison,...extras]=query.getAll("compareLine")
      if(extras.length||(mixed&&comparison===undefined)||
         (comparison!==undefined&&!/^(row|column),([0-9]|[12][0-9]|3[01])$/.test(comparison)))return
      if(!eligible()){
        note(mixed?"The histogram and density line require WebGPU.":"Density lines require WebGPU.")
        return
      }
      if(density.cell){
        const base=chart
        const sample=density.cell
        const [orientation,index]=comparison?.split(",")??[]
        const peerSample=sample[orientation==="row"?0:1]
        if(mixed)await open(peerSample)
        else await open(sample[line==="row"?0:1],line)
        if(comparison&&chart===base&&density.cell){
          await pinLine(orientation,Number(index),false,peerSample)
        }
      }
      return
    }
    if(bins.length||!raw||!/^\d{1,3}$/.test(raw))return
    if(!eligible()){
      note("This chart requires WebGPU.")
      return
    }
    if(Number(raw)>=chart.resident.links.bins)return
    return open(Number(raw))
  }
  toggle.onclick=()=>{if(panel.hidden)void open();else{close();changed()}}
  $("close").onclick=()=>{close();changed();if(!toggle.hidden)toggle.focus()}
  slider.oninput=()=>select(1-fixedIndex(),bin())
  $("line").oninput=()=>select(fixedIndex(),$("line").valueAsNumber)
  $("direction").onchange=()=>{
    if(!stable()||!direction)return
    direction=$("direction").value
    void followCell(density.cell)
  }
  plot.onclick=peerPlot.onclick=event=>{
    if(!stable())return
    const bounds=event.currentTarget.getBoundingClientRect()
    const x=(event.clientX-bounds.left-72)/(bounds.width-90)
    if(x<0||x>1)return
    if(event.currentTarget===peerPlot&&!sharedPeer()){
      peerSlider.value=String(Math.min(31,Math.floor(x*32)))
      choosePeer()
      peerSlider.focus({preventScroll:true})
      return
    }
    select(1-fixedIndex(),Math.min(plan.bins-1,Math.floor(x*plan.bins)))
    slider.focus({preventScroll:true})
  }
  $("reset").onclick=()=>{
    if(!stable())return
    if(direction)view.brush([0,0,1,1])
    else view.slice([0,1])
  }
  $("half").onclick=()=>{if(stable())view.brush(half())}
  $("slice").onclick=()=>{
    if(!stable())return
    if(direction)view.brushProjectionCell(...density.cell)
    else view.slice(fractionSlice(bin(),plan.bins))
  }
  $("inspect").onclick=async()=>{
    if(pending||moving||!stable())return
    const token=++request
    pending=true
    controls()
    $("result").textContent=direction?"Reading this cell…":"Reading this bin…"
    try{
      await view.ready()
      if(token!==request)return
      const read=await child.inspect({bin:bin(),counts:true})
      if(token!==request)return
      inspection=read
      if(!read){$("result").textContent="";return}
      const label=direction?"Cell ("+density.cell.join(", ")+")":"Bin "+bin()
      $("result").textContent=shareText(read,label,!!direction,variant.outside)
    }catch(error){if(token===request)$("result").textContent=error.message}
    finally{
      if(token===request){pending=false;controls();changed()}
    }
  }
  function receipt(handle,plan,lastRead){
    const activity=handle.state()
    const current=lastRead&&activity.revision&&Object.keys(activity.revision)
      .every(key=>activity.revision[key]===lastRead.revision[key])
    return {plan,activity,inspection:current?lastRead:null}
  }
  return {attach,openFromURL,invalidate,followCell,
    connectDensity(control){density=control},
    endLine(){
      if(direction)close()
      else if(peer||peerOpening){closePeer();controls()}
      else return
      changed()
    },
    showLine(){
      if(direction){close();changed();return}
      if(!panel.hidden)close()
      return open(null,"row")
    },
    get report(){
      if(!child)return null
      const report=receipt(child,plan,inspection)
      if(peer)report.peer=receipt(peer,peer.plan(),peerInspection)
      if(lastSwap)report.replacement=structuredClone(lastSwap)
      return report
    }}
}
