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

// Every library below receives the same Float32Array and draws round marks of
// the same diameter into the same plot rectangle. Margins place the [0,1]
// domain exactly where the Viz layout puts it, with axes and guides hidden.
const margins = geometry => ({
  left:geometry.left,right:geometry.width-geometry.right,top:geometry.top,bottom:geometry.height-geometry.bottom,
})

function selectedIndices(data,[lo,hi]) {
  const selected=[]
  for(let i=0;i<data.length/2;i++){
    const x=data[2*i]
    if(x>=lo&&x<=hi)selected.push(i)
  }
  return selected
}

// ECharts recommends large mode for scatter series above a few thousand
// points and accepts the interleaved typed array directly. Large mode draws
// one style per series, so the brushed points are a second large series
// drawn over the first. Its "finished" event fires after progressive
// rendering has drawn every chunk.
async function echartsBackend(geometry, host, data) {
  await loadScript("/echarts.js")
  const {echarts} = globalThis
  let chart,base=COLORS.base,selected=new Uint32Array(),brushed=new Float32Array()
  function render(option) {
    return new Promise(resolve=>{
      chart.on("finished",function done() {
        chart.off("finished",done)
        resolve()
      })
      chart.setOption(option,{lazyUpdate:false})
    })
  }
  const series = (id,color,values) => ({
    id,type:"scatter",data:values,dimensions:["x","y"],large:true,symbol:"circle",
    symbolSize:2*geometry.radius,itemStyle:{color,opacity:1},silent:true,animation:false,
  })
  return {
    async first() {
      host.style.width=geometry.width+"px"
      host.style.height=geometry.height+"px"
      chart = echarts.init(host,null,{renderer:"canvas",width:geometry.width,height:geometry.height,devicePixelRatio:1})
      const axis = {type:"value",min:DOMAIN[0],max:DOMAIN[1],show:false}
      await render({
        animation:false,backgroundColor:COLORS.paper,tooltip:{show:false},
        grid:{...margins(geometry),containLabel:false,show:false},xAxis:axis,yAxis:axis,
        series:[series("base",base,data),series("brush",COLORS.selected,brushed)],
      })
    },
    recolor(color) {
      base=color
      return render({series:[{id:"base",itemStyle:{color}}]})
    },
    brush(range) {
      const indices=selectedIndices(data,range)
      selected=Uint32Array.from(indices)
      brushed=new Float32Array(indices.length*2)
      indices.forEach((i,j)=>{brushed[2*j]=data[2*i];brushed[2*j+1]=data[2*i+1]})
      return render({series:[{id:"brush",data:brushed}]})
    },
    inspect() {
      const hit=new Set(selected)
      const size=chart.getModel().getSeriesByIndex(0).get("symbolSize")
      return i=>{
        const [x,y]=chart.convertToPixel({seriesIndex:0},[data[2*i],data[2*i+1]])
        return [x,y,size/2,hit.has(i)?COLORS.selected:base]
      }
    },
    memory() {return null},
    destroy() {chart?.dispose()},
  }
}

// Plotly recommends the WebGL scattergl trace for large scatter plots. It
// takes typed arrays, and per-point colors are a marker color array. Its
// WebGL layers default to twice the device pixel ratio; plotGlPixelRatio 1
// gives it the same 900 x 550 pixels to fill as every other library.
async function plotlyBackend(geometry, host, data) {
  await loadScript("/plotly.js")
  const {Plotly} = globalThis
  const n=data.length/2
  const x=new Float32Array(n),y=new Float32Array(n)
  for(let i=0;i<n;i++){x[i]=data[2*i];y[i]=data[2*i+1]}
  const axis = {range:DOMAIN,visible:false,fixedrange:true,showgrid:false,zeroline:false}
  const {left,right,top,bottom}=margins(geometry)
  let base=COLORS.base
  return {
    async first() {
      await Plotly.newPlot(host,[{
        type:"scattergl",mode:"markers",x,y,hoverinfo:"skip",
        marker:{size:2*geometry.radius,color:base,opacity:1,line:{width:0}},
      }],{
        width:geometry.width,height:geometry.height,margin:{l:left,r:right,t:top,b:bottom,pad:0},
        xaxis:axis,yaxis:axis,paper_bgcolor:COLORS.paper,plot_bgcolor:COLORS.paper,
        showlegend:false,dragmode:false,hovermode:false,
      },{staticPlot:true,displayModeBar:false,responsive:false,plotGlPixelRatio:1})
    },
    recolor(color) {
      base=color
      return Plotly.restyle(host,{"marker.color":[color]})
    },
    brush([lo,hi]) {
      const colors=new Array(n)
      for(let i=0;i<n;i++)colors[i]=x[i]>=lo&&x[i]<=hi?COLORS.selected:base
      return Plotly.restyle(host,{"marker.color":[colors]})
    },
    inspect() {
      const layout=host._fullLayout
      const trace=host._fullData[0]
      ensure(trace.type==="scattergl","Plotly did not keep the WebGL trace")
      const colors=trace.marker.color
      return i=>[
        layout._size.l+layout.xaxis.l2p(x[i]),layout._size.t+layout.yaxis.l2p(y[i]),trace.marker.size/2,
        Array.isArray(colors)?colors[i]:colors,
      ]
    },
    memory() {return null},
    destroy() {Plotly.purge(host)},
  }
}

