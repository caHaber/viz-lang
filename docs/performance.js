// Draw the performance page's charts with viz-lang through WebGPU. The page
// renders each chart's rows into its JSON and its table, so the tables stay
// readable when WebGPU is missing; the plots then say why they are empty and
// nothing is drawn another way.
import {camera,createRuntime,showWebGPUError,webGPU} from "./engine.js"

// Coastal pigments, then ink, grid, paper and muted, in the order the
// layout's color indices use.
const colors=["#202D85","#A6E6DB","#D99E73","#DE4500","#161E4A","#D5DBD8","#F7F6F1","#4D5870"]
const flat={yaw:0,pitch:0,zoom:1}
const {charts}=JSON.parse(document.getElementById("performance-data").textContent)
const figures=charts.map(chart=>({chart,root:document.querySelector(`[data-chart="${chart.id}"] .perf-plot`)}))
let stopped=false

function unavailable(reason){
  if(stopped)return
  stopped=true
  for(const figure of figures){
    figure.observer?.disconnect()
    figure.engine?.destroy()
    showWebGPUError(figure.root,reason)
    figure.root.dataset.state="error"
  }
}

function chartError(root,error){
  const alert=document.createElement("p")
  alert.setAttribute("role","alert")
  alert.className="perf-error"
  alert.textContent="viz-lang could not draw this chart: "+(error?.message||error)+". The table below it has the same numbers."
  root.replaceChildren(alert)
  root.dataset.state="error"
}

// Labels are HTML text over the canvas, placed where the layout puts them
// and kept inside the plot the way the gallery's view keeps its canvas labels.
function placeLabels(layer,scene,cam,width,height){
  layer.replaceChildren()
  for(const label of scene.labels){
    const [x,y]=cam.project(label.pos)
    const text=document.createElement("span")
    text.textContent=label.text
    if(label.strong)text.className="strong"
    layer.append(text)
    const w=Math.min(text.offsetWidth,width-8)
    const left=label.align==="right"?x-w:label.align==="center"?x-w/2:x
    text.style.left=Math.max(4,Math.min(left,width-w-4))+"px"
    text.style.top=Math.max(9,Math.min(y,height-9))+"px"
  }
}

// The layout leaves out a category label that would overlap its neighbour.
// Every bar on this page needs its name, so a plot too narrow for its labels
// is laid out wider and scrolls sideways.
function labelled(scene,categories){
  const texts=new Set(scene.labels.map(label=>label.text))
  return categories.every(name=>texts.has(name))
}

// The layout refuses plots narrower than 280 or shorter than 240 CSS px. A
// narrower plot scrolls sideways too. The stylesheet leaves room under 240 px
// for a sideways scrollbar; a wider scrollbar clips the plot's bottom edge
// instead of losing the chart.
const narrowest=280,shortest=240

function layOut(figure){
  const {root,box,prepared,chart,runtime}=figure
  const visible=root.clientWidth
  if(!visible||!root.clientHeight)return null
  let height=Math.max(root.clientHeight,shortest)
  let width=Math.max(visible,narrowest)
  let scene=runtime.layout(prepared,width,height)
  while(!labelled(scene,chart.categories)&&width<Math.max(visible,narrowest)*3){
    width+=16
    scene=runtime.layout(prepared,width,height)
  }
  box.style.width=width+"px"
  if(width>visible)root.tabIndex=0
  else root.removeAttribute("tabindex")
  // A sideways scrollbar takes its height from the plot.
  const left=Math.max(root.clientHeight,shortest)
  if(left!==height){
    height=left
    scene=runtime.layout(prepared,width,height)
  }
  box.style.height=height+"px"
  return {scene,width,height}
}

// A chart the layout refuses loses only its own plot, and its table still
// holds the numbers. Device and adapter failures reach unavailable instead,
// because no plot on the page can draw then.
function draw(figure){
  let laid
  try{
    laid=layOut(figure)
  }catch(error){
    figure.observer?.disconnect()
    figure.engine.destroy()
    figure.engine=null
    chartError(figure.root,error)
    return null
  }
  if(!laid)return null
  const {scene,width,height}=laid
  const {canvas,layer,engine}=figure
  // As the gallery's view does: at most two device pixels per CSS pixel and
  // 4096 on a side, which every WebGPU adapter's texture limit allows.
  const ratio=Math.min(devicePixelRatio||1,2,4096/Math.max(width,height))
  canvas.width=Math.round(width*ratio)
  canvas.height=Math.round(height*ratio)
  const cam=camera(width,height,false,flat)
  engine.draw(scene,cam)
  placeLabels(layer,scene,cam,width,height)
  return engine.ready()
}

async function mount(figure,runtime){
  const {chart,root}=figure
  try{
    figure.prepared=await runtime.prepare(chart.source,chart.name,chart.rows,chart.categories)
  }catch(error){
    chartError(root,error)
    return
  }
  const canvas=document.createElement("canvas")
  canvas.setAttribute("role","img")
  canvas.setAttribute("aria-label",chart.label)
  const layer=document.createElement("div")
  layer.className="perf-labels"
  layer.setAttribute("aria-hidden","true")
  const box=document.createElement("div")
  box.className="perf-canvas"
  box.append(canvas,layer)
  root.replaceChildren(box)
  Object.assign(figure,{box,canvas,layer,runtime})
  figure.engine=await webGPU(canvas,colors,unavailable,runtime)
  if(stopped){figure.engine.destroy();return}
  await draw(figure)
  if(stopped||!figure.engine)return
  root.dataset.state="drawn"
  let pending=false
  figure.observer=new ResizeObserver(()=>{
    if(pending||stopped)return
    pending=true
    requestAnimationFrame(()=>{
      pending=false
      if(stopped||!figure.engine)return
      // Layout errors stay with their chart inside draw; anything the
      // engine throws, now or when the frame completes, is the device's.
      try{draw(figure)?.catch(unavailable)}catch(error){unavailable(error)}
    })
  })
  figure.observer.observe(root)
}

async function start(){
  if(!navigator.gpu){unavailable("This browser does not expose WebGPU.");return}
  let runtime
  try{
    runtime=await createRuntime(undefined,{compute:"wasm"})
  }catch(error){
    for(const {root} of figures)chartError(root,error)
    return
  }
  addEventListener("pagehide",event=>{
    if(event.persisted)return
    stopped=true
    for(const figure of figures)figure.engine?.destroy()
    runtime.destroy()
  })
  for(const figure of figures){
    try{await mount(figure,runtime)}catch(error){unavailable(error);return}
  }
}

start()
