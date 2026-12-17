// Run from a fresh, locally built bundle. Browser sources are fulfilled locally.
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {createHash} from "node:crypto"
import {mkdirSync,readFileSync,writeFileSync} from "node:fs"
import {dirname,resolve} from "node:path"
import {parseArgs} from "node:util"
import {gzipSync} from "node:zlib"
import pngjs from "pngjs"
import {launchChrome,webGpuAdapter} from "../../viz/tests/chrome.mjs"
import {finishMachine,hostDescription,requireQuiet,sampleMachine} from "../machine.mjs"

const {PNG}=pngjs
const options=parseArgs({options:{
  rows:{type:"string",default:"12000"},
  rounds:{type:"string",default:"4"},
  samples:{type:"string",default:"24"},
  warmup:{type:"string",default:"4"},
  transport:{type:"string",default:"rows"},
  systems:{type:"string",default:"viz,vega"},
  bundle:{type:"string",default:"target/viz"},
  out:{type:"string",default:"target/bench/browser-comparison.json"},
}}).values
function integer(name,min,max){
  const value=Number(options[name])
  if(!Number.isSafeInteger(value)||value<min||value>max){
    throw Error("--"+name+" must be an integer between "+min+" and "+max)
  }
  return value
}
const rows=integer("rows",1501,1048576)
const rounds=integer("rounds",1,20)
const samples=integer("samples",2,100)
const warmup=integer("warmup",0,30)
if(!["rows","typed"].includes(options.transport))throw Error("--transport must be rows or typed")
// Each library is loaded only into its own browser process. The paths are the
// builds each package documents for a script tag.
const libraries={
  vega:{package:"vega",file:"build/vega.min.js",path:"/vega.js",renderer:"Canvas 2D"},
  echarts:{package:"echarts",file:"dist/echarts.min.js",path:"/echarts.js",renderer:"Canvas 2D, large mode"},
  plotly:{package:"plotly.js-dist-min",file:"plotly.min.js",path:"/plotly.js",renderer:"WebGL, scattergl"},
  chartjs:{package:"chart.js",file:"dist/chart.umd.min.js",path:"/chart.js",renderer:"Canvas 2D"},
}
const systemNames=options.systems.split(",")
for(const name of systemNames)if(name!=="viz"&&!Object.hasOwn(libraries,name))throw Error("Unknown system "+name)
if(new Set(systemNames).size!==systemNames.length||!systemNames.includes("viz"))
  throw Error("--systems must list viz once and each library at most once")
const machine=requireQuiet("Browser comparison")
const geometry={width:900,height:550,left:41,right:882,top:15,bottom:515,radius:2.25}
const fixture=Buffer.alloc(rows*8)
let seed=0xb49c8231
function next(){
  seed^=seed<<13
  seed^=seed>>>17
  seed^=seed<<5
  return (seed>>>0)&1023
}
fixture.writeFloatLE(1,8)
fixture.writeFloatLE(1,12)
for(let i=2;i<rows;i++){
  fixture.writeFloatLE(next()/1024,i*8)
  fixture.writeFloatLE(next()/1024,i*8+4)
}
const hex=bytes=>createHash("sha256").update(bytes).digest("hex")
const engine=readFileSync(resolve(options.bundle,"engine.js"))
const wasm=readFileSync(resolve(options.bundle,"viz.wasm"))
for(const library of Object.values(libraries)){
  const folder=new URL("./node_modules/"+library.package+"/",import.meta.url)
  library.version=JSON.parse(readFileSync(new URL("package.json",folder),"utf8")).version
  library.bytes=readFileSync(new URL(library.file,folder))
}
const workload=readFileSync(new URL("./workload.js",import.meta.url))
const html=`<!doctype html><meta charset="utf-8"><style>
body{margin:0;background:#f7f6f1}
#plot{width:${geometry.width}px;height:${geometry.height}px;overflow:hidden}
canvas{display:block}
</style><div id="plot"></div>`
const assets=new Map([
  ["/",["text/html",html]], ["/workload.js",["text/javascript",workload]],
  ["/viz/engine.js",["text/javascript",engine]], ["/viz/viz.wasm",["application/wasm",wasm]],
  ["/fixture.bin",["application/octet-stream",fixture]],
  ...Object.values(libraries).map(library=>[library.path,["text/javascript",library.bytes]]),
])
const ownAssets=system=>system==="viz"?["/viz/engine.js","/viz/viz.wasm"]:[libraries[system].path]
const allAssets=[...new Set(systemNames.flatMap(ownAssets))]

