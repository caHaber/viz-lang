// From the repository root:
//   Set VIZ_CHROME_PATH if Chrome is outside the system search path.
//   node bench/interaction.mjs --wasm=target/viz/viz.wasm > target/interaction.json
// Fast smoke: --samples=2 --layout-samples=2 --rows=18 --large-rows=128
// Layout only: --layout-only
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import {cpus,release} from "node:os"
import {resolve} from "node:path"
import {launchChrome} from "../viz/tests/chrome.mjs"

const args=process.argv.slice(2)
const arg=name=>args.find(value=>value.startsWith("--"+name+"="))?.slice(name.length+3)
function integer(name,fallback,min,max){
  const n=Number(arg(name)??fallback)
  assert.ok(Number.isSafeInteger(n)&&n>=min&&n<=max,"Expected --"+name+"="+min+".."+max)
  return n
}
const options={
  samples:integer("samples",7,1,21),
  layoutSamples:integer("layout-samples",7,1,21),
  rows:integer("rows",34,10,4096),
  largeRows:integer("large-rows",20000,10,30000),
  durationMs:integer("duration-ms",240,80,400),
  layoutOnly:args.includes("--layout-only"),
  warmups:2,
  width:640,height:420,
}
const path=resolve(arg("wasm")??"target/viz/viz.wasm")
const files=Object.fromEntries(["engine.js","view.js","interaction.js","palettes.js"]
  .map(name=>[name,readFileSync(new URL("../viz/web/"+name,import.meta.url))]))
