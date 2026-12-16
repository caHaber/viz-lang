const SOURCE = "chart scatter(x:f64,y:f64) {missing reject; scatter(x,y);}"
const NAME = "scatter"
const DOMAIN = [0, 1]
const BRUSHES = [[0.125, 0.375], [0.625, 0.875]]
const OFF = [2, 3]
const COLORS = {base: "#202D85", alternate: "#DE4500", selected: "#B27F45", paper: "#F7F6F1"}

function ensure(condition, message) {
  if (!condition) throw new Error(message)
}

function frame() {
  return new Promise(resolve => requestAnimationFrame(resolve))
}

async function ready() {
  // Leave a paint opportunity after renderer completion. Checkpoint
  // screenshots separately verify visible pixels with the compositor.
  await frame()
  await frame()
}

async function time(draw) {
  const started = performance.now()
  await draw()
  const rendererMs = performance.now() - started
  await ready()
  return {rendererMs, readyMs: performance.now() - started}
}

async function loadScript(url) {
  const script = document.createElement("script")
  script.src = url
  await new Promise((resolve, reject) => {
    script.onload = resolve
    script.onerror = () => reject(new Error("Could not load " + url))
    document.head.append(script)
  })
}

async function vizBackend(geometry, host, data, transport) {
  const {camera,createRuntime,webGPU} = await import("/viz/engine.js")
  const runtime = await createRuntime(undefined, {compute: "wasm"})
  const colors = [COLORS.base,COLORS.selected,COLORS.base,COLORS.base,COLORS.base,COLORS.base,COLORS.paper,COLORS.base]
  const flat = camera(geometry.width,geometry.height,false,{yaw:0,pitch:0,zoom:1})
  let renderer,scene,held,device,failure
  function uncaptured(event) { failure = event.error.message }
  async function draw() {
    ensure(!failure,"WebGPU draw failed: "+failure)
    renderer.draw(scene,flat)
    await renderer.ready()
    ensure(!failure,"WebGPU draw failed: "+failure)
  }
  return {
    async first() {
      if(transport==="typed"){
        const table=runtime.table(["x","y"],data)
        try{
          held=runtime.retainTableLayout(SOURCE,NAME,table,geometry.width,geometry.height)
          ensure(held.execution.target==="Wasm"&&held.report().table_input_bytes===data.byteLength,"Wrong typed transport")
          scene=held.scene
        }finally{table.destroy()}
      }else{
        ensure(transport==="rows","Unknown Viz transport")
        const rows = Array.from({length:data.length/2},(_,i)=>[data[2*i],data[2*i+1]])
        const chart = await runtime.prepare(SOURCE,NAME,rows)
        scene = runtime.layout(chart,geometry.width,geometry.height)
      }
      ensure(scene.ranges[0].every((v,i)=>v===DOMAIN[i])&&scene.ranges[1].every((v,i)=>v===DOMAIN[i]),"Viz domain changed")
      scene.lines = scene.triangles = new Float32Array()
      ensure(!scene.spatial,"Viz produced a spatial scene")
      const canvas = document.createElement("canvas")
      canvas.width = geometry.width
      canvas.height = geometry.height
      host.append(canvas)
      device = await runtime.device()
      device.addEventListener("uncapturederror",uncaptured)
      renderer = await webGPU(canvas,colors,reason=>{failure=reason},runtime)
      await draw()
    },
    recolor(color) {
      colors[0] = color
      return draw()
    },
    brush([lo,hi]) {
      for(let i=0;i<data.length/2;i++){
        const x = data[i*2]
        scene.dots[i*5+3] = Number(x>=lo&&x<=hi)
      }
      // The GPU renderer reuses vertex buffers until the scene changes.
      scene = {...scene}
      return draw()
    },
    inspect() {
      ensure(scene.dots.length===data.length/2*5,"Wrong Viz dot count")
      return i=>[scene.dots[i*5],scene.dots[i*5+1],scene.dots[i*5+4],colors[scene.dots[i*5+3]]]
    },
    memory() {return runtime.memoryBytes()},
    transportReport() {return held?.report()},
    identity() {
      const checked=runtime.compiler.check(SOURCE)
      return {name:NAME,checker:checked.checker,definition:checked.definitions[NAME].id}
    },
    adapter() {
      if(!device?.adapterInfo)return null
      const {vendor,architecture,device:id,description,isFallbackAdapter}=device.adapterInfo
      const software=isFallbackAdapter||/swiftshader|llvmpipe|lavapipe|software/i.test(
        [vendor,architecture,id,description].join(" "))
      return {vendor,architecture,device:id,description,software}
    },
    destroy() {
      device?.removeEventListener("uncapturederror",uncaptured)
      renderer?.destroy()
      held?.destroy()
      runtime.destroy()
    },
  }
}

function findVegaMarks(group) {
  if(group.name==="points"&&group.marktype==="symbol")return group.items
  for(const item of group.items||[]){
    const result=findVegaMarks(item)
    if(result)return result
  }
}