async function memory(browser,page){
  const inspect=await page.context().newCDPSession(page)
  const js=await inspect.send("Runtime.getHeapUsage").catch(()=>null)
  await inspect.detach()
  let rss=null
  if(process.platform==="linux"||process.platform==="darwin"){
    const system=await browser.newBrowserCDPSession()
    const reply=await system.send("SystemInfo.getProcessInfo").catch(()=>null)
    await system.detach()
    if(reply){
      const processes=[]
      for(const {id,type} of reply.processInfo){
        try{
          const kilobytes=process.platform==="linux"?
            Number(readFileSync(`/proc/${id}/status`,"utf8").match(/^VmRSS:\s+(\d+) kB/m)?.[1]):
            Number(execFileSync("ps",["-o","rss=","-p",String(id)],{encoding:"utf8"}).trim())
          if(kilobytes)processes.push({type,bytes:kilobytes*1024})
        }catch{/* Short-lived Chromium subprocesses can exit before sampling. */}
      }
      if(processes.length)rss={
        bytes:processes.reduce((sum,p)=>sum+p.bytes,0),
        sampled:processes.length,listed:reply.processInfo.length,processes,
      }
    }
  }
  return {v8UsedBytes:js?.usedSize??null, browserRssSnapshot:rss, gpuMemoryBytes:null}
}

async function run(system,round){
  const browser=await launchChrome()
  try{
    const page=await browser.newPage({
      viewport:{width:geometry.width,height:geometry.height},deviceScaleFactor:1,
    })
    const errors=[]
    const paths=new Set()
    page.on("pageerror",error=>errors.push(error.message))
    await page.route("**/*",route=>{
      const url=new URL(route.request().url())
      const asset=url.origin==="https://bench.viz.test"&&assets.get(url.pathname)
      if(!asset)return route.abort()
      paths.add(url.pathname)
      return route.fulfill({contentType:asset[0],body:asset[1]})
    })
    await page.goto("https://bench.viz.test/")
    const started=performance.now()
    const first=await page.evaluate(async({system,geometry,transport})=>{
      const {start}=await import("/workload.js")
      window.comparison=await start(system,geometry,transport)
      return window.comparison.first
    },{system,geometry,transport:options.transport})
    const firstImage=await page.screenshot({scale:"css"})
    const firstCaptureMs=performance.now()-started
    const recolor=await page.evaluate(({samples,warmup})=>window.comparison.measureRecolor(samples,warmup),{samples,warmup})
    const recolorImage=await page.screenshot({scale:"css"})
    const brush=await page.evaluate(({samples,warmup})=>window.comparison.measureBrush(samples,warmup),{samples,warmup})
    const brushImage=await page.screenshot({scale:"css"})
    for(const image of [recolorImage,brushImage])assert.ok(!image.equals(firstImage),"A warmed interaction did not change visible pixels")
    const validation=await page.evaluate(()=>window.comparison.validate())
    assert.equal(validation.rows,rows)
    assert.deepEqual(errors,[])
    assert.deepEqual(allAssets.filter(path=>paths.has(path)),ownAssets(system),system+" loaded another system's code")
    const resources=await memory(browser,page)
    const {identity,adapter:actualAdapter}=await page.evaluate(()=>({
      identity:window.comparison.identity(),adapter:window.comparison.adapter(),
    }))
    // Older Chromium builds may not expose GPUDevice.adapterInfo. Query the
    // same default adapter only after all samples and memory observations.
    const adapter=actualAdapter??(system==="viz"?await webGpuAdapter(page):null)
    if(system==="viz"){
      assert.ok(adapter,"Viz requires a WebGPU adapter")
      assert.ok(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1",
        "Set VIZ_ALLOW_SOFTWARE_GPU=1 to benchmark a software adapter")
      for(const id of [identity?.checker,identity?.definition])assert.match(id,/^[a-f0-9]{64}$/)
    }
    await page.evaluate(()=>window.comparison.destroy())
    return {firstImage,recolorImage,brushImage,metrics:{
      system,round,browserVersion:browser.version(),identity,adapter,first:{...first,nodeCaptureMs:firstCaptureMs},
      warm:{recolor,brush},validation,memory:resources,
      displayHashes:{first:hex(firstImage),recolor:hex(recolorImage),brush:hex(brushImage)},
    }}
  }finally{await browser.close()}
}

