import {palettes} from "./palettes.js"

export function makeReferenceRows(name){
  if(name==="scatter"){
    let x=.01,y=.01
    return {recipe:"First 2,048 deterministic iterations of the attractor.",
      rows:Array.from({length:2048},()=>{
        const next=Math.sin(1.641*y)-Math.cos(1.902*x)
        y=Math.sin(.316*x)-Math.cos(1.525*y)
        x=next
        return [x,y]
      })}
  }
  if(name==="braid"){
    return {recipe:"Sixteen strands with 128 parameter steps per strand.",
      rows:Array.from({length:2048},(_,i)=>{
        const strand=Math.floor(i/128),step=i%128
        const phase=(strand%8+(strand/16-.5)*.55)/8
        const radius=.13+.21*(strand/16)**1.5
        return [(step+(strand*.61803398875)%1)/128,phase,radius]
      })}
  }
  if(name==="spiral"){
    let state=2447
    const random=()=>((state=(Math.imul(state,1664525)+1013904223)>>>0)/4294967296)
    return {recipe:"2,048 deterministic disk parameters with seed 2447.",
      rows:Array.from({length:2048},(_,i)=>[random()**.8,(i%4)/4,random()+random()+random()-1.5,random()+random()-1])}
  }
  if(name==="surface"||name==="interference"){
    return {recipe:name==="surface"?"A 33 × 33 grid samples the synthetic ring ridge."
      :"A 33 × 33 grid on [−1.5, 1.5] samples the checked wave field.",
    rows:Array.from({length:33*33},(_,i)=>{
      const x=(i%33)/16-1,y=Math.floor(i/33)/16-1
      if(name==="interference")return [1.5*x,1.5*y]
      const a=x+.26*Math.sin(3*y)+.08*Math.cos(7*y),r=Math.hypot(a,y)
      const rim=.73*Math.exp(-((r-.52)**2)*55)
      const slope=.21*Math.exp(-1.8*r*r)*Math.cos(12*x-5*y)
      const river=.15*Math.exp(-((x-.23*Math.cos(5*y))**2)*200)
      const detail=.055*Math.sin(24*y+15*x)*Math.cos(12*x-9*y)+.019*Math.cos(51*x+37*y)
      return [x*4,y*4,(rim+slope-river+detail)*850]
    })}
  }
  throw Error("No reduced reference recipe for "+name)
}

export function referenceLinkData(chart,links,bin){
  const axes=[...links.projection,links.histogram].map(axis=>"xyz".indexOf(axis))
  const rows=chart.series[0].points
  const limits=axes.map(axis=>{
    const coordinate=rows.flatMap(point=>point?[point[axis]]:[])
    return [Math.min(...coordinate),Math.max(...coordinate)]
  })
  const totals=Array(links.bins).fill(0)
  const points=rows.flatMap((point,index)=>{
    if(!point)return []
    const [x,y,z]=axes.map((axis,i)=>{
      const [lo,hi]=limits[i]
      if(hi<=lo)return .5
      const width=hi-lo
      const scale=Math.max(Math.abs(lo),Math.abs(hi))
      const fraction=Number.isFinite(width)?(point[axis]-lo)/width
        :(point[axis]/scale-lo/scale)/(hi/scale-lo/scale)
      return Math.max(0,Math.min(1,fraction))
    })
    const value=bin(z,links.bins)
    if(!Number.isFinite(value))throw Error("The checked bin helper returned a non-finite index.")
    const bucket=Math.trunc(Math.max(0,Math.min(links.bins-1,value)))
    totals[bucket]++
    return [{index,x,y,z,bucket}]
  })
  return {limits,totals,points,labels:axes.map(axis=>chart.axes[axis]||"XYZ"[axis])}
}

export function referenceLinkSelection(data,selection,brush,slice){
  const bins=Array(data.totals.length).fill(0)
  const indices=[]
  for(const {index,x,y,z,bucket} of data.points){
    if(selection(x,y,z,...brush,...slice)){
      bins[bucket]++
      indices.push(index)
    }
  }
  return {bins,indices}
}

export function referenceDistribution(totals,selected,cumulative){
  if(!cumulative)return {totals,selected,scale:Math.max(1,...totals)}
  let all=0,brushed=0
  const allPrefix=[],brushedPrefix=[]
  for(const [i,count] of totals.entries()){
    allPrefix.push(all+=count)
    brushedPrefix.push(brushed+=selected[i])
  }
  return {totals:allPrefix,selected:brushedPrefix,scale:Math.max(1,all)}
}

