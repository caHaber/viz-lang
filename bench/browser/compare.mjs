// Run from a fresh, locally built bundle. Browser sources are fulfilled locally.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {mkdirSync,readFileSync,writeFileSync} from "node:fs"
import {arch,cpus,platform,release,totalmem} from "node:os"
import {dirname,resolve} from "node:path"
import {parseArgs} from "node:util"
import pngjs from "pngjs"
import {launchChrome,webGpuAdapter} from "../../viz/tests/chrome.mjs"

const {PNG}=pngjs
const options=parseArgs({options:{
  rows:{type:"string",default:"12000"},
  rounds:{type:"string",default:"4"},
  samples:{type:"string",default:"24"},
  warmup:{type:"string",default:"4"},
  transport:{type:"string",default:"rows"},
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
const rows=integer("rows",1501,50000)
const rounds=integer("rounds",1,20)
const samples=integer("samples",2,100)
const warmup=integer("warmup",0,30)
if(!["rows","typed"].includes(options.transport))throw Error("--transport must be rows or typed")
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
const vegaMeta=JSON.parse(readFileSync(new URL("./node_modules/vega/package.json",import.meta.url),"utf8"))
const vega=readFileSync(new URL("./node_modules/vega/build/vega.min.js",import.meta.url))
const workload=readFileSync(new URL("./workload.js",import.meta.url))
const html=`<!doctype html><meta charset="utf-8"><style>
body{margin:0;background:#f7f6f1}
#plot{width:${geometry.width}px;height:${geometry.height}px;overflow:hidden}
canvas{display:block}
</style><div id="plot"></div>`
const assets=new Map([
  ["/",["text/html",html]], ["/workload.js",["text/javascript",workload]],
  ["/viz/engine.js",["text/javascript",engine]], ["/viz/viz.wasm",["application/wasm",wasm]],
  ["/vega.js",["text/javascript",vega]], ["/fixture.bin",["application/octet-stream",fixture]],
])

async function memory(browser,page){
  const inspect=await page.context().newCDPSession(page)
  const js=await inspect.send("Runtime.getHeapUsage").catch(()=>null)
  await inspect.detach()
  let rss=null
  if(process.platform==="linux"){
    const system=await browser.newBrowserCDPSession()
    const reply=await system.send("SystemInfo.getProcessInfo").catch(()=>null)
    await system.detach()
    if(reply){
      const processes=[]
      for(const {id,type} of reply.processInfo){
        try{
          const status=readFileSync(`/proc/${id}/status`,"utf8")
          const value=status.match(/^VmRSS:\s+(\d+) kB/m)
          if(value)processes.push({type,bytes:Number(value[1])*1024})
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
    assert.ok(system==="viz"?!paths.has("/vega.js"):!paths.has("/viz/viz.wasm"),"Both systems loaded in the same browser")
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

function inspectDisplay(a,b){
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
  assert.ok(rgbPigmentDelta<=.1,`Compositor RGB pigment delta ${rgbPigmentDelta} > 10%`)
  return {foregroundIoU,nearbyForeground:nearby,rgbMeanAbsoluteError,rgbPigmentDelta,foregroundUnionPixels:either}
}

function summarize(raw){
  const sorted=raw.slice().sort((a,b)=>a-b)
  const percentile=p=>sorted[Math.ceil(sorted.length*p)-1]
  return {n:raw.length,p50Ms:percentile(.5),p95Ms:percentile(.95),rawMs:raw}
}

const output=resolve(options.out)
mkdirSync(dirname(output),{recursive:true})
const runs=[], parity=[],order=[]
for(let round=0;round<rounds;round++){
  const pair={}
  const orderThisRound=round%2===0?["viz","vega"]:["vega","viz"]
  order.push(orderThisRound)
  for(const system of orderThisRound) pair[system]=await run(system,round+1)
  assert.equal(pair.viz.metrics.validation.selected,pair.vega.metrics.validation.selected)
  const display={}
  for(const stage of ["first","recolor","brush"]){
    const field=stage+"Image"
    try{
      display[stage]=inspectDisplay(pair.viz[field],pair.vega[field])
    }catch(error){
      for(const system of orderThisRound)writeFileSync(output+`-round-${round+1}-${system}-${stage}.png`,pair[system][field])
      throw error
    }
  }
  parity.push({round:round+1,geometry:"CPU coordinate, radius, count, and final fill reference",...display})
  runs.push(...orderThisRound.map(system=>pair[system].metrics))
}

const systems={}
for(const system of ["viz","vega"]){
  const sessions=runs.filter(run=>run.system===system)
  const operation=key=>sessions.flatMap(run=>run.warm[key])
  systems[system]={
    firstTotalReady:summarize(sessions.map(run=>run.first.totalReadyMs)),
    firstNodeCapture:summarize(sessions.map(run=>run.first.nodeCaptureMs)),
    init:summarize(sessions.map(run=>run.first.initMs)),
    firstRenderer:summarize(sessions.map(run=>run.first.rendererMs)),
    recolorReady:summarize(operation("recolor").map(sample=>sample.readyMs)),
    recolorRenderer:summarize(operation("recolor").map(sample=>sample.rendererMs)),
    brushReady:summarize(operation("brush").map(sample=>sample.readyMs)),
    brushRenderer:summarize(operation("brush").map(sample=>sample.rendererMs)),
  }
}
const vizRuns=runs.filter(run=>run.system==="viz")
for(const run of vizRuns){
  assert.deepEqual(run.identity,vizRuns[0].identity,"The checked chart changed between Viz runs")
  assert.deepEqual(run.adapter,vizRuns[0].adapter,"The WebGPU adapter changed between Viz runs")
}
const report={
  schemaVersion:1, generatedAt:new Date().toISOString(),
  reproduction:{
    protocol:"webgpu-canvas-scatter@1", transport:options.transport,
    harnessSha256:hex(readFileSync(new URL(import.meta.url))),
    workloadSha256:hex(workload),documentSha256:hex(html),
    completion:"webgpu-queue-or-vega-renderer-then-two-animation-frames",
  },
  environment:{
    platform:platform(),release:release(),architecture:arch(),node:process.version,
    cpu:cpus()[0]?.model,logicalCpuCount:cpus().length,hostMemoryBytes:totalmem(),
    devicePixelRatio:1,renderer:"WebGPU (viz), Canvas 2D (Vega)",adapter:vizRuns[0].adapter,overrides:{headful:process.env.VIZ_CHROME_HEADFUL==="1",args:JSON.parse(process.env.VIZ_CHROME_ARGS||"[]")},
  },
  systems:{viz:{engineSha256:hex(engine),wasmSha256:hex(wasm),chart:vizRuns[0].identity},vega:{version:vegaMeta.version,bundleSha256:hex(vega)}},
  fixture:{rows,encoding:"little-endian interleaved f32 x,y",sha256:hex(fixture),bytes:fixture.length,xDomain:[0,1],yDomain:[0,1],geometry},
  rounds,samples,warmup,order,metrics:systems,parity,runs,
}
writeFileSync(output,JSON.stringify(report,null,2)+"\n")
console.log(JSON.stringify({
  output,rows,rounds,samples,parity,summary:Object.fromEntries(Object.entries(systems).map(([system,metrics])=>[
    system,Object.fromEntries(Object.entries(metrics).map(([name,{n,p50Ms,p95Ms}])=>[name,{n,p50Ms,p95Ms}]))
  ]))
},null,2))