// Plotly's WebGL dots fade their edge inside the nominal diameter, so the
// same 4.5 px marks carry less ink than the Canvas and WebGPU dots while
// covering the same footprint. Its allowance is recorded in the report.
const pigmentTolerance={plotly:.2}
function inspectDisplay(a,b,system){
  const pigmentLimit=pigmentTolerance[system]??.1
  const first=PNG.sync.read(a),second=PNG.sync.read(b)
  for(const png of [first,second]) {
    assert.equal(png.width,geometry.width)
    assert.equal(png.height,geometry.height)
  }
  const paper=[247,246,241]
  const pixels=geometry.width*geometry.height
  const masks=[new Uint8Array(pixels),new Uint8Array(pixels)]
  const ink=[0,0]
  let both=0,either=0,difference=0
  for(let pixel=0;pixel<pixels;pixel++){
    const i=pixel*4
    let maxA=0,maxB=0
    for(let channel=0;channel<3;channel++){
      const x=first.data[i+channel],y=second.data[i+channel]
      const a=Math.abs(x-paper[channel]),b=Math.abs(y-paper[channel])
      maxA=Math.max(maxA,a)
      maxB=Math.max(maxB,b)
      ink[0]+=a
      ink[1]+=b
      difference+=Math.abs(x-y)
    }
    const a=maxA>24
    const b=maxB>24
    masks[0][pixel]=Number(a)
    masks[1][pixel]=Number(b)
    if(a||b)either++
    if(a&&b)both++
  }
  const nearby=masks.map((mask,index)=>{
    const other=masks[1-index]
    let foreground=0,supported=0
    for(let y=0;y<geometry.height;y++)for(let x=0;x<geometry.width;x++){
      if(!mask[y*geometry.width+x])continue
      foreground++
      let near=false
      for(let dy=-1;dy<=1;dy++)for(let dx=-1;dx<=1;dx++){
        if(x+dx>=0&&x+dx<geometry.width&&y+dy>=0&&y+dy<geometry.height&&other[(y+dy)*geometry.width+x+dx]){
          near=true
        }
      }
      if(near)supported++
    }
    return supported/foreground
  })
  const foregroundIoU=both/either
  const rgbMeanAbsoluteError=difference/(pixels*3)
  const rgbPigmentDelta=Math.abs(ink[0]-ink[1])/Math.max(...ink)
  assert.ok(either>pixels*.015,"Expected visible marks in the screenshot")
  assert.ok(Math.min(...nearby)>=.995,`Compositor foreground agreement within one CSS pixel: ${nearby}`)
  assert.ok(rgbPigmentDelta<=pigmentLimit,`Compositor RGB pigment delta ${rgbPigmentDelta} > ${pigmentLimit}`)
  return {foregroundIoU,nearbyForeground:nearby,rgbMeanAbsoluteError,rgbPigmentDelta,pigmentLimit,foregroundUnionPixels:either}
}

function summarize(raw){
  const sorted=raw.slice().sort((a,b)=>a-b)
  const percentile=p=>sorted[Math.ceil(sorted.length*p)-1]
  return {n:raw.length,p50Ms:percentile(.5),p95Ms:percentile(.95),rawMs:raw}
}

// Confirm the graphics stack before any timing: a software WebGPU adapter is
// refused unless explicitly allowed, and the WebGL renderer used by the
// WebGL library is recorded beside it.
async function preflight(){
  const browser=await launchChrome()
  try{
    const page=await browser.newPage()
    await page.route("**/*",route=>route.fulfill({contentType:"text/html",body:"<!doctype html><title>adapter</title>"}))
    await page.goto("https://bench.viz.test/")
    const adapter=await webGpuAdapter(page)
    assert.ok(adapter,"Viz requires a WebGPU adapter and Chrome reported none")
    assert.ok(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1",
      "Chrome selected a software WebGPU adapter ("+JSON.stringify(adapter)+"). Set VIZ_ALLOW_SOFTWARE_GPU=1 to benchmark it anyway")
    const webgl=await page.evaluate(()=>{
      const gl=document.createElement("canvas").getContext("webgl")
      const info=gl?.getExtension("WEBGL_debug_renderer_info")
      return gl?{vendor:gl.getParameter(info?info.UNMASKED_VENDOR_WEBGL:gl.VENDOR),
        renderer:gl.getParameter(info?info.UNMASKED_RENDERER_WEBGL:gl.RENDERER)}:null
    })
    return {adapter,webgl,browserVersion:browser.version()}
  }finally{await browser.close()}
}

const output=resolve(options.out)
mkdirSync(dirname(output),{recursive:true})
const graphics=await preflight()
const runs=[],parity=[],order=[]
for(let round=0;round<rounds;round++){
  // Rotate the launch order so no system always runs first or last.
  const orderThisRound=systemNames.map((_,i)=>systemNames[(i+round)%systemNames.length])
  order.push(orderThisRound)
  const results={}
  for(const system of orderThisRound){
    sampleMachine(machine)
    results[system]=await run(system,round+1)
  }
  for(const system of systemNames)
    assert.equal(results[system].metrics.validation.selected,results.viz.metrics.validation.selected,system+" brushed a different set")
  for(const system of systemNames.filter(system=>system!=="viz")){
    const display={}
    for(const stage of ["first","recolor","brush"]){
      const field=stage+"Image"
      try{
        display[stage]=inspectDisplay(results.viz[field],results[system][field],system)
      }catch(error){
        for(const name of ["viz",system])writeFileSync(output+`-round-${round+1}-${name}-${stage}.png`,results[name][field])
        throw Error(`${system} differs from viz in the ${stage} frame of round ${round+1}: ${error.message}`)
      }
    }
    parity.push({round:round+1,system,against:"viz",geometry:"CPU coordinate, radius, count, and final fill reference",...display})
  }
  runs.push(...orderThisRound.map(system=>results[system].metrics))
}