const decileSource="use std::links::linked_decile_rank;"
const stockBinSource="use std::links::linked_bin;"

export function referenceEqualTail(counts,rank){
  let count=0
  const prefix=counts.map(bin=>count+=bin)
  if(count===0)return {count,bins:null}
  const bins=[1n,5n,9n].map(numerator=>{
    const wanted=Number(rank(BigInt(count),numerator))
    const bin=prefix.findIndex(total=>total>=wanted)
    if(!Number.isInteger(wanted)||wanted<1||bin<0)throw Error("The checked marker returned an invalid rank.")
    return bin+1
  })
  return {count,bins}
}

function paintEqualTail(ctx,box,step,populations,palette){
  ctx.save()
  for(const [i,{bins}] of populations.entries()){
    if(!bins)continue
    const [low,middle,high]=bins.map(bin=>box.x+(bin-.5)*step)
    const y=box.y+6+i*11
    ctx.strokeStyle=palette[i===0?4:3]
    ctx.lineWidth=2
    ctx.setLineDash(i===0?[4,3]:[])
    ctx.beginPath()
    ctx.moveTo(low,y)
    ctx.lineTo(high,y)
    ctx.stroke()
    ctx.setLineDash([])
    for(const x of [low,middle,high]){
      ctx.beginPath()
      ctx.moveTo(x,y-3)
      ctx.lineTo(x,y+3)
      ctx.stroke()
    }
  }
  ctx.restore()
}

