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

export function createFractionControls({changed=()=>{}}={}){
  const $=name=>document.getElementById("fraction-"+name)
  const toggle=$("toggle"),panel=$("panel"),plot=$("chart"),slider=$("bin")
  const standalone=location.protocol==="file:"||location.pathname.endsWith(".html")
  $("example").href=(standalone?"./viz-lang-Studio.html":"/studio")+"#std_brush_fraction"
  let runtime,chart,view,child,plan,canvas,generation=0,request=0,busy=false,pending=false,inspection=null
  let density,direction=null,movement=0,moving=false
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
  function controls(){
    toggle.hidden=!eligible()
    toggle.disabled=!eligible()||busy
    toggle.setAttribute("aria-pressed",String(!panel.hidden))
    const disabled=!stable()
    for(const name of ["inspect","slice","half","reset","bin","direction","line"])$(name).disabled=disabled
    if(pending||moving)$("inspect").disabled=true
  }
  function invalidate(){
    request++
    pending=false
    inspection=null
    if($("result").textContent)$("result").textContent=""
    if(child)controls()
  }
  function resize(){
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
    if(child&&resize()){view.redraw();changed()}
  })
  function close(){
    generation++
    movement++
    moving=false
    if(direction){
      density.comparing(false)
      view.setProjectionLine(null)
      direction=null
    }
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
    const label=(direction?slotName():"Bin")+" "+bin()+" of 0–"+(plan.bins-1)
    $("index").textContent=label
    slider.setAttribute("aria-valuetext",label)
    $("guide").style.left=(bin()+.5)/plan.bins*100+"%"
    invalidate()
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
    $("title").textContent="Selected share by "+slotName().toLowerCase()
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
    if(!direction||!child)return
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
  async function open(initial=null,line=null){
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
    resize()
    try{
      if(direction)await view.ready()
      if(token!==generation)return
      if(direction&&!density.cell){close();return}
      const handle=await runtime.attachHistogramChart(chart,{canvas,line:direction?selector(density.cell):undefined})
      if(token!==generation){handle.destroy();return}
      child=handle
      plan=handle.plan()
      slider.max=String(plan.bins-1)
      const source=runtime.compiler.closure("use std::charts::brush_fraction;","brush_fraction")
      if(source.id!==plan.definition)throw Error("Histogram chart definition changed")
      $("source").textContent=source.source
      $("inspect").textContent=direction?"Read share":"Inspect bin"
      $("slice").textContent=direction?"Brush this cell":"Slice this bin"
      $("reset").textContent=direction?"Brush all":"Clear slice"
      $("cost").textContent=number.format(plan.storageBytes)+" B of additional storage and 176 B of display settings. "+
        (direction?"The density map is shared. Moving the line writes only 4 B to its selector. ":"")+
        "Three GPU compute passes per update. No automatic readback. "+$("inspect").textContent+" reads 32 B."
      $("help").textContent=direction?
        "Each dot shows the share of that cell inside the brush and histogram slice. Empty cells have no dot. Tap the plot or use the sliders to focus a cell on the map.":
        "Tap the plot or use the slider. An empty bin has no dot. Only Inspect bin reads a result from the GPU."
      if(direction){
        if(!density.cell){close();return}
        describeLine(density.cell)
      }else{
        $("title").textContent=plan.title
        $("axis").textContent=plan.axes[0]
        $("half").textContent="Brush left half"
        slider.setAttribute("aria-label","Choose a histogram bin")
        $("note").textContent=axisName(plan.axis)+" · "+plan.bins+" bins"+
          " · Dots show the share of each bin inside the brush and slice."
        choose(initial??Math.floor(plan.bins/2))
      }
      observer.observe(plot)
      if(initial!==null)view.brush(half())
      else view.redraw()
      await view.ready()
      if(token!==generation)return
      if(direction)await followCell(density.cell)
      controls()
      changed()
      if(initial===null)panel.scrollIntoView({block:"nearest"})
    }catch(error){
      if(token!==generation)return
      close()
      note(error.message)
    }
  }
  function attach(nextRuntime,nextView,nextChart,disabled=false){
    if(chart!==nextChart||view!==nextView){
      close()
      chart=nextChart
      runtime=nextRuntime
      view=nextView
    }
    busy=disabled
    controls()
  }
  function openFromURL(){
    const query=new URLSearchParams(location.search)
    const [raw,...bins]=query.getAll("fraction")
    const [line,...lines]=query.getAll("line")
    if(line!==undefined){
      const [value,...cells]=query.getAll("density")
      if(lines.length||cells.length||raw!==undefined||!["row","column"].includes(line)||
         !/^\d{1,2},\d{1,2}$/.test(value)||!value.split(",").every(n=>Number(n)<32))return
      if(!eligible()){
        note("Live density lines need WebGPU. Open the fixed ridge histogram on Canvas to compare selected shares.")
        return
      }
      if(density.cell)return open(density.cell[line==="row"?0:1],line)
      return
    }
    if(bins.length||!raw||!/^\d{1,3}$/.test(raw))return
    if(!eligible()){
      note("This live chart needs WebGPU. The ridge reference uses a fixed half-plane brush and works on Canvas.")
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
  plot.onclick=event=>{
    if(!stable())return
    const bounds=plot.getBoundingClientRect()
    const x=(event.clientX-bounds.left-72)/(bounds.width-90)
    if(x<0||x>1)return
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
      const message=read.guard?"The device guard suppressed these marks.":
        read.total?number.format(read.selected)+" of "+number.format(read.total)+" selected · "+
          (read.marks[0][1]*100).toFixed(1)+"%":direction?"Empty cell":"Empty bin"
      const label=direction?"Cell ("+density.cell.join(", ")+")":"Bin "+bin()
      $("result").textContent=label+" · "+message+" · "+read.bytes+" B read"
    }catch(error){if(token===request)$("result").textContent=error.message}
    finally{
      if(token===request){pending=false;controls();changed()}
    }
  }
  return {attach,openFromURL,invalidate,followCell,
    connectDensity(control){density=control},
    endLine(){if(direction){close();changed()}},
    showLine(){
      if(direction){close();changed();return}
      if(!panel.hidden)close()
      return open(null,"row")
    },
    get report(){
    if(!child)return null
    const activity=child.state()
    const current=inspection&&activity.revision&&Object.keys(activity.revision)
      .every(key=>activity.revision[key]===inspection.revision[key])
    return {plan,activity,inspection:current?inspection:null}
  }}
}
