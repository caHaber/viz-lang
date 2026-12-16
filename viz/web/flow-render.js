import {flowBox,flowTrailSlots} from "./flow-data.js"

function sizeCanvas(canvas,limit=1100){
  const w=Math.max(1,canvas.clientWidth),h=Math.max(1,canvas.clientHeight)
  const ratio=Math.min(devicePixelRatio||1,2,limit/Math.max(w,h))
  const width=Math.max(1,Math.round(w*ratio)),height=Math.max(1,Math.round(h*ratio))
  if(canvas.width!==width)canvas.width=width
  if(canvas.height!==height)canvas.height=height
  return {box:flowBox(w,h),w,h,ratio}
}

export async function createFlowGpu(canvas,runtime,program,count,onFailure,history=flowTrailSlots){
  const recipe=program.transport
  if(recipe?.abi!=="viz-lang:flow-transport@1")throw Error("Checked flow transport is unavailable")
  if(!Number.isInteger(count)||count<1||count>recipe.max_particle_steps||
    !Number.isInteger(history)||history<2||history>256)throw Error("Flow particle or history count is out of range.")
  const device=await runtime.device()
  const {frame_bytes,clock_bytes,point_bytes,guard_bytes}=recipe
  const ringBytes=count*history*point_bytes
  const workgroups=Math.ceil(count/recipe.workgroup_size)
  const limits=device.limits
  if(ringBytes>Math.min(limits.maxBufferSize,limits.maxStorageBufferBindingSize)||
    workgroups>limits.maxComputeWorkgroupsPerDimension||clock_bytes>limits.maxUniformBufferBindingSize||
    limits.maxUniformBuffersPerShaderStage<2)
    throw Error("The flow history or clock exceeds this device’s limits.")
  const batchLimit=Math.min(recipe.max_batch_steps,Math.max(1,Math.floor(recipe.max_particle_steps/count)))
  const format=navigator.gpu.getPreferredCanvasFormat()
  const context=canvas.getContext("webgpu")
  if(!context)throw Error("WebGPU canvas unavailable")
  context.configure({device,format,alphaMode:"opaque"})
  const create=(label,size,usage)=>device.createBuffer({label,size,usage})
  const uniform=GPUBufferUsage.UNIFORM|GPUBufferUsage.COPY_DST
  const storage=GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_SRC|GPUBufferUsage.COPY_DST
  const buffers={}
  let closed=false
  let stepPipeline,linePipeline,headPipeline,stepGroup,drawGroup
  try{
    buffers.frame=create("Flow frame settings",frame_bytes,uniform)
    buffers.clock=create("Flow clock batch",clock_bytes,uniform)
    buffers.ring=create("Resident circular trajectories",ringBytes,storage)
    buffers.faults=create("Flow guard count",guard_bytes,storage)
    const module=device.createShaderModule({label:"Checked flow transport",code:recipe.wgsl})
    const drawLayout=device.createBindGroupLayout({entries:recipe.draw_bindings.map(([binding,name])=>({
      binding,visibility:GPUShaderStage.VERTEX,buffer:{type:name==="frame"?"uniform":"read-only-storage"},
    }))})
    const renderLayout=device.createPipelineLayout({bindGroupLayouts:[drawLayout]})
    const draw=(entryPoint,topology)=>device.createRenderPipelineAsync({layout:renderLayout,
      vertex:{module,entryPoint},
      fragment:{module,entryPoint:recipe.fragment_entry,targets:[{format,blend:{
        color:{srcFactor:"src-alpha",dstFactor:"one",operation:"add"},
        alpha:{srcFactor:"zero",dstFactor:"one",operation:"add"},
      }}]},primitive:{topology}})
    ;[stepPipeline,linePipeline,headPipeline]=await Promise.all([
      device.createComputePipelineAsync({layout:"auto",compute:{module,entryPoint:recipe.advance_entry}}),
      draw(recipe.browser_trail_entry,"line-list"),draw(recipe.browser_head_entry,"point-list"),
    ])
    const group=(layout,bindings)=>device.createBindGroup({layout,
      entries:bindings.map(([binding,name])=>({binding,resource:{buffer:buffers[name]}})),
    })
    stepGroup=group(stepPipeline.getBindGroupLayout(0),recipe.advance_bindings)
    drawGroup=group(drawLayout,recipe.draw_bindings)
  }catch(error){
    Object.values(buffers).forEach(buffer=>buffer.destroy())
    context.unconfigure()
    throw error
  }
  const settings=new ArrayBuffer(frame_bytes),words=new Uint32Array(settings),floats=new Float32Array(settings)
  const stats={transport:recipe.abi,shaderHash:recipe.shader_hash,storageBytes:ringBytes+guard_bytes,
    uniformBytes:frame_bytes+clock_bytes,seedUpload:0,uniformUpload:0,clockUpload:0,frameUpload:0,
    inspection:0,particleInspection:0,guardInspection:0,batches:0,submissions:0}
  let clock,elapsed=0
  function write(tick,steps,box,w,h){
    words.set([count,history,tick%history,steps])
    floats.set([box.width/w,box.height/h,Math.min(tick+steps,history-1),0],4)
    device.queue.writeBuffer(buffers.frame,0,settings)
    stats.uniformUpload+=frame_bytes
    stats.frameUpload+=frame_bytes
    if(steps){
      const samples=clock.subarray(2*tick,2*(tick+steps))
      device.queue.writeBuffer(buffers.clock,0,samples)
      stats.uniformUpload+=samples.byteLength
      stats.clockUpload+=samples.byteLength
    }
  }
  function dispatch(encoder){
    const pass=encoder.beginComputePass()
    pass.setPipeline(stepPipeline);pass.setBindGroup(0,stepGroup)
    pass.dispatchWorkgroups(workgroups);pass.end()
    stats.batches++
  }
  function submit(encoder){
    device.queue.submit([encoder.finish()])
    stats.submissions++
  }
  async function inspect(buffer,offset,size,Type,kind){
    const read=create("Explicit flow inspection",size,GPUBufferUsage.COPY_DST|GPUBufferUsage.MAP_READ)
    try{
      const encoder=device.createCommandEncoder()
      encoder.copyBufferToBuffer(buffer,offset,read,0,size)
      submit(encoder)
      stats.inspection+=size
      stats[kind]+=size
      await read.mapAsync(GPUMapMode.READ)
      const data=Array.from(new Type(read.getMappedRange()))
      read.unmap()
      return data
    }finally{read.destroy()}
  }
  device.lost.then(info=>{if(!closed)onFailure(info.message||"WebGPU device lost")})
  device.addEventListener("uncapturederror",error)
  function error(event){
    if(closed)return
    event.preventDefault()
    onFailure(event.error.message)
  }
  return {
    name:"WebGPU",
    count,stats,
    reset(input,clocks){
      if(input.length!==2*count||!(clocks instanceof Float32Array)||clocks.length<2||clocks.length%2)
        throw Error("Checked flow seeds or clock are out of range.")
      const packed=new Float32Array(count*point_bytes/4)
      for(let i=0;i<count;i++){
        packed[4*i]=input[2*i]
        packed[4*i+1]=input[2*i+1]
        packed[4*i+3]=1
      }
      device.queue.writeBuffer(buffers.ring,0,packed)
      stats.seedUpload+=packed.byteLength
      const encoder=device.createCommandEncoder()
      encoder.clearBuffer(buffers.faults)
      submit(encoder)
      clock=clocks
      elapsed=0
    },
    async draw(tick,steps){
      if(!clock||tick!==elapsed||steps<0||2*(tick+steps)>clock.length)
        throw Error("Flow advance exceeds the checked release clock.")
      const {box,w,h}=sizeCanvas(canvas)
      const start=performance.now(),end=tick+steps
      let remaining=steps
      while(remaining>batchLimit){
        const encoder=device.createCommandEncoder()
        write(tick,batchLimit,box,w,h)
        dispatch(encoder)
        submit(encoder)
        tick+=batchLimit
        remaining-=batchLimit
      }
      write(tick,remaining,box,w,h)
      const encoder=device.createCommandEncoder()
      if(remaining)dispatch(encoder)
      const pass=encoder.beginRenderPass({colorAttachments:[{
        view:context.getCurrentTexture().createView(),clearValue:{r:.025,g:.05,b:.085,a:1},loadOp:"clear",storeOp:"store",
      }]})
      pass.setBindGroup(0,drawGroup)
      const segments=Math.min(end,history-1)
      if(segments){pass.setPipeline(linePipeline);pass.draw(segments*2,count)}
      pass.setPipeline(headPipeline);pass.draw(1,count)
      pass.end()
      submit(encoder)
      elapsed=end
      await device.queue.onSubmittedWorkDone()
      return performance.now()-start
    },
    inspect(index,age=0){
      if(!Number.isInteger(index)||index<0||index>=count||!Number.isInteger(age)||
        age<0||age>Math.min(elapsed,history-1))
        throw Error("Seed or history index is out of range.")
      const slot=(elapsed+history-age)%history
      return inspect(buffers.ring,point_bytes*(slot*count+index),point_bytes,Float32Array,"particleInspection")
    },
    async inspectGuard(){
      const [failures]=await inspect(buffers.faults,0,guard_bytes,Uint32Array,"guardInspection")
      return failures
    },
    destroy(){
      closed=true
      device.removeEventListener("uncapturederror",error)
      Object.values(buffers).forEach(buffer=>buffer.destroy())
      context.unconfigure()
    },
  }
}
