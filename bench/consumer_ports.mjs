// Run from the checkout root using a matching Wasm and an admitted WebGPU adapter.
// node bench/consumer_ports.mjs --wasm target/viz/viz.wasm --samples 7 --out target/consumer-ports.json
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync,writeFileSync} from "node:fs"
import {cpus,release} from "node:os"
import {resolve} from "node:path"
import {pathToFileURL} from "node:url"
import {parseArgs} from "node:util"

const {values}=parseArgs({options:{
  samples:{type:"string",default:"7"},warmup:{type:"string",default:"2"},
  repeats:{type:"string",default:"1024"},wasm:{type:"string"},
  out:{type:"string"},help:{type:"boolean"},
}})
if(values.help){
  console.log("node bench/consumer_ports.mjs [--wasm FILE] [--samples 7] [--warmup 2] [--repeats 1024] [--out FILE]")
  process.exit(0)
}
const bounded=(key,min,max)=>{
  const n=Number(values[key])
  assert.ok(Number.isSafeInteger(n)&&n>=min&&n<=max,`--${key} must be in ${min}..${max}`)
  return n
}
const samples=bounded("samples",1,100),warmups=bounded("warmup",1,20),repeats=bounded("repeats",1,4096)
const digest=value=>createHash("sha256").update(value).digest("hex")
const root=resolve(".")
const {launchChrome,webGpuAdapter}=await import(pathToFileURL(resolve(root,"viz/tests/chrome.mjs")).href)
const wasm=readFileSync(resolve(values.wasm??process.env.VIZ_WASM??"target/viz/viz.wasm"))
const modules=["engine","view","interaction","dot-motion","palettes","stream","compact","histogram-chart"]
const assets=new Map(modules.map(name=>{
  const file=name+".js",path="viz/web/"+file
  return [file,readFileSync(resolve(root,path))]
}))
const thermal=()=>{
  try{return Number(readFileSync("/sys/class/thermal/thermal_zone0/temp","utf8").trim())/1000}
  catch{return null}
}