files["viz.wasm"]=readFileSync(path)
const origin="https://interaction-bench.viz.test/"
const browser=await launchChrome()
const sha=bytes=>createHash("sha256").update(bytes).digest("hex")
function timings(values){
  if(!values.length)return null
  const sorted=values.toSorted((a,b)=>a-b)
  const middle=Math.floor(sorted.length/2)
  return {samples:sorted.length,median:sorted.length%2?sorted[middle]:(sorted[middle-1]+sorted[middle])/2,
    p95:sorted[Math.ceil(sorted.length*.95)-1]}
}
try{
  const page=await browser.newPage({viewport:{width:760,height:530},deviceScaleFactor:1,reducedMotion:"no-preference"})
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.route(origin+"**",route=>{
    const name=new URL(route.request().url()).pathname.slice(1)
    const headers={"cross-origin-opener-policy":"same-origin","cross-origin-embedder-policy":"require-corp"}
    if(!name)return route.fulfill({headers,contentType:"text/html",body:
      '<!doctype html><main style="margin:0;width:'+options.width+'px;height:'+options.height+'px"></main>'})
    if(!Object.hasOwn(files,name))return route.abort()
    return route.fulfill({headers,contentType:name.endsWith(".wasm")?"application/wasm":"text/javascript",body:files[name]})
  })
  await page.goto(origin)
  const browserConfig=await page.evaluate(async options=>{
    const {createRuntime}=await import("./engine.js")
    const {createView}=await import("./view.js")
    const runtime=await createRuntime(undefined,{compute:"wasm"})
    const root=document.querySelector("main")
    const input=n=>Array.from({length:n},(_,i)=>[i,Math.sin(i*.071)+.46*Math.cos(i*.213)+(i%17)*.014])
    const anchors=(rows,notes)=>Array.from({length:notes},(_,i)=>Math.floor((i+1)*rows/(notes+1)))
    const name="bench_trace"
    function source(rows,notes,motion=false){
      return `pub chart ${name}(x:f64,y:f64) {
        title "Interaction workload"; axes "Sample", "Amplitude"; missing reject;
        ${anchors(rows,notes).map((index,i)=>`callout "Landmark ${i+1}" at mark(0,${index});`).join("\n")}
        ${motion?`interact select; callout "Selected observation" at selection;
          animate selection ${options.durationMs} ms smoothstep;`:""}
        line(x,y);
      }`
    }
    const counts={layouts:0,baseDraws:0,overlayTicks:0,easingCalls:0,selectionChanges:0}
    const difference=(after,before)=>Object.fromEntries(Object.keys(after).filter(name=>typeof after[name]==="number").map(name=>[name,after[name]-before[name]]))
    let view,model,values,pulse
    const beforeBytes=runtime.memoryBytes()
    const measured={...runtime,
      layout(...args){counts.layouts++;return runtime.layout(...args)},
      retainLayout(...args){
        counts.layouts++
        const held=runtime.retainLayout(...args)
        return {get scene(){return held.scene},
          layout(...size){counts.layouts++;return held.layout(...size)},
          report:held.report,destroy:held.destroy}
      },
      selectionEase(...args){counts.easingCalls++;return runtime.selectionEase(...args)},
    }
    const animationFrame=window.requestAnimationFrame.bind(window)
    window.requestAnimationFrame=callback=>animationFrame(now=>{
      const draws=counts.baseDraws,ticks=counts.overlayTicks
      const start=performance.now()
      callback(now)
      if(pulse&&counts.overlayTicks>ticks&&counts.baseDraws===draws)
        pulse.push({frameTimeMs:now,callbackCpuMs:performance.now()-start})
    })
    const tick=()=>new Promise(done=>requestAnimationFrame(done))
    const requireWork=(condition,message)=>{if(!condition)throw Error(message)}
    if(!options.layoutOnly){
      values=input(options.rows)
      model=await runtime.prepare(source(options.rows,2,true),name,values)
      runtime.selectionEase("smoothstep",.25)
      view=await createView(root,measured,{renderer:"canvas",onChange(){counts.baseDraws++},
        onSelect(){counts.selectionChanges++},onError(error){throw error}})
      const layer=root.querySelector("canvas[tabindex]").getContext("2d")
      const clearRect=layer.clearRect.bind(layer)
      layer.clearRect=(...args)=>{counts.overlayTicks++;return clearRect(...args)}
      view.update(model)
      await view.ready()
      await tick();await tick()
      requireWork(view.scene.hits.length===options.rows&&view.scene.callouts.length===2,"Unexpected motion geometry")
    }
    const afterMotionSetupBytes=runtime.memoryBytes()
    const motionLayout=view?.layoutReport??null
    const checker=runtime.compiler.check(source(options.rows,0)).checker

    async function animate(lane,sample){
      const from=0,via=Math.floor(options.rows/2),to=options.rows-1
      view.clearSelection()
      requireWork(view.selectMark(from),"Cannot pin start mark")
      await tick()
      const before={...counts}
      pulse=[]
      let interrupted=null
      const start=performance.now()
      if(lane==="layout-update")view.update({...model})
      requireWork(view.selectMark(lane==="interrupt"?via:to),"Cannot pin requested mark")
      const initialTriggerMs=performance.now()-start
      let retargetTriggerMs=null
      if(lane==="interrupt"){
        await tick();await tick()
        interrupted=view.selectionAnimating
        const at=performance.now()
        requireWork(view.selectMark(to),"Cannot pin interruption target")
        retargetTriggerMs=performance.now()-at
      }
      while(view.selectionAnimating){
        if(performance.now()-start>5000)throw Error("Stopped benchmark after five seconds without selection completion")
        await tick()
      }
      const settledMs=performance.now()-start
      const frames=pulse
      pulse=null
      const activity=difference(counts,before)
      requireWork(view.selectedMark?.series===0&&view.selectedMark?.index===to&&
        Object.is(view.selectedMark.value[1],values[to][1]),"Selection identity changed between lanes")
      const relayout=lane==="layout-update"
      requireWork(activity.layouts===Number(relayout)&&activity.baseDraws===Number(relayout),"Unexpected base work for "+lane)
      if(lane==="reduced-motion"||relayout)requireWork(!activity.easingCalls,"Reduced motion requested easing")
      return {sample,initialTriggerMs,retargetTriggerMs,settledMs,interrupted,activity,frames,
        frameIntervalsMs:frames.slice(1).map((frame,i)=>frame.frameTimeMs-frames[i].frameTimeMs)}
    }

    async function geometry(scene){
      const digest=bytes=>crypto.subtle.digest("SHA-256",bytes).then(result=>
        Array.from(new Uint8Array(result),n=>n.toString(16).padStart(2,"0")).join(""))
      return Promise.all([scene.triangles,scene.lines,scene.dots].map(digest))
    }
    async function staticLayouts(){
      const groups=[]
      for(const rows of [options.rows,options.largeRows]){
        const data=input(rows)
        const cases=[]
        for(const notes of [0,2,8])
          cases.push({notes,model:await runtime.prepare(source(rows,notes),name,data),samples:[]})
        let expected
        for(let sample=-options.warmups;sample<options.layoutSamples;sample++){
          for(const lane of sample%2?[...cases].reverse():cases){
            const start=performance.now()
            const held=runtime.retainLayout(lane.model,options.width,options.height)
            const setupMs=performance.now()-start
            try{
              const first=held.scene, setup=held.report()
              const shape=`${first.hits.length}/${first.lines.length}/${first.triangles.length}/${first.dots.length}`
              requireWork(first.hits.length===rows&&(first.callouts?.length??0)===lane.notes,"Invalid static workload")
              if(sample===-options.warmups){
                const signature=JSON.stringify(await geometry(first))
                if(expected==null)expected={signature,shape}
                requireWork(expected.signature===signature&&expected.shape===shape,"Static notes changed rendered geometry")
              }
              const changed=performance.now()
              const resized=held.layout(options.width-32,options.height-20)
              const resizeMs=performance.now()-changed
              requireWork(resized.hits.length===rows&&(resized.callouts?.length??0)===lane.notes,"Invalid resized static workload")
              if(sample>=0)lane.samples.push({sample,setupMs,resizeMs,setup,resize:difference(held.report(),setup)})
            }finally{held.destroy()}
          }
        }
        groups.push({rows,geometry:expected,cases:cases.map(({notes,samples})=>({notes,samples})),
          wasmMemoryBytes:runtime.memoryBytes()})
      }
      return groups
    }

    window.runInteractionBench={
      async phase(lanes){
        const result=Object.fromEntries(lanes.map(lane=>[lane,[]]))
        for(let sample=-options.warmups;sample<options.samples;sample++){
          for(const lane of sample%2?[...lanes].reverse():lanes){
            const value=await animate(lane,sample)
            if(sample>=0)result[lane].push(value)
          }
        }
        return result
      },
      staticLayouts,
      close(){view?.destroy();runtime.destroy()},
    }
    return {checker,crossOriginIsolated,devicePixelRatio,beforeBytes,afterMotionSetupBytes,
      renderer:view?.renderer??null,motionLayout}
  },options)

  let rawMotion={},rawLayout
  try{
    if(!options.layoutOnly){
      rawMotion=await page.evaluate(()=>runInteractionBench.phase(["transition","interrupt"]))
      await page.emulateMedia({reducedMotion:"reduce"})
      await page.waitForFunction(()=>matchMedia("(prefers-reduced-motion: reduce)").matches)
      Object.assign(rawMotion,await page.evaluate(()=>runInteractionBench.phase(["reduced-motion","layout-update"])))
    }
    rawLayout=await page.evaluate(()=>runInteractionBench.staticLayouts())
  }finally{await page.evaluate(()=>runInteractionBench.close())}
  assert.deepEqual(errors,[])
  const motion=Object.fromEntries(Object.entries(rawMotion).map(([lane,raw])=>[lane,{
    initialTriggerMs:timings(raw.map(s=>s.initialTriggerMs)),
    retargetTriggerMs:timings(raw.flatMap(s=>s.retargetTriggerMs==null?[]:[s.retargetTriggerMs])),
    settledMs:timings(raw.map(s=>s.settledMs)),
    overlayRafCallbackCpuMs:timings(raw.flatMap(s=>s.frames.map(r=>r.callbackCpuMs))),
    overlayRafIntervalMs:timings(raw.flatMap(s=>s.frameIntervalsMs)),
    totals:Object.fromEntries(Object.keys(raw[0].activity).map(key=>[key,raw.reduce((n,s)=>n+s.activity[key],0)])),
    actualInterruptions:raw.filter(s=>s.interrupted).length,
    raw,
  }]))
  for(const group of rawLayout)for(const lane of group.cases){
    lane.setupMs=timings(lane.samples.map(s=>s.setupMs))
    lane.resizeMs=timings(lane.samples.map(s=>s.resizeMs))
  }
  console.log(JSON.stringify({
    format:"viz-interaction-benchmark@1",chrome:browser.version(),node:process.version,
    machine:{architecture:process.arch,cpu:cpus()[0]?.model,kernel:release()},
    options,...browserConfig,artifact:{bytes:files["viz.wasm"].length,sha256:sha(files["viz.wasm"]),
      hostSha256:Object.fromEntries(Object.entries(files).filter(([name])=>name.endsWith(".js")).map(([name,bytes])=>[name,sha(bytes)]))},
    measurements:{
      initialTriggerMs:"synchronous selection entry; layout-update includes replacing the model and pinning the same target",
      settledMs:"wall clock observed via real rAF; includes configured animation duration and display scheduling",
      overlayRafCallbackCpuMs:"host callback elapsed time; includes scalar Wasm and Canvas API work, excludes compositor/GPU completion",
      overlayTicks:"calls clearing the annotation canvas; includes synchronous paints and terminal rAF",
      easingCalls:"invocations of the checked, cached scalar export; counts exclude one explicit warmup",
      wasmMemoryBytes:"linear memory capacity, including earlier allocations; retained scene charges and transfer bytes come from Wasm receipts",
    },
    motion,staticLayouts:rawLayout,
  },null,2))
}finally{await browser.close()}