const systems={}
for(const system of systemNames){
  const sessions=runs.filter(run=>run.system===system)
  const operation=key=>sessions.flatMap(run=>run.warm[key])
  const rss=sessions.map(run=>run.memory.browserRssSnapshot?.bytes).filter(Number.isFinite)
  systems[system]={
    firstTotalReady:summarize(sessions.map(run=>run.first.totalReadyMs)),
    firstNodeCapture:summarize(sessions.map(run=>run.first.nodeCaptureMs)),
    init:summarize(sessions.map(run=>run.first.initMs)),
    firstRenderer:summarize(sessions.map(run=>run.first.rendererMs)),
    recolorReady:summarize(operation("recolor").map(sample=>sample.readyMs)),
    recolorRenderer:summarize(operation("recolor").map(sample=>sample.rendererMs)),
    brushReady:summarize(operation("brush").map(sample=>sample.readyMs)),
    brushRenderer:summarize(operation("brush").map(sample=>sample.rendererMs)),
    v8UsedBytes:sessions.map(run=>run.memory.v8UsedBytes),
    browserRssBytes:rss,
  }
}
const vizRuns=runs.filter(run=>run.system==="viz")
for(const run of vizRuns){
  assert.deepEqual(run.identity,vizRuns[0].identity,"The checked chart changed between Viz runs")
  assert.deepEqual(run.adapter,vizRuns[0].adapter,"The WebGPU adapter changed between Viz runs")
}
const size=bytes=>({bytes:bytes.length,gzipBytes:gzipSync(bytes,{level:9}).length,sha256:hex(bytes)})
const completion={
  viz:"WebGPU queue completion (onSubmittedWorkDone)",vega:"View.runAsync() resolved",
  echarts:"chart 'finished' event after every progressive chunk",plotly:"Plotly.newPlot or Plotly.restyle promise resolved",
  chartjs:"chart.update('none') returned",
}
const report={
  schemaVersion:2, generatedAt:new Date().toISOString(),
  reproduction:{
    protocol:"matched-scatter@2", transport:options.transport,systems:systemNames,
    harnessSha256:hex(readFileSync(new URL(import.meta.url))),
    workloadSha256:hex(workload),documentSha256:hex(html),
    completion:Object.fromEntries(systemNames.map(system=>[system,completion[system]+", then two animation frames"])),
  },
  environment:{
    ...hostDescription(),devicePixelRatio:1,browserVersion:graphics.browserVersion,
    renderer:Object.fromEntries(systemNames.map(system=>[system,system==="viz"?"WebGPU":libraries[system].renderer])),
    adapter:vizRuns[0].adapter,preflightAdapter:graphics.adapter,webgl:graphics.webgl,
    overrides:{headful:process.env.VIZ_CHROME_HEADFUL==="1",args:JSON.parse(process.env.VIZ_CHROME_ARGS||"[]"),
      allowSoftware:process.env.VIZ_ALLOW_SOFTWARE_GPU==="1",allowBusy:process.env.VIZ_BENCH_ALLOW_BUSY==="1"},
  },
  machine:finishMachine(machine),
  systems:Object.fromEntries(systemNames.map(system=>[system,system==="viz"?
    {engine:size(engine),wasm:size(wasm),chart:vizRuns[0].identity}:
    {package:libraries[system].package,version:libraries[system].version,bundle:size(libraries[system].bytes)}])),
  fixture:{rows,encoding:"little-endian interleaved f32 x,y",sha256:hex(fixture),bytes:fixture.length,xDomain:[0,1],yDomain:[0,1],geometry},
  rounds,samples,warmup,order,metrics:systems,parity,runs,
}
writeFileSync(output,JSON.stringify(report,null,2)+"\n")
console.log(JSON.stringify({
  output,rows,rounds,samples,quiet:report.machine.quiet,adapter:report.environment.adapter,
  summary:Object.fromEntries(Object.entries(systems).map(([system,metrics])=>[
    system,Object.fromEntries(Object.entries(metrics).filter(([,value])=>value?.n).map(([name,{n,p50Ms,p95Ms}])=>[name,{n,p50Ms,p95Ms}]))
  ]))
},null,2))
