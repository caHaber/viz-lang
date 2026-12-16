// Run from the repository root with browser WebGPU configured:
//   node bench/motion.mjs --wasm target/viz/viz.wasm --rows 256 --samples 9 --out target/motion.json
// Intentional software-adapter runs require VIZ_ALLOW_SOFTWARE_GPU=1.
// Quick smoke: --rows 36 --samples 2
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {existsSync,readFileSync,writeFileSync} from "node:fs"
import {cpus,release} from "node:os"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"

const rawArgs=process.argv.slice(2)
if(rawArgs.includes("--help")){
  console.log("Usage: node bench/motion.mjs [--wasm PATH] [--rows 4..4096] [--samples 1..31] [--out PATH]")
  process.exit(0)
}
const allowed=new Set(["wasm","rows","samples","out"])
const args=new Map()
for(let i=0;i<rawArgs.length;i++){
  const match=/^--([a-z-]+)(?:=(.*))?$/.exec(rawArgs[i])
  assert.ok(match&&allowed.has(match[1])&&!args.has(match[1]),"Unknown or repeated argument "+rawArgs[i])
  const value=match[2]??rawArgs[++i]
  assert.ok(value&&!value.startsWith("--"),"Missing value for --"+match[1])
  args.set(match[1],value)
}
function integer(name,fallback,min,max){
  const value=Number(args.get(name)??fallback)
  assert.ok(Number.isSafeInteger(value)&&value>=min&&value<=max,"Expected --"+name+" "+min+".."+max)
  return value
}
const options={rows:integer("rows",256,4,4096),samples:integer("samples",9,1,31),
  warmups:2,width:640,height:420,durationMs:700,animationFrames:9}
const localChrome=new URL("../viz/tests/chrome.mjs",import.meta.url)
const {launchChrome,webGpuAdapter}=await import(existsSync(localChrome)?localChrome.href:
  pathToFileURL(resolve("viz/tests/chrome.mjs")).href)
const path=resolve(args.get("wasm")??"target/viz/viz.wasm")
const hostModules=["engine.js","dot-motion.js"]
const assets=Object.fromEntries(hostModules.map(name=>[name,readFileSync(new URL("../viz/web/"+name,import.meta.url))]))
assets["viz.wasm"]=readFileSync(path)
const source=`pub chart motion_bench(station: String, x: f64, y: f64) {
    title "Keyed scatter benchmark";
    missing reject;
    interact select by station;
    animate update 700 ms linear;
    scatter(x, y);
}`
const sha=bytes=>createHash("sha256").update(bytes).digest("hex")
const origin="https://motion-bench.viz.test/"
const sum=values=>values.reduce((a,b)=>a+b,0)
function timings(values){
  const sorted=values.toSorted((a,b)=>a-b)
  const middle=Math.floor(sorted.length/2)
  return {samples:sorted.length,median:sorted.length%2?sorted[middle]:(sorted[middle-1]+sorted[middle])/2,
    p95:sorted[Math.ceil(sorted.length*.95)-1]}
}