const source=`chart cloud(x:f64,y:f64,z:f64) {
  compute gpu; missing reject;
  link { projection x, y; histogram z, 4; }
  scatter3d(x,y,z);
}`
const consumer=expression=>`chart reported_share(bin:f64,bins:f64,total:f64,selected:f64) {
  compute gpu; missing reject;
  scatter((bin + 0.5) / bins, ${expression}) when total > 0.0;
}`
const original=consumer("selected / total"),revised=consumer("(selected / total) * 0.5")
const pattern=[[0,0,0],[.25,.5,.25],[.25,.5,.3125],[.75,.5,.25],[.125,.5,.375],[.875,.5,.375],[1,1,1]]
const startTemperature=thermal()
const browser=await launchChrome()
try{
  const page=await browser.newPage({viewport:{width:940,height:810},deviceScaleFactor:1})
  const pageErrors=[]
  page.on("pageerror",error=>pageErrors.push(error.message))
  await page.route("https://ports-bench.test/**",route=>{
    const path=new URL(route.request().url()).pathname.slice(1)
    if(!path)return route.fulfill({contentType:"text/html",body:"<!doctype html><main></main>"})
    if(path==="viz.wasm")return route.fulfill({contentType:"application/wasm",body:wasm})
    if(assets.has(path))return route.fulfill({contentType:"text/javascript",body:assets.get(path)})
    return route.abort()
  })
  await page.goto("https://ports-bench.test/")
  const adapter=await webGpuAdapter(page)
  assert.ok(adapter&&(!adapter.software||process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"),
    "WebGPU adapter required. Set VIZ_ALLOW_SOFTWARE_GPU=1 to admit software WebGPU explicitly.")
  const observation=await page.evaluate(async({source,original,revised,pattern,repeats,samples,warmups})=>{
    const {createRuntime}=await import("/engine.js")
    const {createView}=await import("/view.js")
    const name="reported_share",ports=["histogram","density-line"]
    const rows=Array.from({length:pattern.length*repeats},(_,i)=>pattern[i%pattern.length])
    const brush=[0,0,.5,1],slice=[.25,.5]
    const selectedRange={min:[0,0,0],max:[1,1,1]},line={column:8},peerLine={row:16}
    const runtime=await createRuntime()
    const device=await runtime.device()
    const failures=[],restore=[]
    device.addEventListener("uncapturederror",event=>failures.push(event.error.message))
    const same=(actual,expected,label)=>{
      if(JSON.stringify(actual)!==JSON.stringify(expected))throw Error(label+
        " expected "+JSON.stringify(expected)+" got "+JSON.stringify(actual))
    }
    const approximate=(value,expected,label)=>{
      if(!Number.isFinite(value)||Math.abs(value-expected)>1e-6)throw Error(label+" expected "+expected+" got "+value)
    }
    const capture=()=>({start:performance.now(),submit:[],submitCalls:[],fences:[],
      computePasses:0,draws:0,writes:[],allocations:[],maps:0,copyBytes:0})
    let phase=null
    function instrument(proto,key,observe){
      const method=proto[key]
      proto[key]=function(...args){return observe.call(this,method,args)}
      restore.push(()=>{proto[key]=method})
    }
    instrument(GPUQueue.prototype,"submit",function(method,args){
      const begin=performance.now()
      const result=method.apply(this,args)
      if(phase&&this===device.queue){
        const now=performance.now()
        phase.submit.push(now-phase.start)
        phase.submitCalls.push(now-begin)
      }
      return result
    })
    instrument(GPUQueue.prototype,"onSubmittedWorkDone",function(method,args){
      const result=method.apply(this,args)
      if(phase&&this===device.queue&&phase.submit.length){
        const sample=phase
        const observed=result.then(()=>performance.now()-sample.start)
        observed.catch(()=>{})
        sample.fences.push(observed)
      }
      return result
    })
    function count(proto,key,observe){
      instrument(proto,key,function(method,args){
        const result=method.apply(this,args)
        if(phase)observe(phase,args)
        return result
      })
    }
    count(GPUQueue.prototype,"writeBuffer",(sample,[buffer,,data,offset=0,size])=>{
      const stride=data.BYTES_PER_ELEMENT??1
      sample.writes.push({label:buffer.label,bytes:(size??data.byteLength/stride-offset)*stride})
    })
    count(GPUDevice.prototype,"createBuffer",(sample,[{label,size}])=>sample.allocations.push({label,bytes:size}))
    for(const key of ["dispatchWorkgroups","dispatchWorkgroupsIndirect"])
      count(GPUComputePassEncoder.prototype,key,sample=>sample.computePasses++)
    for(const key of ["draw","drawIndirect","drawIndexed","drawIndexedIndirect"])
      count(GPURenderPassEncoder.prototype,key,sample=>sample.draws++)
    count(GPUCommandEncoder.prototype,"copyBufferToBuffer",(sample,args)=>sample.copyBytes+=args[4])
    count(GPUBuffer.prototype,"mapAsync",sample=>sample.maps++)

    const checked=runtime.compiler.check(source)
    const report={checker:checked.checker,producer:checked.definitions.cloud.id,paths:{}}
    const selected=port=>port==="density-line"?line:undefined
    const oldPort=(destination,cross)=>cross?ports.find(port=>port!==destination):destination
    const producerCounts=chart=>{const state=chart.resident.interaction;return [
      state.render_submissions,state.histogram_dispatches,state.density_dispatches]}
    const memory=(chart)=>{const {views,replacement,...bytes}=runtime.histogramCharts(chart);return bytes}
    const portOf=handle=>handle.state().densityLine?"density-line":"histogram"
    async function reject(operation){
      try{await operation()}catch(error){
        if(error.code!=="E_STALE")throw error
        return error
      }
      throw Error("A stale attachment was accepted")
    }
    async function inspect(handle,bin,total,count,x,y){
      const read=await handle.inspect({bin,counts:true,expected:handle.state().revision})
      same([read.guard,read.total,read.selected,read.bytes],[0,total,count,32],"explicit typed count")
      approximate(read.marks[0][0],x,"inspected x")
      approximate(read.marks[0][1],y,"inspected share")
      return {bin,total,selected:count,point:read.marks[0].slice(0,2),bytes:read.bytes}
    }
    async function scenario(counted){
      const section=document.querySelector("main").appendChild(document.createElement("section"))
      const root=section.appendChild(document.createElement("div"))
      root.style.cssText="width:640px;height:420px"
      const canvas=()=>Object.assign(section.appendChild(document.createElement("canvas")),{width:192,height:160})
      const slotCanvases=[canvas(),canvas()],otherCanvas=canvas()
      const sourceChart=await runtime.prepare(source,"cloud",rows,[],{resident:true})
      const graph=counted?await runtime.prepareLinkedCompaction(sourceChart):null
      const chart=graph?await graph.select(selectedRange):sourceChart
      const view=await createView(root,runtime,{renderer:"webgpu",labels:false,onError:error=>failures.push(error.message)})
      const recipe=(consumer,port)=>runtime.compiler.histogramChart(source,"cloud",rows.length,
        {source:consumer,name,counted,port})
      const recipes=Object.fromEntries(ports.map(port=>[port,{original:recipe(original,port),revised:recipe(revised,port)}]))
      for(const [port,set] of Object.entries(recipes)){
        for(const r of Object.values(set))same([r.port,r.producerRows,r.producerCounted,r.automaticReadbackBytes],
          [port==="histogram"?null:port,rows.length,counted,0],"checked producer recipe")
        if(set.original.id===set.revised.id)throw Error("The two calculations share a consumer identity")
      }
      const options=(port,variant,canvas)=>({source:variant==="original"?original:revised,
        name,canvas,line:selected(port),expectedId:recipes[port][variant].id})
      let child,peer,active=0
      async function replace(port,variant){
        const expected=child.state().revision
        const prior=child
        child=await runtime.replaceLinkedChart(chart,{...options(port,variant,slotCanvases[1-active]),expected})
        active=1-active
        return {expected,prior}
      }
      try{
        view.update(chart)
        view.setProjection("density")
        await view.ready()
        child=await runtime.attachHistogramChart(chart,options("histogram","original",slotCanvases[0]))
        peer=await runtime.attachHistogramChart(chart,{canvas:otherCanvas,slot:"secondary",line:peerLine})
        view.brush(brush)
        view.slice(slice)
        view.redraw()
        await view.ready()
        const path={recipes:Object.fromEntries(ports.map(port=>[port,Object.fromEntries(
          Object.entries(recipes[port]).map(([k,v])=>[k,{id:v.id,definition:v.definition,bins:v.bins,
            storageBytes:v.storageBytes,settingsBytes:176,selectorBytes:v.densityLine?.selectorBytes??0}]))])),
          setup:{sourceTransfers:structuredClone(sourceChart.execution.transfers),
            workspace:graph?.residency()??null,initialConsumerMemory:memory(chart)},
          rangeSelection:graph?.residency().selection??null,results:{},explicitReads:{},rejections:{}}

        for(const [p,destination] of ports.entries()){
          const rounds={cross_port:[],same_port:[]}
          for(let i=0;i<warmups+samples;i++){
            const order=(i+p)%2?["same_port","cross_port"]:["cross_port","same_port"]
            for(const lane of order){
              const from=oldPort(destination,lane==="cross_port")
              await replace(from,"original")
              const before=producerCounts(chart),beforeMemory=memory(chart),untouched=peer.state()
              phase=capture()
              const transaction=await replace(destination,"revised")
              const returnedMs=performance.now()-phase.start
              const sample=phase
              const fences=await Promise.all(sample.fences)
              phase=null
              const state=child.state(),receipt=child.replacement()
              const selectorBytes=destination==="density-line"?4:0
              same([receipt.status,receipt.fromPort,receipt.toPort],["committed",from,destination],"published destination")
              same(receipt.previousRevision,transaction.expected,"replacement request revision")
              same(receipt.revision,state.revision,"published revision")
              same([state.revision.producer,state.revision.range,state.revision.histogram],
                [transaction.expected.producer,transaction.expected.range,transaction.expected.histogram],"producer revision")
              if(!transaction.prior.state().closed||state.revision.attachment===transaction.expected.attachment)
                throw Error("Old attachment remained live")
              same(child.plan().id,recipes[destination].revised.id,"replacement definition")
              same(peer.state(),untouched,"untouched peer state")
              same(producerCounts(chart),before,"producer reran during replacement")
              same([sample.submit.length,sample.computePasses,sample.draws,fences.length,sample.maps,sample.copyBytes],
                [1,3,1,1,0,0],"observed replacement traffic")
              same(sample.writes.map(write=>write.bytes),selectorBytes?[4,176]:[176],"ordered buffer writes")
              same(sample.allocations.length,selectorBytes?5:4,"candidate buffer count")
              same(receipt.work,{submissions:1,computePasses:3,draws:1,settingsUploadBytes:176,
                automaticReadbackBytes:0,selectorUploadBytes:selectorBytes,completedSubmissions:1},"guarded receipt")
              same(receipt.before,beforeMemory,"before memory")
              same(receipt.after,memory(chart),"after memory")
              same(receipt.peakLogicalBytes,sample.allocations.reduce((sum,item)=>sum+item.bytes,0),"candidate logical bytes")
              same(receipt.peakColorBytes,state.colorBytes,"candidate color bytes")
              same(receipt.peakAdditionalBytes,beforeMemory.additionalPeakBytes+state.additionalPeakBytes,"co-resident child bytes")
              const shared=["sharedHistogramBytes","sharedDensityBytes","sharedDomainBytes"]
                .reduce((sum,key)=>sum+Math.max(receipt.before[key],receipt.after[key]),0)
              same(receipt.peakReferencedBytes,receipt.peakAdditionalBytes+shared,"deduplicated shared source bytes")
              const {replacement:activeReplacement}=runtime.histogramCharts(chart)
              same([activeReplacement.logicalBytes,activeReplacement.colorBytes],[0,0],"only committed canvases remain")
              if(i>=warmups)rounds[lane].push({
                pair:i-warmups,from,destination,startToSubmitMs:sample.submit[0],submitCallMs:sample.submitCalls[0],
                submitToFenceMs:fences[0]-sample.submit[0],startToFenceMs:fences[0],returnedMs,
                device:{submissions:1,computePasses:sample.computePasses,draws:sample.draws,writes:sample.writes,
                  allocations:sample.allocations,copiedBytes:sample.copyBytes,maps:sample.maps},receipt,
              })
            }
          }
          path.results[destination]=rounds
          // The two paths share a destination recipe. Check the actual bin
          // and peer once per destination, outside the timing samples.
          phase=capture()
          const read=destination==="histogram"?
            await inspect(child,1,5*repeats,3*repeats,.375,.3):
            await inspect(child,16,2*repeats,2*repeats,16.5/32,.5)
          const other=await inspect(peer,8,2*repeats,2*repeats,8.5/32,1)
          same([phase.maps,phase.copyBytes,phase.submit.length],[2,64,2],"explicit inspection traffic")
          path.explicitReads[destination]={primary:read,peer:other,maps:phase.maps,copyBytes:phase.copyBytes,submissions:2}
          phase=null
        }

        const unmodified=child.state(),before=peer.state()
        const stale={...unmodified.revision,attachment:unmodified.revision.attachment-1}
        phase=capture()
        const refused=await reject(()=>runtime.replaceLinkedChart(chart,{
          ...options("histogram","revised",slotCanvases[1-active]),expected:stale,
        }))
        same([phase.submit.length,phase.allocations.length,phase.writes.length,phase.maps,phase.copyBytes],
          [0,0,0,0,0],"stale input device work")
        phase=null
        path.rejections.beforeSubmit={code:refused.code,submitted:0,writes:0,maps:0}
        same(child.state(),unmodified,"refused slot remained live")

        const queue=device.queue,realFence=queue.onSubmittedWorkDone
        let enter,release
        const entered=new Promise(resolve=>{enter=resolve}),gate=new Promise(resolve=>{release=resolve})
        queue.onSubmittedWorkDone=function(...args){
          delete queue.onSubmittedWorkDone
          enter()
          return Promise.all([realFence.apply(this,args),gate]).then(()=>undefined)
        }
        const staged=runtime.replaceLinkedChart(chart,{
          ...options("histogram","revised",slotCanvases[1-active]),expected:unmodified.revision,
        })
        const rejection=reject(()=>staged)
        let changed
        try{
          await Promise.race([entered,rejection.then(()=>{throw Error("Candidate never submitted")})])
          same(portOf(child),"density-line","the old slot stayed installed while waiting")
          await child.setLine({column:24})
          changed=child.state().revision
        }finally{
          delete queue.onSubmittedWorkDone
          release()
        }
        const refusedAtFence=await rejection
        same(refusedAtFence.replacement.work,{submissions:1,computePasses:3,draws:1,settingsUploadBytes:176,
          automaticReadbackBytes:0,selectorUploadBytes:0,completedSubmissions:1},"refused post-fence receipt")
        same(child.state().revision,changed,"retained selector revision")
        same(peer.state(),before,"peer after refused candidate")
        path.rejections.afterFence={code:refusedAtFence.code,receipt:refusedAtFence.replacement,retainedRevision:changed}
        return path
      }finally{
        phase=null
        view.destroy()
        graph?.destroy()
        if(graph)sourceChart.resident.destroy()
        section.remove()
      }
    }

    try{
      report.paths.direct=await scenario(false)
      report.paths.compacted=await scenario(true)
      same(failures,[],"device errors")
      return {...report,inputRows:rows.length,rowsPerPattern:pattern.length,repeats,brush,slice,
        peerLine,densityLine:line,producerCssViewport:[640,420],childViewport:[192,160]}
    }finally{
      phase=null
      runtime.destroy()
      for(const reset of restore.reverse())reset()
    }
  },{source,original,revised,pattern,repeats,samples,warmups})

  assert.deepEqual(pageErrors,[])
  const timingKeys=["startToSubmitMs","submitCallMs","submitToFenceMs","startToFenceMs","returnedMs"]
  const stats=raw_ms=>{
    const sorted=raw_ms.toSorted((a,b)=>a-b)
    return {p50_ms:sorted[Math.ceil(sorted.length*.50)-1],p95_ms:sorted[Math.ceil(sorted.length*.95)-1],raw_ms}
  }
  for(const path of Object.values(observation.paths)){
    for(const lanes of Object.values(path.results)){
      for(const [key,raw] of Object.entries(lanes))lanes[key]={samples:raw,
        timing:Object.fromEntries(timingKeys.map(metric=>[metric,stats(raw.map(sample=>sample[metric]))]))}
      lanes.pairedCrossMinusSameMs=Object.fromEntries(timingKeys.map(metric=>[metric,stats(
        lanes.cross_port.samples.map((sample,i)=>sample[metric]-lanes.same_port.samples[i][metric]))]))
    }
  }
  const report={schema:"viz-lang:consumer-ports-bench@1",samples,warmups,adapter,chrome:browser.version(),
    host:{arch:process.arch,node:process.version,cpu:cpus()[0]?.model??null,kernel:release(),
      thermalZone0Celsius:{start:startTemperature,end:thermal()}},
    artifacts:{wasmSha256:digest(wasm),hostSha256:Object.fromEntries([...assets].map(([name,bytes])=>[name,digest(bytes)])),
      producerSha256:digest(source),consumerSha256:{original:digest(original),revised:digest(revised)},
      inputPatternSha256:digest(JSON.stringify(pattern))},
    ...observation,
    measurement:{
      workload:"Two producer paths and two destination ports. For each destination, alternate same-port and cross-port attempts; both install the same checked calculation and selector. The previous attachment is restored outside the timed interval. The compacted path explicitly selects the full synthetic box and draws the same active brush and slice.",
      time:"Wall clock from replacement request. Submit is observed on the device queue. Completion is the replacement's own onSubmittedWorkDone callback; timings include JS/browser scheduling and do not measure GPU-only execution or display paint.",
      bytes:"Observed queue writes and buffer allocations by label. Setup is reported separately. Receipts distinguish shared resident payload, temporary child buffers and browser-owned presentation. Explicit inspection and stale probes are outside the timing samples.",
    }}
  const json=JSON.stringify(report,null,2)+"\n"
  if(values.out)writeFileSync(values.out,json)
  else process.stdout.write(json)
}finally{await browser.close()}
