import {scopedStreamGpu} from "./stream.js"

function bindings(device,layout,resources){
  return device.createBindGroup({layout,entries:resources.map((resource,binding)=>({binding,resource}))})
}

export async function createVolumeColumnGpu(canvas,lease,checked){
  const {plan,axis_positions,wgsl,trace}=checked
  const {texture,device}=lease
  const size=plan.source.metadata.dimensions
  const max=Math.max(...size)
  if(!lease.valid()||plan.abi!=="viz-lang:volume-column@1"||plan.source.grid!==lease.grid||
    texture.format!=="r32float"||texture.width!==size[0]||texture.height!==size[1]||
    texture.depthOrArrayLayers!==size[2]||plan.axis_bytes!==axis_positions.length*4||
    plan.values_bytes!==max*4||plan.marks_bytes!==max*16||plan.selector_bytes!==16||
    plan.range_bytes!==16||plan.domain_bytes!==32||plan.automatic_readback_bytes)
    throw Error("Incompatible checked volume column texture or plan")
  const context=canvas.getContext("webgpu")
  if(!context)throw Error("Volume column needs its own WebGPU canvas")
  const limits=device.limits
  if(limits.maxComputeWorkgroupSizeX<64||limits.maxComputeInvocationsPerWorkgroup<64||
    limits.maxStorageBuffersPerShaderStage<4||limits.maxBindingsPerBindGroup<6||
    plan.marks_bytes>Math.min(limits.maxBufferSize,limits.maxStorageBufferBindingSize))
    throw Error("Volume column exceeds device limits")
  const available=()=>canvas.width>=128&&canvas.height>=128&&
    Math.max(canvas.width,canvas.height)<=Math.min(4096,limits.maxTextureDimension2D)&&canvas.width*canvas.height<=4194304
  const format="rgba8unorm"
  const {STORAGE,UNIFORM,COPY_DST,MAP_READ,COPY_SRC}=GPUBufferUsage
  const owned=[]
  const activity={passes:0,draws:0,submits:0,cursor_updates:0,axis_upload_bytes:0,
    selector_upload_bytes:0,settings_upload_bytes:0,inspection_bytes:0,automatic_readback_bytes:0}
  let selector,domain,raw,settings,sample,group,render,drawGroup,closed=false,configured=false,frame,latest
  let generation=0
  function buffer(label,size,usage){
    const handle=device.createBuffer({label:"Volume column "+label,size,usage})
    owned.push(handle)
    return handle
  }
  function destroy(){
    if(closed)return
    closed=true
    frame=latest=undefined
    for(const handle of owned)handle.destroy()
    if(configured)context.unconfigure()
  }
  try{
    await scopedStreamGpu(device,()=>{
      selector=buffer("selector",32,UNIFORM|COPY_DST)
      const positions=buffer("physical axis positions",plan.axis_bytes,STORAGE|COPY_DST)
      const marks=buffer("projected marks",plan.marks_bytes,STORAGE)
      domain=buffer("checked domain",plan.domain_bytes,STORAGE|COPY_SRC)
      raw=buffer("original sample words",plan.values_bytes,STORAGE|COPY_SRC)
      settings=buffer("view settings",176,UNIFORM|COPY_DST)
      const module=device.createShaderModule({code:wgsl,label:"Checked volume column extraction"})
      const compute=GPUShaderStage.COMPUTE
      const storage=type=>({visibility:compute,buffer:{type}})
      const specs=[
        {visibility:compute,texture:{sampleType:"unfilterable-float",viewDimension:"3d"}},
        storage("uniform"),storage("read-only-storage"),storage("storage"),storage("storage"),storage("storage"),
      ]
      const layout=device.createBindGroupLayout({entries:specs.map((spec,binding)=>({binding,...spec}))})
      sample=device.createComputePipeline({layout:device.createPipelineLayout({bindGroupLayouts:[layout]}),
        compute:{module,entryPoint:"sample_column"}})
      group=bindings(device,layout,[texture.createView(),...[selector,positions,marks,raw,domain].map(buffer=>({buffer}))])
      const traceModule=device.createShaderModule({code:trace,label:"Checked physical profile trace"})
      render=device.createRenderPipeline({layout:"auto",primitive:{topology:"triangle-list"},
        vertex:{module:traceModule,entryPoint:"surface"},
        fragment:{module:traceModule,entryPoint:"pigment",targets:[{format}]}})
      drawGroup=bindings(device,render.getBindGroupLayout(0),[marks,domain,settings].map(buffer=>({buffer})))
      context.configure({device,format,alphaMode:"premultiplied"})
      configured=true
      device.queue.writeBuffer(positions,0,Float32Array.from(axis_positions))
      device.queue.writeBuffer(selector,16,Float32Array.from([...plan.source.range,0,0]))
      activity.axis_upload_bytes=plan.axis_bytes
      activity.settings_upload_bytes=plan.range_bytes
    })
    if(!lease.valid())throw Error("Volume column producer was released")
  }catch(error){destroy();throw error}

  function select(request){
    if(closed||!lease.valid())throw Error("Volume column producer was released")
    const selection=checked.select(request)
    if(!available())return {selection,suspended:true}
    const width=canvas.width,height=canvas.height
    const changed=frame?.selection.id!==selection.id
    const resize=frame?.width!==width||frame?.height!==height
    if(!changed&&!resize){
      if(latest?.selected_row!==selection.selected_row)activity.cursor_updates++
      latest=selection
      return {selection,revision:frame.generation,reused:true}
    }
    const encoder=device.createCommandEncoder({label:"Checked volume column"})
    if(changed){
      device.queue.writeBuffer(selector,0,Uint32Array.from([...selection.voxel,selection.axis]))
      activity.selector_upload_bytes+=plan.selector_bytes
      const pass=encoder.beginComputePass({label:"Sample the admitted texture column"})
      pass.setPipeline(sample)
      pass.setBindGroup(0,group)
      pass.dispatchWorkgroups(1)
      pass.end()
      activity.passes++
    }
    if(resize){
      const values=new Float32Array(44),words=new Uint32Array(values.buffer)
      values.set([width,height,1,0])
      values.set([1,0,1,0],4)
      values.set([.125,.176,.522,1],8)
      words.set([max,1,0,0],40)
      device.queue.writeBuffer(settings,0,values)
      activity.settings_upload_bytes+=values.byteLength
    }
    const pass=encoder.beginRenderPass({label:"Draw checked volume column",
      colorAttachments:[{view:context.getCurrentTexture().createView(),clearValue:[0,0,0,0],
        loadOp:"clear",storeOp:"store"}]})
    pass.setPipeline(render)
    pass.setBindGroup(0,drawGroup)
    pass.draw((selection.samples-1)*6)
    pass.end()
    device.queue.submit([encoder.finish()])
    activity.draws++
    activity.submits++
    latest=selection
    frame={selection,width,height,generation:changed?++generation:frame.generation}
    return {selection,revision:frame.generation,reused:!changed}
  }

  async function inspect({index=null,expected=null}={}){
    if(closed||!lease.valid()||!frame||(expected!==null&&expected!==frame.generation))
      throw Error("Volume column inspection requires the current rendered selection")
    const pinned=frame.generation,selection=latest
    if(index!==null&&(!Number.isInteger(index)||index<0||index>=selection.samples))
      throw Error("Volume column sample index is out of range")
    const start=index??0,length=index===null?selection.samples:1,bytes=4+length*4
    const staging=buffer("explicit inspection",bytes,COPY_DST|MAP_READ)
    owned.pop()
    try{
      const encoder=device.createCommandEncoder({label:"Inspect checked volume column"})
      encoder.copyBufferToBuffer(domain,28,staging,0,4)
      encoder.copyBufferToBuffer(raw,start*4,staging,4,length*4)
      device.queue.submit([encoder.finish()])
      await staging.mapAsync(GPUMapMode.READ)
      activity.inspection_bytes+=bytes
      if(closed||!lease.valid()||frame?.generation!==pinned)return null
      const words=new Uint32Array(staging.getMappedRange())
      const status=new Float32Array(words.buffer,0,1)[0]
      return {identity:selection.id,revision:pinned,status,start_row:start,
        words:status?[]:Array.from(words.subarray(1)),readback_bytes:bytes}
    }catch(error){
      if(closed||!lease.valid()||frame?.generation!==pinned)return null
      throw error
    }finally{staging.destroy()}
  }

  function state(){
    const logical=plan.axis_bytes+plan.selector_bytes+plan.range_bytes+
      plan.marks_bytes+plan.values_bytes+plan.domain_bytes+176
    const color_bytes=frame?frame.width*frame.height*4:0
    return {...activity,plan,revision:frame?.generation??null,seal:lease.grid,selection:latest??null,
      logical_bytes:closed?0:logical+color_bytes,color_bytes:closed?0:color_bytes}
  }
  return {select,inspect,destroy,state}
}

