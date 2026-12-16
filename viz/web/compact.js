import {scopedStreamGpu} from "./stream.js"

function encodeSelection({min,max,shape="box"} = {},axes,ellipse) {
  if(shape!=="box"&&shape!=="ellipse")throw new Error("Unknown compaction shape")
  if (!Array.isArray(min) || !Array.isArray(max) || min.length!==3 || max.length!==3)
    throw new Error("Compaction expects min and max XYZ bounds")
  const packedMin=min.map(Math.fround),packedMax=max.map(Math.fround)
  for (let axis=0;axis<3;axis++){
    if (!Number.isFinite(min[axis]) || !Number.isFinite(max[axis]) || min[axis]>max[axis] ||
        !Number.isFinite(packedMin[axis]) || !Number.isFinite(packedMax[axis]))
      throw new Error("Compaction expects ordered finite f32 bounds")
  }
  const ellipseMode=shape==="ellipse"
  if(ellipseMode){
    for(const axis of axes){
      const lo=packedMin[axis],hi=packedMax[axis],scale=ellipse.coordinateScale
      if(lo< -ellipse.maxAxisMagnitude||hi>ellipse.maxAxisMagnitude)
        throw new Error("Ellipse projection bounds must be within [-"+ellipse.maxAxisMagnitude+", "+ellipse.maxAxisMagnitude+"]")
      if(Math.trunc(lo*scale)===Math.trunc(hi*scale))
        throw new Error("Ellipse projection width must span at least one snapped interval")
    }
  }
  const buffer=new Float32Array([...packedMin,0,...packedMax,0]).buffer
  const words=new Uint32Array(buffer)
  if(ellipseMode){
    words[3]=1
    words[7]=axes[0]|(axes[1]<<2)
  }
  return {words,selection:{shape,min:packedMin,max:packedMax}}
}

// Only one live workspace may own a source-grid presentation target.
const sourceGridCanvases=new WeakSet()