export function createReferenceSample({runtime,viewFactory,colors,onClose}){
  const dialog=document.getElementById("referenceDialog")
  const find=id=>dialog.querySelector("#reference"+id)
  const projection=find("Projection"),histogram=find("Histogram")
  const mode=find("DistributionMode"),details=find("DistributionDetails")
  const markerButton=find("EqualTail"),markerReport=find("MarkerReport")
  const fraction=new Intl.NumberFormat("en-US",{style:"percent",maximumFractionDigits:2})
  const pct=value=>Math.round(value*100)+"%"
  const format=value=>value.toLocaleString("en-US",{maximumSignificantDigits:6})
  const span=(a,b)=>pct(a)+"–"+pct(b)
  const limit=(value,lo=0,hi=1)=>Math.max(lo,Math.min(hi,value))
  const bounds=canvas=>{
    const {width,height}=canvas.getBoundingClientRect()
    return {width,height,x:12,y:12,w:Math.max(1,width-24),h:Math.max(1,height-24)}
  }
  let view,linkData,selection,brush=[0,0,1,1],slice=[0,1],token=0,redraw
  let observer,gesture,palette,distribution,announceAfterPaint=false
  let rank,showMarkers=false

  function panel(canvas){
    const box=bounds(canvas)
    const ratio=Math.min(devicePixelRatio||1,2)
    const w=Math.max(1,Math.round(box.width*ratio)),h=Math.max(1,Math.round(box.height*ratio))
    if(canvas.width!==w)canvas.width=w
    if(canvas.height!==h)canvas.height=h
    const ctx=canvas.getContext("2d")
    ctx.setTransform(ratio,0,0,ratio,0,0)
    ctx.clearRect(0,0,box.width,box.height)
    ctx.strokeStyle=palette[5]
    ctx.strokeRect(box.x,box.y,box.w,box.h)
    for(let i=1;i<4;i++){
      ctx.beginPath()
      ctx.moveTo(box.x+i*box.w/4,box.y)
      ctx.lineTo(box.x+i*box.w/4,box.y+box.h)
      ctx.moveTo(box.x,box.y+i*box.h/4)
      ctx.lineTo(box.x+box.w,box.y+i*box.h/4)
      ctx.stroke()
    }
    return {box,ctx}
  }
  function paint(){
    redraw=undefined
    if(!linkData||!selection||!view)return
    const start=performance.now()
    const result=referenceLinkSelection(linkData,selection,brush,slice)
    const filterMs=performance.now()-start
    const active=new Set(result.indices)
    const cumulative=mode.value==="cumulative"
    distribution=referenceDistribution(linkData.totals,result.bins,cumulative)
    const markers=showMarkers?[referenceEqualTail(linkData.totals,rank),referenceEqualTail(result.bins,rank)]:null
    {
      const {box,ctx}=panel(projection)
      ctx.fillStyle=palette[3]
      ctx.globalAlpha=.13
      ctx.fillRect(box.x+brush[0]*box.w,box.y+(1-brush[3])*box.h,
        (brush[2]-brush[0])*box.w,(brush[3]-brush[1])*box.h)
      for(const point of linkData.points){
        ctx.globalAlpha=active.has(point.index)?.8:.22
        ctx.fillStyle=active.has(point.index)?palette[0]:palette[7]
        ctx.fillRect(box.x+point.x*box.w-1,box.y+(1-point.y)*box.h-1,2,2)
      }
      ctx.globalAlpha=1
      ctx.strokeStyle=palette[3]
      ctx.strokeRect(box.x+brush[0]*box.w,box.y+(1-brush[3])*box.h,
        (brush[2]-brush[0])*box.w,(brush[3]-brush[1])*box.h)
    }
    {
      const {box,ctx}=panel(histogram)
      const {totals,selected,scale}=distribution
      const step=box.w/totals.length
      const baseline=box.y+box.h
      ctx.globalAlpha=.13
      ctx.fillStyle=palette[3]
      ctx.fillRect(box.x+slice[0]*box.w,box.y,(slice[1]-slice[0])*box.w,box.h)
      ctx.globalAlpha=1
      for(const [i,total] of totals.entries()){
        const all=total*box.h/scale,brushed=selected[i]*box.h/scale
        ctx.fillStyle=palette[5]
        ctx.fillRect(box.x+i*step,baseline-all,Math.max(1,step-1),all)
        ctx.fillStyle=palette[0]
        ctx.fillRect(box.x+i*step,baseline-brushed,Math.max(1,step-1),brushed)
      }
      ctx.strokeStyle=palette[3]
      ctx.strokeRect(box.x+slice[0]*box.w,box.y,(slice[1]-slice[0])*box.w,box.h)
      if(markers)paintEqualTail(ctx,box,step,markers,palette)
    }
    view.emphasize(active.size===linkData.points.length?[]:result.indices)
    const message=format(active.size)+" / "+format(linkData.points.length)+" sampled points selected"
    find("Count").textContent=message
    const end=linkData.points.length?active.size/linkData.points.length:0
    const endpoint=cumulative?"Endpoint · "+fraction.format(end)+" brushed":""
    find("DistributionEndpoint").textContent=endpoint
    find("DistributionEndpoint").hidden=!cumulative
    find("DistributionScale").textContent=cumulative?"Both series use the full sample as their scale.":"Both series use the tallest bin as their scale."
    if(announceAfterPaint)find("Announcement").textContent=(cumulative?"Cumulative. ":"Histogram. ")+message+(endpoint?". "+endpoint:"")
    updateCountTable()
    updateMarkers(markers)
    announceAfterPaint=false
    const [horizontal,vertical,hist]=linkData.labels
    find("ProjectionRange").textContent=horizontal+" "+span(brush[0],brush[2])+" · "+vertical+" "+span(brush[1],brush[3])
    const [lo,hi]=linkData.limits[2]
    find("HistogramTitle").textContent=hist+(cumulative?" cumulative slice":" histogram slice")
    find("HistogramRange").textContent=hist+" "+format((1-slice[0])*lo+slice[0]*hi)+
      "–"+format((1-slice[1])*lo+slice[1]*hi)+" · "+linkData.totals.length+" bins"
    find("BrushTime").textContent="Latest Wasm selection and count: "+filterMs.toFixed(2)+" ms"
    dialog.dataset.selectionReady="true"
  }
  function updateMarkers(markers){
    markerReport.hidden=!markers
    find("MarkerKey").hidden=!markers
    if(!markers)return
    for(const [i,{count,bins}] of markers.entries()){
      const cells=markerReport.tBodies[0].rows[i].cells
      cells[1].textContent=String(count)
      for(let j=0;j<3;j++){
        const cell=cells[j+2]
        cell.textContent=bins?String(bins[j]):"—"
        if(bins)cell.removeAttribute("aria-label")
        else cell.setAttribute("aria-label","No bin for an empty sample")
      }
    }
  }
  function updateCountTable(){
    if(!details.open||!distribution)return
    const cumulative=mode.value==="cumulative"
    find("DistributionCaption").textContent=cumulative?"Cumulative sample counts":"Histogram sample counts"
    find("BinHeader").textContent=cumulative?"Through bin":"Bin"
    find("BinRows").replaceChildren(...distribution.totals.map((total,i)=>{
      const row=document.createElement("tr"),bin=document.createElement("th")
      bin.scope="row"
      bin.textContent=String(i+1)
      row.append(bin)
      row.insertCell().textContent=String(total)
      row.insertCell().textContent=String(distribution.selected[i])
      return row
    }))
  }
  mode.onchange=()=>schedule(true)
  details.ontoggle=updateCountTable
  markerButton.onclick=async()=>{
    const run=token
    find("MarkerStatus").textContent=""
    if(!showMarkers&&!rank){
      markerButton.disabled=true
      try{
        const compiled=await runtime.std.wasm.compile(decileSource,"linked_decile_rank")
        if(!dialog.open||run!==token)return
        rank=compiled.invoke
      }catch{
        if(dialog.open&&run===token)find("MarkerStatus").textContent="Could not prepare the checked marker helper."
        return
      }finally{
        if(dialog.open&&run===token)markerButton.disabled=false
      }
    }
    showMarkers=!showMarkers
    markerButton.setAttribute("aria-pressed",String(showMarkers))
    schedule(true)
  }
  function schedule(announce=false){
    if(!linkData||!view)return
    announceAfterPaint||=announce
    dialog.dataset.selectionReady="false"
    if(redraw===undefined)redraw=requestAnimationFrame(paint)
  }
  function clear(){
    brush=[0,0,1,1]
    slice=[0,1]
    schedule(true)
  }
  find("Clear").onclick=clear
  function pos(canvas,event){
    const rect=canvas.getBoundingClientRect(),box=bounds(canvas)
    return [limit((event.clientX-rect.left-box.x)/box.w),limit(1-(event.clientY-rect.top-box.y)/box.h)]
  }
  function interval(start,end,minimum){
    const width=Math.max(minimum,Math.abs(end-start))
    const low=limit((start+end-width)/2,0,1-width)
    return [low,low+width]
  }
  function drag(canvas,event,announce=false){
    const [x,y]=pos(canvas,event),[a,b]=gesture.start
    if(canvas===histogram)slice=interval(a,x,1/linkData.totals.length)
    else{
      const [left,right]=interval(a,x,.035),[bottom,top]=interval(b,y,.035)
      brush=[left,bottom,right,top]
    }
    schedule(announce)
  }
  function shiftRange([low,high],delta,resize,min){
    let width=high-low
    if(resize)width=limit(width+delta*2,min)
    else if(width>=1)width=.25
    const start=limit((low+high-width)/2+(resize?0:delta),0,1-width)
    return [start,start+width]
  }
  for(const canvas of [projection,histogram]){
    canvas.onpointerdown=event=>{
      if(!linkData||gesture||event.button!==0)return
      canvas.focus({preventScroll:true})
      canvas.setPointerCapture(event.pointerId)
      gesture={id:event.pointerId,start:pos(canvas,event)}
      drag(canvas,event)
    }
    canvas.onpointermove=event=>{if(gesture?.id===event.pointerId)drag(canvas,event)}
    canvas.onpointerup=canvas.onpointercancel=canvas.onlostpointercapture=event=>{
      if(gesture?.id!==event.pointerId)return
      if(event.type==="pointerup")drag(canvas,event,true)
      gesture=undefined
    }
    canvas.onkeydown=event=>{
      if(!linkData||event.altKey||event.ctrlKey||event.metaKey)return
      if(event.key==="Home"){
        event.preventDefault()
        clear()
        return
      }
      if(!event.key.startsWith("Arrow"))return
      event.preventDefault()
      const dx=.045*((event.key==="ArrowRight")-(event.key==="ArrowLeft"))
      const dy=.045*((event.key==="ArrowUp")-(event.key==="ArrowDown"))
      if(canvas===histogram)slice=shiftRange(slice,dx+dy,event.shiftKey,1/linkData.totals.length)
      else{
        const [left,bottom,right,top]=brush
        const x=dx?shiftRange([left,right],dx,event.shiftKey,.035):[left,right]
        const y=dy?shiftRange([bottom,top],dy,event.shiftKey,.035):[bottom,top]
        brush=[x[0],y[0],x[1],y[1]]
      }
      schedule(true)
    }
  }
  function close(){if(dialog.open)dialog.close()}
  find("Close").onclick=close
  dialog.addEventListener("keydown",event=>{
    if(event.key==="Escape"){
      event.preventDefault()
      event.stopPropagation()
      close()
    }
  },true)
  dialog.addEventListener("close",()=>{
    if(dialog.open)return
    token++
    observer?.disconnect()
    if(redraw!==undefined)cancelAnimationFrame(redraw)
    redraw=undefined
    gesture=undefined
    view?.destroy()
    view=undefined
    linkData=selection=distribution=undefined
    rank=undefined
    showMarkers=false
    updateMarkers(null)
    find("BinRows").replaceChildren()
    onClose?.()
  })

  async function open({name,label,source}){
    if(dialog.open)return
    const run=++token
    dialog.dataset.linked="false"
    dialog.dataset.selectionReady="false"
    dialog.dataset.ready="false"
    find("Title").textContent=label
    find("Linked").hidden=true
    mode.value="histogram"
    markerButton.hidden=true
    markerButton.disabled=false
    markerButton.setAttribute("aria-pressed","false")
    find("MarkerStatus").textContent=""
    details.open=false
    find("Method").hidden=true
    find("BrushTime").hidden=true
    find("Status").textContent="Preparing checked reference sample…"
    find("Status").dataset.error="false"
    find("Inspect").textContent="Inspect with the pointer. Use arrow keys for 2D samples or Shift + arrows for spatial samples."
    dialog.showModal()
    await new Promise(requestAnimationFrame)
    if(!dialog.open||token!==run)return
    try{
      const start=performance.now()
      const {rows,recipe}=makeReferenceRows(name)
      const sampled=performance.now()
      const reference=runtime.referenceSample(source,name,rows)
      const projected=performance.now()
      if(reference.purpose!=="reference_inspection"||reference.precision!=="f64"||
          reference.device_plan_executed!==false||reference.rows!==rows.length||reference.chart?.resident)
        throw Error("The runtime did not return a bounded f64 reference inspection.")
      palette=(typeof colors==="function"?colors():colors)||palettes.coast
      dialog.style.setProperty("--reference-all",palette[5])
      dialog.style.setProperty("--reference-brushed",palette[0])
      const pane=await viewFactory(find("Plot"),runtime,{renderer:"canvas",colors:palette,onPick(hit){
        if(!hit){
          find("Inspect").textContent="Inspect with the pointer. Use arrow keys for 2D samples or Shift + arrows for spatial samples."
          return
        }
        find("Inspect").textContent=hit.value.slice(0,reference.chart.kind.includes("3d")||reference.chart.kind==="surface"?3:2)
          .map((value,i)=>(reference.chart.axes[i]||"XYZ"[i])+" "+format(value)).join(" · ")
      }})
      if(!dialog.open||token!==run){pane.destroy();return}
      view=pane
      view.update(reference.chart)
      await view.ready()
      const drawn=performance.now()
      if(!dialog.open||token!==run)return
      const timings=[
        "Rows "+(sampled-start).toFixed(2)+" ms",
        "Checked Wasm projection "+(projected-sampled).toFixed(2)+" ms",
        "Canvas view and ready draw "+(drawn-projected).toFixed(2)+" ms",
      ]
      if(reference.links){
        const {links}=reference
        const compile=performance.now()
        const [bin,select]=await Promise.all([
          runtime.std.wasm.compile(source,links.bin),runtime.std.wasm.compile(source,links.selection),
        ])
        if(!dialog.open||token!==run)return
        const compiled=performance.now()
        linkData=referenceLinkData(reference.chart,links,bin.invoke)
        selection=select.invoke
        const stockBin=runtime.compiler.check(stockBinSource).definitions.linked_bin
        markerButton.hidden=bin.id!==stockBin.id
        timings.push("Link Wasm helpers "+(compiled-compile).toFixed(2)+" ms",
          "Initial bins "+(performance.now()-compiled).toFixed(2)+" ms")
        find("Linked").hidden=false
        find("BrushTime").hidden=false
        dialog.dataset.linked="true"
        const [x,y]=linkData.labels
        find("ProjectionTitle").textContent=x+" × "+y+" projection brush"
        observer=new ResizeObserver(()=>schedule())
        observer.observe(projection)
        observer.observe(histogram)
        clear()
      }
      find("Recipe").textContent=recipe
      find("Timing").textContent=timings.join(" · ")
      find("Method").hidden=false
      find("Status").textContent=format(reference.rows)+" sampled rows · Wasm f64 projection · Canvas 2D"
      dialog.dataset.ready="true"
    }catch(error){
      if(!dialog.open||token!==run)return
      find("Status").textContent=error.message
      find("Status").dataset.error="true"
    }
  }
  return {open,close}
}