// Chart.js's performance guide asks for pre-parsed, normalized data, no
// animation, fixed scale limits and an update mode without transitions.
async function chartjsBackend(geometry, host, data) {
  await loadScript("/chart.js")
  const {Chart} = globalThis
  const n=data.length/2
  let chart,base=COLORS.base
  return {
    async first() {
      const points=new Array(n)
      for(let i=0;i<n;i++)points[i]={x:data[2*i],y:data[2*i+1]}
      const canvas=document.createElement("canvas")
      canvas.width=geometry.width
      canvas.height=geometry.height
      canvas.style.width=geometry.width+"px"
      canvas.style.height=geometry.height+"px"
      host.append(canvas)
      const scale={type:"linear",min:DOMAIN[0],max:DOMAIN[1],display:false}
      chart=new Chart(canvas,{
        type:"scatter",
        data:{datasets:[{data:points,backgroundColor:base,borderWidth:0,pointBorderWidth:0,
          pointRadius:geometry.radius,pointHoverRadius:geometry.radius}]},
        options:{
          responsive:false,devicePixelRatio:1,animation:false,parsing:false,normalized:true,events:[],
          layout:{padding:margins(geometry)},scales:{x:scale,y:scale},
          plugins:{legend:{display:false},tooltip:{enabled:false},title:{display:false}},
        },
        plugins:[{id:"paper",beforeDraw:({ctx})=>{
          ctx.save()
          ctx.fillStyle=COLORS.paper
          ctx.fillRect(0,0,geometry.width,geometry.height)
          ctx.restore()
        }}],
      })
    },
    recolor(color) {
      base=color
      chart.data.datasets[0].backgroundColor=color
      chart.update("none")
    },
    brush([lo,hi]) {
      const colors=new Array(n)
      for(let i=0;i<n;i++){
        const x=data[2*i]
        colors[i]=x>=lo&&x<=hi?COLORS.selected:base
      }
      chart.data.datasets[0].backgroundColor=colors
      chart.update("none")
    },
    inspect() {
      const marks=chart.getDatasetMeta(0).data
      ensure(marks.length===n,"Wrong Chart.js point count")
      return i=>[marks[i].x,marks[i].y,marks[i].options.radius,marks[i].options.backgroundColor]
    },
    memory() {return null},
    destroy() {chart?.destroy()},
  }
}

export const backends = {
  viz:vizBackend,vega:vegaBackend,echarts:echartsBackend,plotly:plotlyBackend,chartjs:chartjsBackend,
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
  ensure(Object.hasOwn(backends,system),"Unknown system "+system)
  const backend = await backends[system](geometry,host,data,transport)
  const initMs = performance.now() - started
  const first = await time(()=>backend.first())
  // Plotly layers a WebGL canvas for marks under SVG; check the largest canvas.
  const canvas = [...host.querySelectorAll("canvas")].sort((a,b)=>b.width*b.height-a.width*a.height)[0]
  ensure(canvas?.width===geometry.width&&canvas.height===geometry.height,"Wrong canvas backing dimensions: "+JSON.stringify([...host.querySelectorAll("canvas")].map(c=>[c.className,c.width,c.height,c.getBoundingClientRect().width,c.getBoundingClientRect().height])))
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
      // Plotly reports positions from its axis transform, whose offsets it
      // rounds to hundredths of a pixel; the other systems expose the exact
      // coordinates they drew.
      const tolerance=system==="plotly"?0.01:0.0001
      ensure(maxDelta<=tolerance,"Projected geometry diverged: "+maxDelta)
      return {rows:data.length/2,selected,maxDelta,tolerance,wasmMemoryBytes:backend.memory(),layout:backend.transportReport?.()}
    },
    identity:()=>backend.identity?.()??null,
    adapter:()=>backend.adapter?.()??null,
    destroy:()=>backend.destroy(),
  }
}
