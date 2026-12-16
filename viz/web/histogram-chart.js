// Optional second chart. The checked Wasm recipe supplies every GPU program.
// Only its producer's linked renderer can encode it or advance the revision.
import {scopedStreamGpu} from "./stream.js"

const histogramCanvases=new WeakSet()
const histogramDevices=new WeakMap()
function checkedLine(line){
  const keys=line&&typeof line==="object"?Object.keys(line):[]
  const key=keys[0],index=line?.[key]
  if(keys.length!==1||(key!=="row"&&key!=="column")||!Number.isSafeInteger(index)||index<0||index>=32)
    throw RangeError("Expected a density row or column from 0 through 31")
  return {key,index,word:index+(key==="column"?32:0)}
}

export async function createHistogramOutput({recipe,canvas,origin,compute,line,attempt,onDestroy}){
  const signal=attempt?.controller.signal
  signal?.throwIfAborted()
  const {resident:live,readActivity}=origin
  const {device,domain:source}=live
  const {kernel,transportWgsl,traceWgsl,...plan}=recipe
  const {bins,packedBytes,marksBytes,domainBytes,storageBytes}=plan
  const density=plan.densityLine
  let selection=density?checkedLine(line):null
  const producerPort=density&&origin.densityPort()
  const counters=density?producerPort?.state.buffer:live.bins
  if(density&&(!producerPort?.active||producerPort.state.range!==(live.revision??null)||
    plan.port!=="density-line"||density.abi!=="viz-lang:linked-density-line@1"||
    density.side!==32||density.bytes!==8216||density.statusOffset!==16||density.allOffset!==24||
    density.selectedOffset!==4120||density.selectorBytes!==4||
    density.shaderHash!==producerPort.recipe.shaderHash||
    density.selectionDefinitionId!==producerPort.recipe.selectionDefinitionId))
    throw Error("Draw checked projection density before attaching a density line chart")

  if(!origin.valid()||plan.abi!=="viz-lang:linked-histogram-chart@1"||
      plan.producerKernel!==origin.kernel||plan.producerCounted!==origin.counted||
      plan.producerRows!==origin.rows||plan.producerHistogramHash!==live.linkedHistogram.shaderHash||
      bins!==(density?density.side:live.links.bins)||plan.axis!==live.links.histogram||
      plan.projectionAxes.length!==2||!plan.projectionAxes.every((v,i)=>v===live.links.projection[i])||
      plan.consumerKernel!==kernel.id||kernel.columns!==4||kernel.marks!==1||
      packedBytes!==16*bins||marksBytes!==16*bins||domainBytes!==32||
      storageBytes!==packedBytes+marksBytes+domainBytes||plan.renderVertices!==bins*6||
      plan.projectWorkgroups!==Math.ceil(bins/kernel.workgroup)||
      counters.size!==(density?density.bytes:(4+2*bins)*4)||source.size<32||plan.automaticReadbackBytes||plan.uploadBytes)
    throw Error("Incompatible checked histogram chart or producer")
  const format=navigator.gpu.getPreferredCanvasFormat()
  const context=canvas?.getContext?.("webgpu")
  if(!context||histogramCanvases.has(canvas)||context.getConfiguration?.())
    throw Error("Give the histogram chart its own unused WebGPU canvas")
  const available=()=>canvas.width>=128&&canvas.height>=128&&
    Math.max(canvas.width,canvas.height)<=device.limits.maxTextureDimension2D
  if(!available())throw RangeError("Histogram chart needs a 128 × 128 or larger device-compatible canvas")
  histogramCanvases.add(canvas)
  let packed,marks,domain,settings,selector,pack,project,guard,draw,group
  let closed=false,configured=false,current=null,last,suspended=null
  let lineRevision=0,sentSelector,pendingLine,move
  const selectorWord=new Uint32Array(1)
  const attachment=origin.attachment=(origin.attachment??0)+1
  const activity={updates:0,dispatches:0,draws:0,uniformWrites:0,uniformUploadBytes:0,
    inspectionBytes:0,inspectionSubmissions:0,inspectionStagingLiveBytes:0,inspectionStagingPeakBytes:0,
    additionalSubmissions:0,automaticReadbackBytes:0,selectorWrites:0,selectorUploadBytes:0,
    mapsRequested:0,mapsCompleted:0,inspectionCompletedBytes:0}
  const shared={sharedHistogramBytes:density?0:counters.size,sharedDensityBytes:density?counters.size:0,
    sharedDomainBytes:source.size}
  const inputs=new Float32Array(44)
  const words=new Uint32Array(inputs.buffer)
  const buffers=[]
  let candidateBytes=0
  const {STORAGE,COPY_SRC,COPY_DST,MAP_READ,UNIFORM}=GPUBufferUsage
  function buffer(label,size,usage=STORAGE){
    const handle=device.createBuffer({label:"Histogram chart "+label,size,usage})
    buffers.push(handle)
    candidateBytes+=size
    attempt?.resources(candidateBytes,0,shared)
    return handle
  }
  const bindings=(pipeline,buffers)=>device.createBindGroup({
    layout:pipeline.getBindGroupLayout(0),
    entries:buffers.map(([binding,buffer])=>({binding,resource:{buffer}})),
  })
  function stage(module,entryPoint,buffers,groups=1){
    const label="Histogram chart "+entryPoint
    const pipeline=device.createComputePipeline({label,layout:"auto",compute:{module,entryPoint}})
    const group=bindings(pipeline,buffers)
    return encoder=>{
      const pass=encoder.beginComputePass({label})
      pass.setPipeline(pipeline)
      pass.setBindGroup(0,group)
      pass.dispatchWorkgroups(groups)
      pass.end()
    }
  }
  function destroy(){
    if(closed)return
    closed=true
    current=null
    signal?.removeEventListener("abort",destroy)
    attempt?.resources(0,0)
    for(const handle of buffers)handle.destroy()
    if(configured)context.unconfigure()
    histogramCanvases.delete(canvas)
    histogramDevices.get(device)?.delete(destroy)
    onDestroy()
  }
  signal?.addEventListener("abort",destroy,{once:true})
  try{
    await compute.streamOperation(async active=>{
      signal?.throwIfAborted()
      if(device!==active||!origin.valid())throw Error("Histogram producer device is unavailable")
      await scopedStreamGpu(device,()=>{
        const shader=(label,code)=>device.createShaderModule({label,code})
        const transport=shader("Histogram chart transport",transportWgsl)
        packed=buffer("packed bins",packedBytes,STORAGE|COPY_SRC)
        marks=buffer("projected marks",marksBytes,STORAGE|COPY_SRC)
        domain=buffer("guard domain",domainBytes,STORAGE|COPY_SRC)
        settings=buffer("settings",inputs.byteLength,UNIFORM|COPY_DST)
        const packBindings=[[0,counters],[1,packed]],guardBindings=[[0,counters],[2,marks],[3,source],[4,domain]]
        if(density){
          selector=buffer("density line selector",density.selectorBytes,UNIFORM|COPY_DST)
          packBindings.push([5,selector])
          guardBindings.push([5,selector])
        }
        pack=stage(transport,"pack_histogram",packBindings)
        project=stage(shader("Histogram chart "+plan.chart,kernel.wgsl),"main",
          [[0,packed],[1,marks]],plan.projectWorkgroups)
        guard=stage(transport,"guard_histogram",guardBindings)
        const module=shader("Histogram scatter",traceWgsl)
        draw=device.createRenderPipeline({label:"Checked histogram chart",layout:"auto",
          primitive:{topology:"triangle-list"},vertex:{module,entryPoint:"surface"},
          fragment:{module,entryPoint:"pigment",targets:[{format}]}})
        group=bindings(draw,[[0,marks],[1,domain],[2,settings]])
        context.configure({device,format,alphaMode:"premultiplied"})
        configured=true
      })
    })
    signal?.throwIfAborted()
    if(!origin.valid())throw Error("Histogram producer was released")
  }catch(error){destroy();throw error}
  if(!histogramDevices.has(device)){
    const surfaces=new Set()
    histogramDevices.set(device,surfaces)
    device.lost.then(()=>{for(const release of surfaces)release()})
  }
  histogramDevices.get(device).add(destroy)
  function densityReady(){
    const port=origin.densityPort()
    return port===producerPort&&port.active&&port.state.version>0&&port.state.range===(live.revision??null)
  }
  function revision(){
    return current&&origin.valid()&&current.histogram===live.distribution.revision&&
      current.range===(live.revision??0)&&(!density||(densityReady()&&
        current.density===producerPort.state.version&&current.line===lineRevision))?current:null
  }
  function suspend(reason){
    current=null
    suspended=reason
  }
  // The scatter uses TRACE_WGSL's CSS pixel margins. The transparent target
  // is independent of the linked view and retains its last presented frame.
  function encode(encoder,{reduce,densityPort,densityUpdate},palette){
    if(!origin.valid()||closed)return null
    if(density&&densityPort!==producerPort){
      suspend("density-inactive")
      return null
    }
    if(!available()){
      suspend("viewport")
      return null
    }
    const update=(density?densityUpdate:reduce)||!revision()
    const width=canvas.clientWidth||canvas.width,height=canvas.clientHeight||canvas.height
    inputs[0]=Math.max(128,width)
    inputs[1]=Math.max(128,height)
    inputs.set(palette,8)
    words.set([bins,2,0,0],40)
    const uniform=!last||words.some((v,i)=>last.words[i]!==v)
    if(!update&&!uniform&&last.width===canvas.width&&last.height===canvas.height)return null
    let view
    try{view=context.getCurrentTexture().createView()}
    catch{ suspend("viewport");return null }
    if(attempt&&!attempt.receipt)attempt.resources(candidateBytes,canvas.width*canvas.height*4,shared)
    if(density&&sentSelector!==selection.word){
      selectorWord[0]=selection.word
      device.queue.writeBuffer(selector,0,selectorWord)
      sentSelector=selection.word
      activity.selectorWrites++
      activity.selectorUploadBytes+=selectorWord.byteLength
    }
    if(update){
      pack(encoder)
      project(encoder)
      guard(encoder)
    }
    if(uniform){
      device.queue.writeBuffer(settings,0,words)
      activity.uniformWrites++
      activity.uniformUploadBytes+=words.byteLength
    }
    const pass=encoder.beginRenderPass({label:"Draw checked histogram chart",
      colorAttachments:[{view,clearValue:[0,0,0,0],
        loadOp:"clear",storeOp:"store"}]})
    pass.setPipeline(draw)
    pass.setBindGroup(0,group)
    pass.draw(plan.renderVertices)
    pass.end()
    return {width:canvas.width,height:canvas.height,cssWidth:width,cssHeight:height,update,words:uniform?words.slice():last.words}
  }
  function submitted(frame){
    last=frame
    suspended=null
    if(frame.update){
      current={producer:origin.producer,histogram:live.distribution.revision,range:live.revision??0,attachment}
      if(density)Object.assign(current,{density:producerPort.state.version,line:lineRevision})
      activity.updates++
      activity.dispatches+=3
    }
    activity.draws++
  }
  function lineState(){
    if(!selection)return {}
    const {key,index}=selection,column=key==="column"
    return {densityLine:{[key]:index},lineExtent:[index/32,(index+1)/32],
      varyingAxis:plan.projectionAxes[column?1:0],fixedAxis:plan.projectionAxes[column?0:1]}
  }
  function state(){
    const key=revision()
    const color=last?last.width*last.height*4:0,selectorBytes=density?.selectorBytes??0
    return {...activity,...lineState(),closed,suspended,revision:key?{...key}:null,
      ...shared,storageBytes:closed?0:storageBytes,settingsBytes:closed?0:inputs.byteLength,
      selectorBytes:closed?0:selectorBytes,colorBytes:closed?0:color,
      additionalPeakBytes:closed?0:storageBytes+inputs.byteLength+selectorBytes+color}
  }
  async function setLine(line){
    if(!density)throw Error("This chart does not consume a density line")
    pendingLine=checkedLine(line)
    if(move)return move
    const queued=compute.streamOperation(active=>{
      const next=pendingLine
      pendingLine=undefined
      move=undefined
      if(closed||!origin.valid()||active!==device)throw Error("Density line producer was released")
      if(next.word===selection.word)return false
      selection=next
      lineRevision++
      if(!densityReady()||!last){
        suspend("density-inactive")
        return false
      }
      const encoder=device.createCommandEncoder({label:"Move density line chart"})
      const frame=encode(encoder,{densityPort:producerPort},inputs.subarray(8,40))
      if(!frame)return false
      device.queue.submit([encoder.finish()])
      submitted(frame)
      activity.additionalSubmissions++
      return true
    })
    move=queued
    try{return await queued}
    finally{if(move===queued){move=undefined;pendingLine=undefined}}
  }
  async function inspect({bin=null,counts=false,expected=null}={}){
    const key=revision()
    if(!key)throw Error("Draw the current histogram chart before inspection")
    if(expected&&Object.keys(key).some(k=>expected[k]!==key[k]))
      throw Error("Histogram chart inspection requires its current revision")
    if(bin!==null&&(!Number.isSafeInteger(bin)||bin<0||bin>=bins))
      throw RangeError("Expected a zero-based histogram bin")
    if(typeof counts!=="boolean"||(counts&&bin===null))throw TypeError("Request counts for one bin")
    const startBin=bin??0,rows=bin===null?bins:1
    const bytes=8+rows*16+(counts?8:0)
    const snapshot=device.createBuffer({label:"Inspect histogram chart",size:bytes,usage:MAP_READ|COPY_DST})
    const reports=readActivity?[activity,readActivity]:[activity]
    for(const report of reports){
      report.inspectionStagingLiveBytes+=bytes
      report.inspectionStagingPeakBytes=Math.max(report.inspectionStagingPeakBytes,report.inspectionStagingLiveBytes)
    }
    try{
      const encoder=device.createCommandEncoder({label:"Explicit histogram chart inspection"})
      encoder.copyBufferToBuffer(domain,12,snapshot,0,4)
      encoder.copyBufferToBuffer(domain,28,snapshot,4,4)
      encoder.copyBufferToBuffer(marks,startBin*16,snapshot,8,rows*16)
      if(counts)encoder.copyBufferToBuffer(packed,startBin*16+8,snapshot,24,8)
      device.queue.submit([encoder.finish()])
      if(readActivity){readActivity.inspectionSubmissions++;readActivity.mapsRequested++}
      activity.inspectionSubmissions++
      activity.mapsRequested++
      activity.inspectionBytes+=bytes
      live.transfers.inspection+=bytes
      await snapshot.mapAsync(GPUMapMode.READ)
      if(readActivity)readActivity.mapsCompleted++
      activity.mapsCompleted++
      activity.inspectionCompletedBytes+=bytes
      if(revision()!==key)return null
      const data=new Float32Array(snapshot.getMappedRange())
      const [plotted,guard]=data
      const output={revision:{...key},...lineState(),guard,plotted,startBin,bytes,marks:[]}
      if(!guard&&plotted)for(let i=0;i<rows;i++)output.marks.push(Array.from(data.subarray(2+i*4,6+i*4)))
      if(!guard&&counts){output.total=data[6];output.selected=data[7]}
      return output
    }catch(error){if(revision()!==key)return null;throw error}
    finally{snapshot.destroy();for(const report of reports)report.inspectionStagingLiveBytes-=bytes}
  }
  async function drawReplacement(previous,requireCurrent){
    const {frame,completion}=await compute.streamOperation(async active=>{
      signal.throwIfAborted()
      requireCurrent()
      if(closed||active!==device)throw Error("Histogram producer device is unavailable")
      if(density&&!densityReady())throw Error("The replacement density line needs a current projection")
      let frame,completion
      try{
        await scopedStreamGpu(device,()=>{
          const encoder=device.createCommandEncoder({label:"Replace checked histogram chart"})
          frame=encode(encoder,density?{densityPort:producerPort}:{},previous.palette())
          if(!frame)throw Error("The replacement histogram canvas is unavailable")
          device.queue.submit([encoder.finish()])
          attempt.work.submissions++
          attempt.work.computePasses+=frame.update?3:0
          attempt.work.draws++
          completion=device.queue.onSubmittedWorkDone()
          completion.catch(()=>{})
        })
      }finally{
        attempt.work.settingsUploadBytes=activity.uniformUploadBytes
        if(attempt.ports)attempt.work.selectorUploadBytes=activity.selectorUploadBytes
      }
      return {frame,completion}
    })
    signal.throwIfAborted()
    let cancel
    try{
      await Promise.race([completion,new Promise((_,reject)=>{
        cancel=()=>reject(signal.reason)
        signal.addEventListener("abort",cancel,{once:true})
      })])
      if(attempt.ports)attempt.work.completedSubmissions++
    }finally{signal.removeEventListener("abort",cancel)}
    signal.throwIfAborted()
    requireCurrent()
    if(closed)throw Error("Histogram replacement was released before presentation")
    if(density&&!densityReady())throw Error("The replacement density line is no longer current")
    if(frame.width!==canvas.width||frame.height!==canvas.height||
      frame.cssWidth!==(canvas.clientWidth||canvas.width)||frame.cssHeight!==(canvas.clientHeight||canvas.height))
      throw Error("The replacement canvas resized during validation. Apply again at the new size.")
    submitted(frame)
    activity.additionalSubmissions++
    signal.removeEventListener("abort",destroy)
  }
  const handle=Object.freeze({state,inspect,destroy,setLine,plan:()=>structuredClone(plan),
    replacement:()=>attempt?.receipt??null})
  return {handle,encode,submitted,destroy,drawReplacement,densityLine:!!density,
    selectorPending:()=>!!pendingLine&&pendingLine.word!==selection?.word,
    palette:()=>inputs.slice(8,40),suspendDensity(){if(density)suspend("density-inactive")}}
}