const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:700,height:480},deviceScaleFactor:1})
  page.setDefaultTimeout(60_000)
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.route(origin+"**",route=>{
    const name=new URL(route.request().url()).pathname.slice(1)
    const headers={"cross-origin-opener-policy":"same-origin","cross-origin-embedder-policy":"require-corp"}
    if(!name)return route.fulfill({headers,contentType:"text/html",body:
      `<!doctype html><body style="margin:0"><canvas width="${options.width}" height="${options.height}"></canvas></body>`})
    if(!Object.hasOwn(assets,name))return route.abort()
    return route.fulfill({headers,contentType:name.endsWith(".wasm")?"application/wasm":"text/javascript",body:assets[name]})
  })
  await page.goto(origin)
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"),
    "A WebGPU adapter is required. Set VIZ_ALLOW_SOFTWARE_GPU=1 for an intentional software-adapter run.")

  const report=await page.evaluate(async({options,source})=>{
    const {camera,createRuntime,webGPU}=await import("/engine.js")
    const {dotOrigins}=await import("/dot-motion.js")
    const runtime=await createRuntime(undefined,{compute:"wasm"})
    const require=(ok,message)=>{if(!ok)throw Error(message)}
    const now=()=>performance.now()
    const count=options.rows,size=[options.width,options.height]
    const side=Math.ceil(Math.sqrt(count))
    const inputs=Array.from({length:count},(_,i)=>[
      "b-"+i,.10+(i%side+.33)*.76/side,.10+(Math.floor(i/side)+.35)*.76/side,
    ])
    const moved=inputs.map(([key,x,y],i)=>[key,x+.05,y+(i%2?.025:-.025)]).reverse()
    const name="motion_bench"
    const checker=runtime.compiler.check(source)
    const memoryBefore=runtime.memoryBytes()
    const t0=now()
    const before={...runtime.bind(source,name,inputs),domains:[[0,1],[0,1]]}
    const next={...runtime.bind(source,name,moved),domains:before.domains}
    const bindMs=now()-t0
    const update=next.interaction?.update
    require(update?.duration_ms===options.durationMs&&update.easing==="linear","Expected the checked linear update declaration")
    require(before.selection_keys?.values.length===count&&next.selection_keys?.values.length===count&&
      next.selection_keys.values.every((key,i)=>key===inputs[count-1-i][0]),"The projected source keys did not preserve the reversed rows")
    const easeStart=now(),probe=runtime.selectionEase(update.easing,.5)
    const firstEasingMs=now()-easeStart
    require(probe===.5,"Checked linear easing changed")
    const device=await runtime.device()
    const rawDeviceErrors=[]
    device.addEventListener("uncapturederror",event=>rawDeviceErrors.push(event.error.message))
    const colors=["#202d85","#a6e6db","#d99e73","#de4500","#161e4a","#d5dbd8","#f7f6f1","#4d5870"]
    const engine=await webGPU(document.querySelector("canvas"),colors,error=>rawDeviceErrors.push(error),runtime)
    const cam=camera(...size,false,{yaw:0,pitch:0,zoom:1})
    const heldBefore=runtime.retainLayout(before,...size)
    const previous=heldBefore.scene
    const lanes={ordinary:[],animated:[]}
    const counters=()=>({writeCalls:0,writeBytes:0,vertexWrites:0,vertexBytes:0,originWrites:0,originBytes:0,
      settingsWrites:0,settingsBytes:0,progressWrites:0,progressBytes:0,submissions:0,maps:0,copyBytes:0,
      renderPasses:0})
    let work
    const watch=(type,key,record)=>{
      const fn=type.prototype[key]
      type.prototype[key]=function(...args){if(work)record(this,...args);return fn.apply(this,args)}
    }
    watch(GPUQueue,"writeBuffer",(_queue,buffer,offset,data,_start,length)=>{
      const bytes=length??data.byteLength
      work.writeCalls++
      work.writeBytes+=bytes
      if(buffer.label==="dot origins"){work.originWrites++;work.originBytes+=bytes}
      else if(["dots","lines","triangles"].includes(buffer.label)){work.vertexWrites++;work.vertexBytes+=bytes}
      else if(offset===160&&bytes===4){work.progressWrites++;work.progressBytes+=bytes}
      else{work.settingsWrites++;work.settingsBytes+=bytes}
    })
    watch(GPUQueue,"submit",()=>work.submissions++)
    watch(GPUCommandEncoder,"beginRenderPass",()=>work.renderPasses++)
    watch(GPUCommandEncoder,"copyBufferToBuffer",(_encoder,_a,_b,_c,_d,bytes)=>{work.copyBytes+=bytes})
    watch(GPUBuffer,"mapAsync",()=>work.maps++)
    const arrays=["triangles","lines","dots"]
    const geometryBytes=scene=>arrays.reduce((total,key)=>total+scene[key].byteLength,0)
    async function geometryDigest(scene){
      return Promise.all(arrays.map(async key=>{
        const digest=await crypto.subtle.digest("SHA-256",scene[key])
        return Array.from(new Uint8Array(digest),n=>n.toString(16).padStart(2,"0")).join("")
      }))
    }
    let finalGeometry
    const previousDots=new Map(previous.hits.map((hit,i)=>[before.selection_keys.values[hit.index],i]))
    try{
      for(let sample=-options.warmups;sample<options.samples;sample++){
        const order=sample%2?["animated","ordinary"]:["ordinary","animated"]
        for(const lane of order){
          const animated=lane==="animated"
          // Re-establish the exact same static prior frame for both lanes.
          engine.draw(previous,cam)
          await engine.ready()
          const start=now()
          const held=runtime.retainLayout(next,...size)
          const scene=held.scene
          const layoutMs=now()-start
          try{
            require(scene.hits.length===count&&scene.dots.length===count*5,"Unexpected destination geometry")
            const matchAt=now()
            if(animated)scene.dotOrigins=dotOrigins(before,previous,next,scene)
            const matchMs=animated?now()-matchAt:0
            const setupMs=layoutMs+matchMs
            if(animated)require(scene.dotOrigins?.length===count*2,"The checked key matcher produced no motion")
            work=counters()
            const draws=animated?options.animationFrames:1
            const frames=[]
            for(let frame=0;frame<draws;frame++){
              const at=animated?frame/(draws-1):1
              const tick=now()
              if(animated)scene.dotProgress=runtime.selectionEase(update.easing,at)
              const begin=now()
              engine.draw(scene,cam)
              const enqueued=now()
              await engine.ready()
              const complete=now()
              frames.push({elapsed_ms:animated?at*options.durationMs:0,easing_ms:animated?begin-tick:0,
                enqueue_ms:enqueued-begin,queue_wait_ms:complete-enqueued,draw_to_complete_ms:complete-begin})
            }
            const serviceMs=now()-start
            const totals=work
            work=null
            const vertexBytes=geometryBytes(scene)
            const originBytes=animated?count*8:0
            const progressBytes=animated?draws*4:0
            require(totals.maps===0&&totals.copyBytes===0,"The benchmark unexpectedly read or copied GPU buffers")
            require(totals.submissions===draws&&totals.renderPasses===draws,"Unexpected render submission count")
            require(totals.vertexBytes===vertexBytes&&totals.vertexWrites===arrays.filter(key=>scene[key].length).length,
              "Vertex data must be uploaded exactly once per destination")
            require(totals.originBytes===originBytes&&totals.originWrites===Number(animated)&&
              totals.progressWrites===(animated?draws:0)&&totals.progressBytes===progressBytes&&
              totals.settingsWrites===1&&totals.settingsBytes===160&&
              totals.writeBytes===vertexBytes+originBytes+progressBytes+160,"Unexpected interpolation upload traffic")
            if(sample===-options.warmups){
              const hashes=await geometryDigest(scene)
              if(finalGeometry)require(vertexBytes===finalGeometry.bytes&&hashes.every((hash,i)=>hash===finalGeometry.sha256[i]),
                "The paired lanes differ in destination geometry")
              else finalGeometry={bytes:vertexBytes,arrays,sha256:hashes}
              if(animated){
                require(scene.dotProgress===1,"The transition did not reach its endpoint")
                for(const [i,hit] of scene.hits.entries()){
                  const key=next.selection_keys.values[hit.index]
                  const j=previousDots.get(key)
                  require(j!==undefined&&scene.dotOrigins[i*2]===previous.dots[j*5]&&
                    scene.dotOrigins[i*2+1]===previous.dots[j*5+1],"A reversed row lost its original keyed dot")
                }
              }
            }
            if(sample>=0)lanes[lane].push({sample,layout_ms:layoutMs,key_match_ms:matchMs,setup_ms:setupMs,
              service_ms:serviceMs,frames,totals,layout_receipt:held.report()})
          }finally{work=null;held.destroy()}
        }
      }
      require(rawDeviceErrors.length===0,rawDeviceErrors.join("\n"))
      return {definition:checker.definitions[name].id,checker:checker.checker,devicePixelRatio,crossOriginIsolated,
        recipe:{bind_ms:bindMs,first_easing_ms:firstEasingMs,wasm_memory_before_bytes:memoryBefore,
          wasm_memory_after_bytes:runtime.memoryBytes(),prior_layout:heldBefore.report(),
          destination_geometry:finalGeometry,source_rows:count,destination_rows:count},
        lanes}
    }finally{
      heldBefore.destroy()
      engine.destroy()
      runtime.destroy()
    }
  },{options,source})
  assert.deepEqual(errors,[])
  const lanes=Object.fromEntries(Object.entries(report.lanes).map(([lane,samples])=>[lane,{
    setup_ms:timings(samples.map(s=>s.setup_ms)),
    retained_layout_ms:timings(samples.map(s=>s.layout_ms)),
    key_match_ms:timings(samples.map(s=>s.key_match_ms)),
    per_draw_enqueue_ms:timings(samples.flatMap(s=>s.frames.map(f=>f.enqueue_ms))),
    per_draw_queue_wait_ms:timings(samples.flatMap(s=>s.frames.map(f=>f.queue_wait_ms))),
    per_draw_to_completion_ms:timings(samples.flatMap(s=>s.frames.map(f=>f.draw_to_complete_ms))),
    sample_total_enqueue_ms:timings(samples.map(s=>sum(s.frames.map(f=>f.enqueue_ms)))),
    sample_total_queue_wait_ms:timings(samples.map(s=>sum(s.frames.map(f=>f.queue_wait_ms)))),
    sample_easing_ms:timings(samples.map(s=>sum(s.frames.map(f=>f.easing_ms)))),
    sample_service_ms:timings(samples.map(s=>s.service_ms)),
    work:Object.fromEntries(Object.keys(samples[0].totals).map(key=>[key,sum(samples.map(s=>s.totals[key]))])),
    raw:samples,
  }]))
  const result=JSON.stringify({
    format:"viz-keyed-motion-benchmark@1",chrome:browser.version(),node:process.version,
    machine:{architecture:process.arch,cpu:cpus()[0]?.model,kernel:release()},
    options,adapter,definition:report.definition,checker:report.checker,devicePixelRatio:report.devicePixelRatio,
    crossOriginIsolated:report.crossOriginIsolated,recipe:report.recipe,
    artifact:{bytes:assets["viz.wasm"].length,sha256:sha(assets["viz.wasm"]),source_sha256:sha(source),
      host_sha256:Object.fromEntries(hostModules.map(name=>[name,sha(assets[name])]))},
    method:{
      workloads:"Ordinary draws one final scatter. Animated draws nine samples of a checked 700 ms linear transition. The same keyed stations reverse row order and move in both lanes.",
      timing:"Alternating paired order, two warmups per lane and explicit GPU queue completion after each draw. The nominal timeline is sampled directly, with no real-time waits or compositor latency.",
      setup:"A fresh retained Wasm destination layout per sample. Matching is host-side and uses checked string keys.",
      traffic:"Observed WebGPU writeBuffer calls and bytes, submissions and passes. These counts describe device work without measuring energy.",
      readback:"Zero buffer maps and buffer-copy bytes are enforced in both lanes. Wasm geometry copies are reported separately in each layout receipt.",
    },
    lanes,
  },null,2)+"\n"
  if(args.has("out"))writeFileSync(resolve(args.get("out")),result)
  else process.stdout.write(result)
}finally{await browser.close()}