const names=["X","Y","Z"]

function drawColumnCpu(canvas,selection,recipe,volume){
  const ctx=canvas.getContext("2d"),width=canvas.width,height=canvas.height
  const {axis,samples,voxel}=selection
  const [lo,hi]=recipe.plan.source.range
  const offset=volume.dimensions.slice(0,axis).reduce((a,n)=>a+n,0)
  const [nx,ny]=volume.dimensions
  const at=voxel.slice()
  ctx.clearRect(0,0,width,height)
  ctx.beginPath()
  for(let i=0;i<samples;i++){
    at[axis]=i
    const value=volume.values[at[0]+nx*(at[1]+ny*at[2])]
    const u=recipe.axis_positions[offset+i],v=hi===lo?.5:(value-lo)/(hi-lo)
    const point=[72+u*(width-90),height-57-v*(height-91)]
    if(i===0)ctx.moveTo(...point)
    else ctx.lineTo(...point)
  }
  ctx.strokeStyle="#202d85"
  ctx.lineWidth=2
  ctx.stroke()
}

export function createVolumeColumnControls({find,number,source,move,schedule,profileName}){
  const toggle=find("ColumnToggle"),panel=find("Column"),plot=find("ColumnPlot")
  const gpuCanvas=find("ColumnGpu"),cpuCanvas=find("ColumnCpu"),status=find("ColumnStatus")
  const sample=find("ColumnSample"),inspect=find("ColumnInspect"),output=find("ColumnValue")
  let wanted,current,busy,disposed=false,cpuRecipe,gpuFailure,observation
  const observer=new ResizeObserver(()=>schedule())
  observer.observe(plot)
  function reset(){
    wanted=current=cpuRecipe=gpuFailure=observation=undefined
    output.textContent=""
    inspect.hidden=true
    gpuCanvas.hidden=cpuCanvas.hidden=true
  }
  toggle.onchange=()=>{
    panel.hidden=!toggle.checked
    if(!toggle.checked){
      source()?.gpu?.closeColumn()
      reset()
    }
    schedule()
  }
  sample.oninput=()=>{
    const data=source()
    if(!data||!current)return
    const at=data.voxel.slice()
    at[data.axis]=Number(sample.value)
    move(at)
  }
  inspect.onclick=async()=>{
    const observed=current
    if(!observed?.gpu)return
    try{
      const result=await observed.gpu.inspectColumn({index:observed.selection.selected_row,expected:observed.revision})
      if(result&&current===observed){
        observation=result
        if(result.status)output.textContent="The device rejected this column."
        else{
          const value=new Float32Array(Uint32Array.from(result.words).buffer)[0]
          output.textContent="GPU sample "+number(value)+" "+observed.volume.value_units+" · "+result.readback_bytes+" B"
        }
      }
    }catch(error){if(current===observed)output.textContent=error.message}
  }
  function commit(target,result,renderer){
    const {selection,revision}=result,{axis}=selection,{volume}=target
    current={...target,selection,revision,renderer}
    observation=undefined
    output.textContent=""
    gpuCanvas.hidden=renderer!=="webgpu"
    cpuCanvas.hidden=renderer==="webgpu"
    const format=value=>number(value)+" "+volume.spatial_units
    const range=volume.range
    const [start,end]=selection.spatial_extent
    const fixed=selection.coordinates.flatMap((value,i)=>i===axis?[]:[names[i]+" "+format(value)])
    find("ColumnTitle").textContent=names[axis]+" profile"
    find("ColumnWhere").textContent="Fixed "+fixed.join(" · ")
    find("ColumnHigh").textContent=number(range[1])+" "+volume.value_units
    find("ColumnLow").textContent=range[0]===range[1]?"":number(range[0])+" "+volume.value_units
    find("ColumnStart").textContent=format(start)
    find("ColumnEnd").textContent=format(end)
    sample.max=String(selection.samples-1)
    sample.value=String(selection.selected_row)
    sample.setAttribute("aria-valuetext",format(selection.coordinates[axis]))
    plot.style.setProperty("--column-x",100*selection.normalized_cursor+"%")
    inspect.hidden=renderer!=="webgpu"
    panel.dataset.backend=renderer
    panel.dataset.ready="true"
    status.textContent=renderer==="webgpu"?"WebGPU · original scalar texture":"CPU reference · original scalar samples"
  }
  function cpu(target){
    const {volume,stock,spec}=target
    if(cpuRecipe?.volume!==volume)cpuRecipe={volume,recipe:volume.recipe.column({stock})}
    const selection=cpuRecipe.recipe.select(spec)
    cpuCanvas.width=target.width
    cpuCanvas.height=target.height
    drawColumnCpu(cpuCanvas,selection,cpuRecipe.recipe,volume)
    return {selection}
  }
  function update(){
    if(disposed||!toggle.checked||panel.hidden)return
    const data=source()
    if(!data)return
    const {volume,axis,voxel}=data
    const width=Math.max(128,Math.round(plot.clientWidth)),height=Math.max(128,Math.round(plot.clientHeight))
    const gpu=gpuFailure===volume?null:data.gpu
    const key=[axis,...voxel,width,height].join("/")
    if(wanted?.volume===volume&&wanted?.gpu===gpu&&wanted.key===key){
      if(current?.key===key||busy)return
    }else{
      wanted={volume,gpu,key,width,height,stock:profileName(volume.which)??undefined,
        spec:{axis,voxel,expected_grid:volume.recipe.plan.grid}}
      panel.dataset.ready="false"
    }
    if(busy)return
    const target=wanted
    if(!gpu){
      try{commit(target,cpu(target),"cpu")}
      catch(error){status.textContent=error.message}
      return
    }
    if(gpuCanvas.width!==width||gpuCanvas.height!==height){gpuCanvas.width=width;gpuCanvas.height=height}
    busy=true
    gpu.column(volume.recipe,gpuCanvas,target.spec,{stock:target.stock}).then(result=>{
      if(!disposed&&wanted===target&&result&&!result.suspended)commit(target,result,"webgpu")
    }).catch(error=>{
      if(disposed||wanted!==target)return
      gpuFailure=volume
      status.textContent="Using the CPU column. "+error.message
    }).finally(()=>{
      busy=false
      if(!disposed&&(wanted!==target||gpuFailure===volume))schedule()
    })
  }
  function receipt(){
    if(!current||panel.hidden)return null
    const {renderer,selection,gpu}=current
    return {renderer,selection,observed:gpu?.columnState()??null,inspection:observation??null}
  }
  return {update,reset,receipt,destroy(){disposed=true;observer.disconnect();source()?.gpu?.closeColumn();reset()}}
}
