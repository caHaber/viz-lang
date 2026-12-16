// Time an actual stream of input events on a resident chart. To compare two
// schedulers, pass --baseline=PATH/TO/view.js with a compatible createView API.
// Both lanes share the exact runtime, rendered size, data, device and shaders.
import {existsSync,readFileSync} from "node:fs"
import {resolve} from "node:path"
import {createHash} from "node:crypto"
import assert from "node:assert/strict"
import {launchChrome,webGpuAdapter} from "../viz/tests/chrome.mjs"

const getArg=name=>process.argv.slice(2).find(s=>s.startsWith("--"+name+"="))?.slice(name.length+3)
const number=(name,fallback,max)=>{
  const value=Number(getArg(name)??fallback)
  assert.ok(Number.isSafeInteger(value)&&value>=1&&value<=max,`Expected --${name}=1..${max}`)
  return value
}
const samples=number("samples",7,100)
const frames=number("frames",12,120)
const rows=number("rows",65536,1048576)
const baseline=getArg("baseline")
const dir=resolve(getArg("bundle")??"target/viz")
const files=Object.fromEntries(["engine.js","view.js","palettes.js","viz.wasm"].map(name=>[name,readFileSync(resolve(dir,name))]))
for(const file of ["interaction.js","dot-motion.js"])if(existsSync(resolve(dir,file)))files[file]=readFileSync(resolve(dir,file))
if(baseline)files["baseline.js"]=readFileSync(baseline)
const hashes=Object.fromEntries(Object.entries(files).map(([k,b])=>[k,createHash("sha256").update(b).digest("hex")]))
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:760,height:460},deviceScaleFactor:1})
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.route("https://viz.test/**",route=>{
    const name=new URL(route.request().url()).pathname.slice(1)
    if(!name)return route.fulfill({contentType:"text/html",body:'<!doctype html><main style="position:relative;width:640px;height:400px"></main>'})
    if(!Object.hasOwn(files,name))return route.abort()
    return route.fulfill({contentType:name.endsWith(".wasm")?"application/wasm":"text/javascript",body:files[name]})
  })
  await page.goto("https://viz.test/")
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter,"Resident pacing requires a WebGPU adapter")
  assert.ok(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1","Set VIZ_ALLOW_SOFTWARE_GPU=1 to measure software WebGPU")
  const trials=await page.evaluate(async({samples,frames,rows,paired})=>{
    const {createRuntime}=await import("/engine.js")
    const runtime=await createRuntime()
    const device=await runtime.device()
    const root=document.querySelector("main")
    const source="pub chart orbit(a:f64,b:f64,c:f64){missing reject;compute gpu;link {projection x,y;histogram z,32;}rows |> scatter3d(a,b,c);}"
    let seed=36491
    const values=Float32Array.from({length:rows*3},()=>{
      seed=(Math.imul(seed,1664525)+1013904223)>>>0
      return seed/4294967296
    })
    const table=runtime.table(["a","b","c"],values)
    const tick=()=>new Promise(resolve=>requestAnimationFrame(()=>resolve()))
    const map=GPUBuffer.prototype.mapAsync
    const write=GPUQueue.prototype.writeBuffer
    let maps=0,written=0
    GPUBuffer.prototype.mapAsync=function(...args){maps++;return map.apply(this,args)}
    GPUQueue.prototype.writeBuffer=function(buffer,offset,bytes,begin=0,n){
      const size=bytes.BYTES_PER_ELEMENT??1
      written+=n===undefined?bytes.byteLength-begin*size:n*size
      return write.apply(this,arguments)
    }
    const trials=[]
    try{
      for(let sample=-1;sample<samples;sample++){
        const names=paired?["baseline","view"]:["view"]
        if(sample%2)names.reverse()
        for(const lane of names){
          let presented
          const {createView}=await import("/"+lane+".js")
          const model=await runtime.prepareTable(source,"orbit",table)
          const view=await createView(root,runtime,{renderer:"webgpu",labels:false,onChange:s=>presented=s.view})
          view.update(model)
          const overlay=root.querySelector("canvas[role=img]")
          const key=key=>overlay.dispatchEvent(new KeyboardEvent("keydown",{key,cancelable:true}))
          key("p")
          await tick()
          await tick()
          await view.ready()
          const interaction=model.resident.interaction
          const before={...interaction}
          maps=0;written=0
          const start=performance.now()
          let last
          for(let i=0;i<frames;i++){
            last=performance.now()
            view.rotate(.015,.002)
            view.rotate(.035,.001)
            key(i%6<3?"ArrowRight":"ArrowLeft")
            await tick()
          }
          const sent=performance.now()
          // Wait for the last input to reach draw(), including any frame
          // deferred by queue pressure. Submission is distinct from completion.
          while(presented.yaw!==view.view.yaw){
            if(performance.now()-sent>30000)throw Error("Final input dropped")
            await tick()
          }
          const submitted=performance.now()
          await device.queue.onSubmittedWorkDone()
          const end=performance.now()
          const result={sample,lane,inputMs:sent-start,totalMs:end-start,lastInputToDrawMs:submitted-last,lastInputToDoneMs:end-last,
            draws:interaction.render_submissions-before.render_submissions,bins:interaction.histogram_dispatches-before.histogram_dispatches,
            uploadBytes:written,automaticMaps:maps,pacing:view.framePacing??null,pose:presented,filter:view.focus}
          const selection=await view.selection()
          result.counts=selection
          if(sample>=0)trials.push(result)
          view.destroy()
        }
      }
    }finally{
      GPUBuffer.prototype.mapAsync=map
      GPUQueue.prototype.writeBuffer=write
      table.destroy()
    }
    return trials
  },{samples,frames,rows,paired:!!baseline})
  assert.deepEqual(errors,[])
  for(const t of trials){
    assert.ok(t.counts&&t.draws>=1&&t.draws<=frames)
    assert.equal(t.automaticMaps,0)
    for(const key of ["pose","filter","counts"])assert.deepEqual(t[key],trials[0][key])
  }
  const summary={}
  for(const lane of new Set(trials.map(t=>t.lane))){
    const results=trials.filter(t=>t.lane===lane)
    summary[lane]={}
    for(const k of ["inputMs","totalMs","lastInputToDrawMs","lastInputToDoneMs","draws","bins","uploadBytes"]){
      const ordered=results.map(t=>t[k]).sort((a,b)=>a-b)
      assert.ok(ordered.every(Number.isFinite))
      const q=p=>ordered[Math.ceil(p*ordered.length)-1]
      summary[lane][k]={p50:q(.5),p95:q(.95)}
    }
  }
  console.log(JSON.stringify({browser:browser.version(),adapter,hashes,rows,frames,samples,summary,trials},null,2))
}finally{await browser.close()}