export async function createLinkedCompaction({chart:original,source,recipe,lease,compute,linkedDistribution,onCreated,onDestroy,
  sourceIndex=false,sourceGrid=null}) {
  const {device,rows,buffer:projection}=lease
  if (recipe.abi!=="viz-lang:linked-compaction@3" || !Number.isSafeInteger(rows) || rows<1 ||
      rows>recipe.maxRows || projection.size!==rows*recipe.rowBytes)
    throw new Error("Unsupported resident compaction ABI or input shape")
  const axes=source.links.projection.map(axis=>["x","y","z"].indexOf(axis))
  if(axes.length!==2||axes.includes(-1)||axes[0]===axes[1])
    throw new Error("Compaction needs two distinct checked projection axes")
  const linkedMarks=rows<=recipe.maxSparseRows?recipe.sparseMarks:recipe.denseMarks
  const grid=sourceGrid!==null,indexed=sourceIndex||grid
  if(typeof sourceIndex!=="boolean"||(indexed&&recipe.sourceIndex?.abi!=="viz-lang:compaction-source-index@1"))
    throw new Error("Unsupported compaction source index")
  const {canvas,columns}=sourceGrid??{}
  const shape=grid?[columns,rows/columns]:null
  if(grid&&(!canvas||typeof canvas.getContext!=="function"||sourceGridCanvases.has(canvas)||
      recipe.sourceGrid?.abi!=="viz-lang:linked-source-grid@1"||
      !shape.every(n=>Number.isSafeInteger(n)&&n>=1&&n<=device.limits.maxTextureDimension2D)))
    throw new Error("Source grid needs a free canvas and a column count dividing the projected rows within texture limits")
  const stages=recipe.passes.filter(pass=>pass.shader!=="setup"||pass.entry===linkedMarks.setupEntry)
    .map(pass=>indexed&&pass.entry==="scatter_rows"?recipe.sourceIndex.pass:pass)
  const blocks=Math.ceil(rows/recipe.workgroupRows)
  const sizes={
    rows:projection.size,
    ...(indexed?{sourceIndex:rows*recipe.sourceIndex.rowBytes}:{}),
    ...(grid?{sourceGridSettings:recipe.sourceGrid.settingsBytes}:{}),
    offsets:blocks*recipe.blockOffsetBytes,
    selection:recipe.selectionBytes,
    count:recipe.countBytes,
    guard:recipe.guardBytes,
    bounds:recipe.boundsBytes,
    boundsArguments:recipe.boundsArgumentBytes,
    domain:recipe.linkedDomainBytes,
    linkedArguments:recipe.linkedArgumentBytes,
    bins:lease.binsBytes,
  }
  const limits=device.limits
  if (blocks>limits.maxComputeWorkgroupsPerDimension ||
      recipe.workgroupRows>limits.maxComputeWorkgroupSizeX ||
      recipe.workgroupRows>limits.maxComputeInvocationsPerWorkgroup ||
      limits.maxStorageBuffersPerShaderStage<5 ||
      limits.maxComputeWorkgroupStorageSize<recipe.workgroupRows*4 ||
      Math.max(...Object.values(sizes))>Math.min(limits.maxBufferSize,limits.maxStorageBufferBindingSize))
    throw new Error("Linked compaction exceeds WebGPU device limits")

  const {STORAGE,COPY_SRC,COPY_DST,INDIRECT,UNIFORM,MAP_READ}=GPUBufferUsage
  const usages={
    rows:indexed?STORAGE|COPY_SRC:STORAGE, offsets:STORAGE, selection:UNIFORM|COPY_DST,
    sourceIndex:STORAGE|COPY_SRC,sourceGridSettings:UNIFORM|COPY_DST,
    count:indexed?STORAGE|COPY_SRC:STORAGE, guard:STORAGE|COPY_DST|COPY_SRC, bounds:STORAGE|COPY_DST,
    boundsArguments:STORAGE|INDIRECT, domain:STORAGE|COPY_SRC,
    linkedArguments:STORAGE|INDIRECT, bins:STORAGE|COPY_DST|COPY_SRC,
  }
  const gpu={projection}
  let passes,presentation,requestedFocus=null
  // Input events may outpace rendering. Only the last requested ordinal
  // reaches the queue and it shares the next linked render submission.
  function prepareFocus(){
    if(activity.sourceFocusOrdinal!==requestedFocus){
      const value=new Uint32Array([requestedFocus===null?0:requestedFocus+1])
      device.queue.writeBuffer(gpu.sourceGridSettings,recipe.sourceGrid.focusOffset,value)
      activity.sourceFocusOrdinal=requestedFocus
      activity.sourceFocusWrites++
      activity.sourceFocusUploadBytes+=value.byteLength
      transfers.upload+=value.byteLength
    }
    return requestedFocus!==null
  }
  function releaseBuffers(){
    if(presentation){
      presentation.context.unconfigure()
      sourceGridCanvases.delete(canvas)
      presentation=null
    }
    for (const name of Object.keys(sizes))gpu[name]?.destroy()
  }
  try{
    await compute.streamOperation(async current=>{
      if (current!==device) throw new Error("WebGPU device changed before compaction")
      await scopedStreamGpu(device,()=>{
        for (const [name,size] of Object.entries(sizes)){
          gpu[name]=device.createBuffer({label:"viz-lang compaction "+name,size,usage:usages[name]})
        }
        if(grid){
          const context=canvas.getContext("webgpu")
          if(!context||sourceGridCanvases.has(canvas)||context.getConfiguration?.())
            throw new Error("Source grid requires an available WebGPU canvas")
          sourceGridCanvases.add(canvas)
          const format="rgba8unorm"
          presentation={context,format,size:shape,recipe:recipe.sourceGrid,index:gpu.sourceIndex,settings:gpu.sourceGridSettings,
            prepareFocus,submitted(grid,focus){
              if(grid)activity.sourceGridDraws++
              if(focus)activity.sourceFocusDraws++
            }}
          canvas.width=shape[0]
          canvas.height=shape[1]
          context.configure({device,format,alphaMode:"opaque",usage:GPUTextureUsage.RENDER_ATTACHMENT|GPUTextureUsage.COPY_SRC})
          device.queue.writeBuffer(gpu.sourceGridSettings,0,new Uint32Array([...shape,0,+Boolean(linkedMarks.verticesPerInstance)]))
        }
        const shaders={
          compact:device.createShaderModule({label:"viz-lang compaction",code:recipe.compactWgsl}),
          setup:device.createShaderModule({label:"viz-lang counted linked setup",code:recipe.setupWgsl}),
        }
        passes=stages.map(({entry,shader,bindings,dispatch})=>{
          const pipeline=device.createComputePipeline({
            label:entry,layout:"auto",compute:{module:shaders[shader],entryPoint:entry},
          })
          const group=device.createBindGroup({
            layout:pipeline.getBindGroupLayout(0),
            entries:bindings.map(([binding,name])=>({binding,resource:{buffer:gpu[name]}})),
          })
          return {pipeline,group,dispatch}
        })
      })
    })
  }catch(error){
    releaseBuffers()
    throw error
  }

  let ready=false,closed=false,appliedSelection=null
  const transfers={upload:sizes.sourceGridSettings??0,readback:0,metadata:0,inspection:0,staging:0}
  const activity={selectionSubmissions:0,selectionUploadBytes:0,
    ...(grid?{sourceGridDraws:0,sourceGridSettingsUploadBytes:sizes.sourceGridSettings,
      sourceFocusOrdinal:null,sourceFocusWrites:0,sourceFocusUploadBytes:0,sourceFocusDraws:0}:{}),
    inspectionSubmissions:0,mapsRequested:0,mapsCompleted:0,
    inspectionStagingLiveBytes:0,inspectionStagingPeakBytes:0}

  const report={
    sourceCapacity:rows,workgroupRows:recipe.workgroupRows,
    projectionBytes:projection.size,workspaceBytes:{...sizes},
    peakLogicalBytes:projection.size+Object.values(sizes).reduce((sum,bytes)=>sum+bytes,0),
    selectionUploadBytes:recipe.selectionBytes,automaticReadbackBytes:0,
    linkedMarks,linkedHistogram:recipe.linkedHistogram,projectionAxes:[...source.links.projection],ellipse:recipe.ellipse,
    ...(indexed?{sourceIndex:recipe.sourceIndex}:{}),
    ...(grid?{sourceGrid:{size:[...shape],colorBytes:rows*recipe.sourceGrid.cellBytes,
      settingsBytes:sizes.sourceGridSettings,recipe:recipe.sourceGrid}}:{}),
    stages:[...stages.map(pass=>pass.entry),"histogram_indirect","linked_draw_indirect",...(grid?["draw_source_grid"]:[])],
  }
  const chart={
    ...original,
    execution:{...original.execution,retained:null,transfers,compaction:report},
  }
  function ensureReady(){
    if (closed || !ready) throw new Error(closed?"Linked compaction closed":"Select a compacted range before drawing")
  }
  async function inspect(buffer,bytes,kind,offset=0){
    ensureReady()
    const read=device.createBuffer({label:"Explicit compacted chart inspection",size:bytes,usage:MAP_READ|COPY_DST})
    activity.inspectionStagingLiveBytes+=read.size
    activity.inspectionStagingPeakBytes=Math.max(activity.inspectionStagingPeakBytes,activity.inspectionStagingLiveBytes)
    try{
      const encoder=device.createCommandEncoder()
      if(Array.isArray(offset)){
        offset.forEach((start,i)=>encoder.copyBufferToBuffer(buffer,start,read,i*4,4))
      }else encoder.copyBufferToBuffer(buffer,offset,read,0,bytes)
      device.queue.submit([encoder.finish()])
      activity.inspectionSubmissions++
      transfers[kind]+=bytes
      activity.mapsRequested++
      await read.mapAsync(GPUMapMode.READ)
      const snapshot=new Uint32Array(read.getMappedRange()).slice()
      activity.mapsCompleted++
      return snapshot
    }finally{
      read.destroy()
      activity.inspectionStagingLiveBytes-=read.size
    }
  }
  function destroy(){
    if (closed) return
    closed=true
    distribution.destroy()
    if(resident.projectionDensityState){
      resident.projectionDensityState.owner=undefined
      resident.projectionDensityState.buffer.destroy()
    }
    releaseBuffers()
    lease.release()
    onDestroy(workspace,resident)
  }

  const distribution=linkedDistribution(device,gpu.bins,source.distribution?.recipe,recipe.equalTail,
    buffer=>inspect(buffer,buffer.size,"inspection"))
  const resident={
    device,output:gpu.rows,domain:gpu.domain,bins:gpu.bins,distribution,transfers,sourceGrid:presentation,
    links:source.links,grid:source.grid,uniforms:source.uniforms,spatial:true,labels:false,
    shader:recipe.countedWgsl,linkedMarks,linkedHistogram:recipe.linkedHistogram,compacted:true,revision:0,histogramRevision:-1,
    projectionDensity:recipe.projectionDensity,
    readProjectionDensity:offsets=>inspect(resident.projectionDensityState.buffer,12,"inspection",offsets),
    countBinding:recipe.countBinding,countBuffer:gpu.count,
    indirectArguments:gpu.linkedArguments,drawArgumentOffset:recipe.drawArgumentOffset,
    async selection(){
      ensureReady()
      if (this.histogramRevision!==this.revision) throw new Error("Draw the current compacted selection before inspecting bins")
      const revision=this.revision
      const [total,selected,largest]=await inspect(gpu.bins,12,"inspection")
      if (revision!==this.revision || closed) return null
      return {total,selected,largest}
    },
    async summary(){
      const revision=this.revision
      const words=await inspect(gpu.domain,recipe.linkedDomainBytes,"metadata")
      if (revision!==this.revision || closed) throw new Error("Compacted range changed during inspection")
      const values=new Float32Array(words.buffer)
      if (values[7]>0 || values[3]<1) throw new Error(values[7]>0?"GPU arithmetic guard failed":"Empty compacted range")
      return {count:values[3],ranges:[0,1,2].map(i=>[values[i],values[i+4]])}
    },
    async point(){return null},
    retry(reason){destroy();throw new Error("Compacted charts require a resident WebGPU view: "+reason)},
    destroy,
  }
  Object.defineProperty(chart,"resident",{value:resident,enumerable:false})
  function indexRevision(){
    ensureReady()
    if(!indexed)throw new Error("Source indexing was not requested")
    return resident.revision
  }
  async function readRevision(revision,buffer,bytes,offset){
    const words=await inspect(buffer,bytes,"inspection",offset)
    if(closed||revision!==resident.revision)throw new Error("Compacted range changed during source inspection")
    return words
  }
  const workspace={
    focusSourceRow(ordinal){
      ensureReady()
      if(!grid)throw new Error("Source focus requires a source grid")
      if(ordinal!==null&&(!Number.isSafeInteger(ordinal)||ordinal<0||ordinal>=rows))
        throw new Error("Expected an in-range projected input ordinal or null")
      requestedFocus=ordinal
      return requestedFocus!==activity.sourceFocusOrdinal
    },
    async inspectSourceRow(ordinal,{point=false}={}){
      const revision=indexRevision()
      if(!Number.isSafeInteger(ordinal)||ordinal<0||ordinal>=rows||typeof point!=="boolean")
        throw new Error("Expected an in-range projected input ordinal and a boolean point option")
      const [encoded]=await readRevision(revision,gpu.sourceIndex,4,(rows+ordinal)*4)
      if(encoded>rows)throw new Error("Source row index exceeds projection capacity")
      const slot=encoded===0?null:encoded-1
      let xyz=null
      if(point&&slot!==null){
        const words=await readRevision(revision,gpu.rows,recipe.rowBytes,slot*recipe.rowBytes)
        xyz=Array.from(new Float32Array(words.buffer,0,3))
      }
      return {revision,ordinal,slot,point:xyz}
    },
    async inspectSourceIndices(){
      const revision=indexRevision()
      const [count]=await readRevision(revision,gpu.count,recipe.countBytes,0)
      if(count>rows)throw new Error("Source row count exceeds projection capacity")
      const ordinals=count?await readRevision(revision,gpu.sourceIndex,count*4,0):new Uint32Array(0)
      return {revision,ordinals}
    },
    async select(bounds){
      if (closed) throw new Error("Linked compaction closed")
      const {words,selection}=encodeSelection(bounds,axes,recipe.ellipse)
      try{
        await compute.streamOperation(async current=>{
          if (closed || current!==device) throw new Error("Linked compaction device is unavailable")
          await scopedStreamGpu(device,()=>{
            device.queue.writeBuffer(gpu.selection,0,words)
            transfers.upload+=words.byteLength
            activity.selectionUploadBytes+=words.byteLength
            const encoder=device.createCommandEncoder({label:"Select compacted linked rows"})
            encoder.clearBuffer(gpu.guard)
            encoder.clearBuffer(gpu.bounds)
            for (const {pipeline,group,dispatch} of passes){
              const pass=encoder.beginComputePass()
              pass.setPipeline(pipeline)
              pass.setBindGroup(0,group)
              if (dispatch==="indirect")pass.dispatchWorkgroupsIndirect(gpu.boundsArguments,0)
              else pass.dispatchWorkgroups(dispatch==="blocks"?blocks:1)
              pass.end()
            }
            device.queue.submit([encoder.finish()])
            // Publish before yielding so concurrent draws see the new revision
            // and enqueue their histogram after this selection on the same queue.
            ready=true
            resident.revision++
            appliedSelection=selection
            activity.selectionSubmissions++
          })
          await device.queue.onSubmittedWorkDone()
          if (closed) throw new Error("Linked compaction closed")
        })
      }catch(error){destroy();throw error}
      return chart
    },
    async projectionErrors(){
      const revision=resident.revision
      const [count]=await inspect(gpu.guard,recipe.guardBytes,"inspection")
      if (revision!==resident.revision || closed) throw new Error("Compacted range changed during inspection")
      return count
    },
    plan(){return report},
    residency(){
      const workspaceBuffers=Object.fromEntries(Object.keys(sizes).map(name=>[name,closed?0:gpu[name].size]))
      return {
        revision:resident.revision,histogramRevision:resident.histogramRevision,closed,
        selection:appliedSelection?{...appliedSelection,min:[...appliedSelection.min],max:[...appliedSelection.max]}:null,
        leasedProjectionBytes:closed?0:projection.size,workspaceBuffers,
        cumulativeBytes:distribution.bytes,equalTailBytes:distribution.equalTailBytes,
        densityBytes:closed?0:resident.projectionDensityState?.buffer.size??0,
        workspaceLiveBytes:Object.values(workspaceBuffers).reduce((total,size)=>total+size,0),
        automaticReadbackBytes:transfers.readback,
        ...activity,
        explicitInspectionBytes:transfers.inspection,explicitMetadataBytes:transfers.metadata,
      }
    },
    destroy,
  }
  onCreated?.(chart,activity)
  return workspace
}