async function vegaBackend(geometry, host, data) {
  await loadScript("/vega.js")
  const {vega} = globalThis
  let view
  return {
    async first() {
      const points = Array.from({length:data.length/2},(_,i)=>({x:data[2*i],y:data[2*i+1]}))
      const spec = {
        width:geometry.width,height:geometry.height,padding:0,autosize:"none",background:COLORS.paper,
        data:[{name:"data",values:points}],
        signals:[{name:"base",value:COLORS.base},{name:"brush",value:OFF}],
        scales:[
          {name:"x",type:"linear",domain:DOMAIN,range:[geometry.left,geometry.right],nice:false,zero:false},
          {name:"y",type:"linear",domain:DOMAIN,range:[geometry.bottom,geometry.top],nice:false,zero:false},
        ],
        marks:[{name:"points",type:"symbol",from:{data:"data"},interactive:false,encode:{
          enter:{shape:{value:"circle"},size:{value:(2*geometry.radius)**2},x:{scale:"x",field:"x"},y:{scale:"y",field:"y"}},
          update:{fill:[{test:"datum.x >= brush[0] && datum.x <= brush[1]",value:COLORS.selected},{signal:"base"}]},
        }}],
      }
      view = new vega.View(vega.parse(spec),{renderer:"canvas",hover:false}).initialize(host)
      await view.runAsync()
    },
    recolor(color) {return view.signal("base",color).runAsync()},
    brush(range) {return view.signal("brush",range).runAsync()},
    inspect() {
      const marks=findVegaMarks(view.scenegraph().root)
      ensure(marks?.length===data.length/2,"Wrong Vega symbol count")
      return i=>[marks[i].x,marks[i].y,Math.sqrt(marks[i].size)/2,marks[i].fill]
    },
    memory() {return null},
    destroy() {view?.finalize()},
  }
}

export async function start(system,geometry,transport="rows") {
  const response = await fetch("/fixture.bin")
  ensure(response.ok,"Missing numeric fixture")
  const bytes = new DataView(await response.arrayBuffer())
  ensure(bytes.byteLength % 8===0,"Invalid numeric fixture")
  const data = Float32Array.from({length:bytes.byteLength/4},(_,i)=>bytes.getFloat32(i*4,true))
  ensure(window.devicePixelRatio===1,"Expected device pixel ratio 1")
  const host = document.querySelector("#plot")
  const started = performance.now()
  const backend = await (system==="viz" ? vizBackend : vegaBackend)(geometry,host,data,transport)
  const initMs = performance.now() - started
  const first = await time(()=>backend.first())
  const canvas = host.querySelector("canvas")
  ensure(canvas?.width===geometry.width&&canvas.height===geometry.height,"Wrong canvas backing dimensions")
  ensure(canvas.getBoundingClientRect().width===geometry.width&&canvas.getBoundingClientRect().height===geometry.height,"Wrong canvas CSS dimensions")
  return {
    first:{initMs,...first,totalReadyMs:initMs+first.readyMs},
    async measureRecolor(samples,warmup) {
      const metrics=[]
      for(let i=-warmup;i<samples;i++){
        const sample=await time(()=>backend.recolor(i%2===0?COLORS.alternate:COLORS.base))
        if(i>=0)metrics.push(sample)
      }
      await backend.recolor(COLORS.alternate)
      await ready()
      return metrics
    },
    async measureBrush(samples,warmup) {
      const metrics=[]
      await backend.recolor(COLORS.base)
      for(let i=-warmup;i<samples;i++){
        const sample=await time(()=>backend.brush(BRUSHES[Math.abs(i)%2]))
        if(i>=0)metrics.push(sample)
      }
      await backend.brush(BRUSHES[0])
      await ready()
      return metrics
    },
    validate() {
      const inspect=backend.inspect()
      let selected=0,maxDelta=0
      for(let i=0;i<data.length/2;i++){
        const [x,y,r,color]=inspect(i)
        const expectedX=geometry.left+data[2*i]*(geometry.right-geometry.left)
        const expectedY=geometry.bottom+data[2*i+1]*(geometry.top-geometry.bottom)
        maxDelta=Math.max(maxDelta,Math.abs(x-expectedX),Math.abs(y-expectedY),Math.abs(r-geometry.radius))
        const hit=data[2*i]>=BRUSHES[0][0]&&data[2*i]<=BRUSHES[0][1]
        ensure(color===(hit?COLORS.selected:COLORS.base),"Incorrect fill at row "+i)
        if(hit)selected++
      }
      ensure(maxDelta<=0.0001,"Projected geometry diverged: "+maxDelta)
      return {rows:data.length/2,selected,maxDelta,wasmMemoryBytes:backend.memory(),layout:backend.transportReport?.()}
    },
    identity:()=>backend.identity?.()??null,
    adapter:()=>backend.adapter?.()??null,
    destroy:()=>backend.destroy(),
  }
}
