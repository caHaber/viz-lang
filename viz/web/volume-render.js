import {volumeSlice,sampleVoxel} from "./volume-data.js"
import {createVolumeColumnGpu} from "./volume-column.js"

const ramp=[[34,56,140],[44,167,169],[242,154,90],[255,241,161]]
const clampVolume=(value,lo,hi)=>Math.max(lo,Math.min(hi,value))
async function scopedVolume(device,operation){
  const scopes=[]
  let result,failure
  try{
    for(const scope of ["internal","out-of-memory","validation"]){
      device.pushErrorScope(scope)
      scopes.push(scope)
    }
    result=operation()
  }catch(error){failure=error}
  const pending=scopes.reverse().map(()=>{
    try{return device.popErrorScope()}catch(error){return Promise.reject(error)}
  })
  for(const result of await Promise.allSettled(pending)){
    failure??=result.status==="fulfilled"?result.value:result.reason
  }
  if(failure)throw failure
  return result
}

export function volumeRaster(element,interactive=false,style="ray_march"){
  const pixels=Math.max(element.clientWidth,element.clientHeight,1)
  // A rasterized mesh has no per-pixel ray loop. Spend its lower fragment
  // cost on antialiased edges and a clearer settled image.
  const ratio=style==="surface"?Math.min(interactive?1:1.5,(interactive?480:1280)/pixels):
    Math.min(devicePixelRatio||1,1.5,(interactive?240:480)/pixels)
  return [Math.max(1,Math.round(element.clientWidth*ratio)),Math.max(1,Math.round(element.clientHeight*ratio))]
}

async function volumeSurfacePipelines(device,runtime,format){
  const {wgsl,shader_hash:shaderHash}=runtime.volumeShader("surface")
  const {COMPUTE,VERTEX,FRAGMENT}=GPUShaderStage
  const depthFormat="depth24plus"
  const uniform=visibility=>({binding:0,visibility,buffer:{type:"uniform"}})
  const storage=(binding,visibility,type)=>({binding,visibility,buffer:{type}})
  const {module,extractLayout,meshLayout,extractPipelineLayout,meshPipelineLayout,emptyLayout}=
    await scopedVolume(device,()=>{
      const extractLayout=device.createBindGroupLayout({entries:[
        uniform(COMPUTE),
        {binding:1,visibility:COMPUTE,texture:{viewDimension:"3d",sampleType:"unfilterable-float"}},
        storage(2,COMPUTE,"storage"),storage(3,COMPUTE,"storage"),storage(4,COMPUTE,"storage"),
      ]})
      const meshLayout=device.createBindGroupLayout({entries:[
        uniform(VERTEX|FRAGMENT),storage(5,VERTEX,"read-only-storage"),storage(6,VERTEX,"read-only-storage"),
      ]})
      return {module:device.createShaderModule({code:wgsl,label:"Checked viz-lang volume surface"}),
        extractLayout,meshLayout,
        extractPipelineLayout:device.createPipelineLayout({bindGroupLayouts:[extractLayout]}),
        meshPipelineLayout:device.createPipelineLayout({bindGroupLayouts:[meshLayout]}),
        emptyLayout:device.createPipelineLayout({bindGroupLayouts:[]}),
      }
    })
  const fragment=entryPoint=>({module,entryPoint,targets:[{format}]})
  const [extract,backdrop,mesh]=await Promise.all([
    device.createComputePipelineAsync({layout:extractPipelineLayout,compute:{module,entryPoint:"extract_surface"}}),
    device.createRenderPipelineAsync({layout:emptyLayout,vertex:{module,entryPoint:"volume_vertex"},
      fragment:fragment("surface_background"),depthStencil:{format:depthFormat,depthWriteEnabled:false,depthCompare:"always"}}),
    device.createRenderPipelineAsync({layout:meshPipelineLayout,vertex:{module,entryPoint:"surface_vertex"},
      fragment:fragment("surface_fragment"),depthStencil:{format:depthFormat,depthWriteEnabled:true,depthCompare:"less"}}),
  ])
  return {extract,backdrop,mesh,extractLayout,meshLayout,shaderHash}
}

function volumeSurfaceError(error){
  if(error?.code==="E_VOLUME_SURFACE")return error
  return Object.assign(new Error(error?.message??"WebGPU volume surface unavailable",{cause:error}),{code:"E_VOLUME_SURFACE"})
}

export async function createVolumeGpu(canvas,runtime,onFailure){
  const device=await runtime.device()
  const context=canvas.getContext("webgpu")
  if(!context)throw Error("WebGPU canvas unavailable")
  const {wgsl,shader_hash:shaderHash}=runtime.volumeShader()
  const format="rgba8unorm"
  let layout,uniform,module,pipelineLayout,pipeline
  try{
    await scopedVolume(device,()=>{
      context.configure({device,format,alphaMode:"opaque"})
      layout=device.createBindGroupLayout({entries:[
        {binding:0,visibility:GPUShaderStage.FRAGMENT,buffer:{type:"uniform"}},
        {binding:1,visibility:GPUShaderStage.FRAGMENT,texture:{viewDimension:"3d",sampleType:"unfilterable-float"}},
      ]})
      uniform=device.createBuffer({size:64,usage:GPUBufferUsage.UNIFORM|GPUBufferUsage.COPY_DST})
      module=device.createShaderModule({code:wgsl,label:"Checked viz-lang volume shader"})
      pipelineLayout=device.createPipelineLayout({bindGroupLayouts:[layout]})
    })
    pipeline=await device.createRenderPipelineAsync({layout:pipelineLayout,vertex:{module,entryPoint:"volume_vertex"},
      fragment:{module,entryPoint:"volume_fragment",targets:[{format}]}})
  }catch(error){
    uniform?.destroy()
    context.unconfigure()
    throw error
  }
  const traffic={texture_writes:0,texture_upload_bytes:0,uniform_writes:0,uniform_upload_bytes:0,
    submits:0,completed_submits:0,interactive_submits:0,settled_submits:0,
    interactive_completed:0,settled_completed:0,automatic_readback_bytes:0,
    surface_extractions:0,surface_draws:0,surface_bytes:0,surface_inspection_bytes:0}
  let live,closed=false,uploadRevision=0
  let surfacePipelines,depth,completedSurface,drawRevision=0,drawTail=Promise.resolve()
  device.lost.then(info=>{if(!closed)onFailure(info.message||"WebGPU device lost")})
  device.addEventListener("uncapturederror",handleError)
  function handleError(event){
    if(closed)return
    event.preventDefault()
    onFailure(event.error.message)
  }
  function retire(resource){
    if(resource)void device.queue.onSubmittedWorkDone().catch(()=>{}).then(()=>resource.destroy())
  }
  function retireGrid(grid){
    if(!grid)return
    retire(grid.lease)
    retire(grid.surface)
    closeGridColumn(grid)
  }
  function closeGridColumn(grid){
    const column=grid?.column
    if(!column)return
    grid.column=undefined
    column.opening.then(child=>child.destroy()).catch(()=>{})
  }
  function attachment(resources,bytes){
    traffic.surface_bytes+=bytes
    return {destroy(){
      for(const resource of resources)resource.destroy()
      traffic.surface_bytes-=bytes
    }}
  }
  async function surfaceStorage(grid,plan,pipelines){
    const buffers=[]
    try{
      const bindings=await scopedVolume(device,()=>{
        function buffer(label,size,usage){
          const resource=device.createBuffer({label,size,usage})
          buffers.push(resource)
          return resource
        }
        const {STORAGE,COPY_SRC,COPY_DST,INDIRECT}=GPUBufferUsage
        const points=buffer("Volume surface points",plan.point_bytes,STORAGE|COPY_SRC)
        const edges=buffer("Volume surface edges",plan.edge_bytes,STORAGE|COPY_SRC)
        const args=buffer("Volume surface indirect arguments",plan.indirect_bytes,STORAGE|COPY_SRC|COPY_DST|INDIRECT)
        const binding=(binding,buffer)=>({binding,resource:{buffer}})
        const extractGroup=device.createBindGroup({layout:pipelines.extractLayout,entries:[
          binding(0,uniform),{binding:1,resource:grid.texture.createView()},
          binding(2,points),binding(3,edges),binding(4,args),
        ]})
        const meshGroup=device.createBindGroup({layout:pipelines.meshLayout,entries:[
          binding(0,uniform),binding(5,points),binding(6,edges),
        ]})
        return {extractGroup,meshGroup,args}
      })
      return {...bindings,...attachment(buffers,plan.point_bytes+plan.edge_bytes+plan.indirect_bytes)}
    }catch(error){
      for(const buffer of buffers)buffer.destroy()
      throw error
    }
  }
  async function surfaceDepth(width,height,plan){
    let texture
    try{
      const view=await scopedVolume(device,()=>{
        texture=device.createTexture({label:"Volume surface depth",format:plan.depth_format,
          size:[width,height],usage:GPUTextureUsage.RENDER_ATTACHMENT})
        return texture.createView()
      })
      return {width,height,view,...attachment([texture],plan.depth_bytes)}
    }catch(error){
      texture?.destroy()
      throw error
    }
  }
  function writeFrame(parameters,width,height){
    if(canvas.width!==width)canvas.width=width
    if(canvas.height!==height)canvas.height=height
    device.queue.writeBuffer(uniform,0,parameters)
    traffic.uniform_writes++
    traffic.uniform_upload_bytes+=parameters.byteLength
  }
  function colorAttachment(){
    return {view:context.getCurrentTexture().createView(),clearValue:{r:.027,g:.055,b:.102,a:1},
      loadOp:"clear",storeOp:"store"}
  }
  async function submitted(interactive){
    traffic.submits++
    traffic[interactive?"interactive_submits":"settled_submits"]++
    await device.queue.onSubmittedWorkDone()
    traffic.completed_submits++
    traffic[interactive?"interactive_completed":"settled_completed"]++
  }
  async function drawSurface(grid,request,width,height,plan,parameters,interactive){
    const current=()=>!closed&&live===grid&&request===drawRevision
    const spec=plan.surface
    let newStorage,newDepth
    try{
      if(!spec||spec.depth_format!=="depth24plus"||spec.indirect_bytes!==16||
        spec.depth_bytes!==width*height*4)throw Error("Unsupported checked volume surface layout.")
      surfacePipelines??=volumeSurfacePipelines(device,runtime,format)
      const pipelines=await surfacePipelines
      if(!current())return false
      if(plan.shader_hash!==pipelines.shaderHash)throw Error("The volume surface shader does not match its checked plan.")
      const storage=grid.surface??(newStorage=await surfaceStorage(grid,spec,pipelines))
      if(!current())return false
      const layer=depth?.width===width&&depth.height===height?depth:(newDepth=await surfaceDepth(width,height,spec))
      if(!current())return false
      // Offset eight is the checker-provided f32 level in the shared settings
      // buffer. The bit pattern also distinguishes signed zero.
      const key=new Uint32Array(parameters.buffer,parameters.byteOffset+32,1)[0]
      const extract=storage.levelBits!==key
      await scopedVolume(device,()=>{
        writeFrame(parameters,width,height)
        const encoder=device.createCommandEncoder()
        if(extract){
          encoder.clearBuffer(storage.args)
          const pass=encoder.beginComputePass({label:"Extract checked volume surface"})
          pass.setPipeline(pipelines.extract)
          pass.setBindGroup(0,storage.extractGroup)
          pass.dispatchWorkgroups(...spec.dispatch)
          pass.end()
        }
        const pass=encoder.beginRenderPass({label:"Draw checked volume surface",
          colorAttachments:[colorAttachment()],depthStencilAttachment:{
            view:layer.view,depthClearValue:1,depthLoadOp:"clear",depthStoreOp:"discard",
          }})
        pass.setPipeline(pipelines.backdrop)
        pass.draw(3)
        pass.setPipeline(pipelines.mesh)
        pass.setBindGroup(0,storage.meshGroup)
        pass.drawIndirect(storage.args,0)
        pass.end()
        device.queue.submit([encoder.finish()])
      })
      traffic.surface_draws++
      if(extract){traffic.surface_extractions++;storage.levelBits=key}
      if(!closed&&live===grid){
        if(newStorage){grid.surface=newStorage;newStorage=null}
        if(newDepth){retire(depth);depth=newDepth;newDepth=null}
      }
      await submitted(interactive)
      if(!current())return false
      completedSurface={grid,request,args:storage.args}
      return true
    }catch(error){
      if(!current())return false
      throw volumeSurfaceError(error)
    }finally{
      retire(newStorage)
      retire(newDepth)
    }
  }
  async function drawFrame(grid,request,view,inspect,interactive,style){
    if(closed||live!==grid||request!==drawRevision)return null
    const size=volumeRaster(canvas,interactive,style)
    const [width,height]=size
    const {plan,uniforms,identity}=grid.recipe.frame(size,view,inspect,style)
    const parameters=uniforms instanceof Float32Array?uniforms:new Float32Array(uniforms)
    if(parameters.byteLength!==64||parameters.byteLength!==plan.uniform_bytes)
      throw Error("The volume frame returned an invalid uniform payload.")
    const start=performance.now()
    if(style==="surface"){
      if(!await drawSurface(grid,request,width,height,plan,parameters,interactive))return null
    }else{
      writeFrame(parameters,width,height)
      const encoder=device.createCommandEncoder()
      const pass=encoder.beginRenderPass({colorAttachments:[colorAttachment()]})
      pass.setPipeline(pipeline)
      pass.setBindGroup(0,grid.group)
      pass.draw(3)
      pass.end()
      device.queue.submit([encoder.finish()])
      await submitted(interactive)
      if(closed||live!==grid||request!==drawRevision)return null
    }
    return {ms:performance.now()-start,width,height,plan,identity}
  }
  return {
    traffic:()=>({...traffic}),
    async upload(recipe,values,accept){
      const {plan}=recipe
      if(closed)return null
      if(plan.shader_hash!==shaderHash||plan.texture!=="r32float"||plan.color_format!==format||
        plan.uniform_bytes!==64||plan.texture_bytes!==values.byteLength)throw Error("The volume plan does not match its renderer or sample buffer.")
      const request=++uploadRevision
      const size=plan.dimensions
      const start=performance.now()
      let lease,group
      try{
        lease=await runtime.admitVolumeTexture(recipe,values)
        const {texture}=lease
        if(lease.device!==device)throw Error("Volume upload belongs to a different device")
        traffic.texture_writes++
        traffic.texture_upload_bytes+=values.byteLength
        await scopedVolume(device,()=>{
          group=device.createBindGroup({label:"Checked volume binding",layout,entries:[
            {binding:0,resource:{buffer:uniform}},{binding:1,resource:texture.createView()},
          ]})
        })
        await device.queue.onSubmittedWorkDone()
        if(closed||request!==uploadRevision||!accept())return null
        const previous=live
        live={group,texture,lease,recipe}
        completedSurface=null
        lease=undefined
        retireGrid(previous)
        return {bytes:values.byteLength,ms:performance.now()-start}
      }finally{retire(lease)}
    },
    async column(recipe,canvas,spec,{stock}={}){
      const grid=live
      if(closed||grid?.recipe!==recipe||!grid.lease.valid())return null
      if(grid.column?.canvas!==canvas){
        closeGridColumn(grid)
        const checked=recipe.column({stock})
        grid.column={canvas,opening:createVolumeColumnGpu(canvas,grid.lease,checked)}
      }
      const attached=grid.column
      try{
        const child=await attached.opening
        if(closed||live!==grid||grid.column!==attached)return null
        attached.child=child
        return child.select(spec)
      }catch(error){
        if(closed||live!==grid||grid.column!==attached)return null
        closeGridColumn(grid)
        throw error
      }
    },
    columnState(){return live?.column?.child?.state()??null},
    inspectColumn(options){
      const child=live?.column?.child
      return child?child.inspect(options):Promise.resolve(null)
    },
    closeColumn(){closeGridColumn(live)},
    async draw(recipe,view,inspect,interactive,style="ray_march"){
      const grid=live
      if(closed||grid?.recipe!==recipe)return null
      const request=++drawRevision
      completedSurface=null
      const result=drawTail.then(()=>drawFrame(grid,request,view,inspect,interactive,style))
      drawTail=result.catch(()=>{})
      return result
    },
    async inspectSurface(){
      const frame=completedSurface
      if(closed||!frame||live!==frame.grid||drawRevision!==frame.request)return null
      let staging
      try{
        await scopedVolume(device,()=>{
          staging=device.createBuffer({label:"Explicit volume surface count inspection",size:4,
            usage:GPUBufferUsage.COPY_DST|GPUBufferUsage.MAP_READ})
          const encoder=device.createCommandEncoder()
          encoder.copyBufferToBuffer(frame.args,0,staging,0,4)
          device.queue.submit([encoder.finish()])
        })
        await staging.mapAsync(GPUMapMode.READ)
        traffic.surface_inspection_bytes+=4
        if(closed||completedSurface!==frame)return null
        const vertices=new DataView(staging.getMappedRange()).getUint32(0,true)
        if(vertices%6)throw Error("The indirect surface vertex count is not a whole number of quads.")
        return {quads:vertices/6,bytes:4}
      }catch(error){
        if(closed||completedSurface!==frame)return null
        throw volumeSurfaceError(error)
      }finally{staging?.destroy()}
    },
    destroy(){
      if(closed)return
      closed=true
      completedSurface=null
      device.removeEventListener("uncapturederror",handleError)
      retireGrid(live)
      live=undefined
      retire(depth)
      depth=undefined
      retire(uniform)
      context.unconfigure()
    },
  }
}

function sliceColor(value,low,high,transfer){
  if(value<transfer.threshold)return [13,25,43]
  const t=high>low?clampVolume((value-low)/(high-low),0,1):1
  const segment=t<.36?0:t<.72?1:2
  const stops=[0,.36,.72,1]
  const mix=(t-stops[segment])/(stops[segment+1]-stops[segment])
  const backdrop=[13,25,43]
  return ramp[segment].map((channel,i)=>{
    const color=channel+(ramp[segment+1][i]-channel)*mix
    return Math.round(backdrop[i]+(color-backdrop[i])*transfer.opacity)
  })
}

export function contourPath(segments,plot){
  const {slice}=plot
  const [dx,dy]=slice.spacing,[originX,originY]=slice.origin
  const cellWidth=plot.width/slice.width,cellHeight=plot.height/slice.height
  const x=value=>plot.x+((value-originX)/dx+.5)*cellWidth
  const y=value=>plot.y+(slice.height-.5-(value-originY)/dy)*cellHeight
  const path=new Path2D()
  for(const [x0,y0,x1,y1] of segments){
    path.moveTo(x(x0),y(y0))
    path.lineTo(x(x1),y(y1))
  }
  return path
}

export function createVolumeSlice(canvas){
  const ctx=canvas.getContext("2d")
  const scratch=document.createElement("canvas")
  const raw=scratch.getContext("2d")
  let plot,overlay
  return {
    draw(volume,axis,index,transfer,selection,contour){
      const start=performance.now()
      const slice=volumeSlice(volume,axis,index)
      const {width,height,spacing}=slice
      scratch.width=width;scratch.height=height
      const image=raw.createImageData(width,height)
      for(let y=0;y<height;y++)for(let x=0;x<width;x++){
        const value=sampleVoxel(volume,...slice.voxel(x,y))
        const color=sliceColor(value,...volume.range,transfer)
        image.data.set([...color,255],4*(x+width*y))
      }
      raw.putImageData(image,0,0)
      const ratio=Math.min(devicePixelRatio||1,2)
      const w=Math.max(1,canvas.clientWidth),h=Math.max(1,canvas.clientHeight)
      const widthPx=Math.round(w*ratio),heightPx=Math.round(h*ratio)
      if(canvas.width!==widthPx)canvas.width=widthPx
      if(canvas.height!==heightPx)canvas.height=heightPx
      ctx.setTransform(widthPx/w,0,0,heightPx/h,0,0)
      ctx.fillStyle="#0b1627";ctx.fillRect(0,0,w,h)
      const physical=[width*spacing[0],height*spacing[1]]
      const scale=Math.min(Math.max(1,w-48)/physical[0],Math.max(1,h-48)/physical[1])
      const [wide,tall]=physical.map(length=>Math.max(2,length*scale))
      plot={x:(w-wide)/2,y:(h-tall)/2,width:wide,height:tall,canvasWidth:w,canvasHeight:h,slice}
      ctx.imageSmoothingEnabled=false
      ctx.drawImage(scratch,plot.x,plot.y,plot.width,plot.height)
      ctx.strokeStyle="#52647c";ctx.strokeRect(plot.x,plot.y,plot.width,plot.height)
      if(contour?.segments.length){
        if(overlay?.contour!==contour||overlay.width!==w||overlay.height!==h)
          overlay={contour,width:w,height:h,path:contourPath(contour.segments,plot)}
        ctx.save()
        ctx.lineJoin=ctx.lineCap="round"
        ctx.strokeStyle="#091827"
        ctx.lineWidth=3.5
        ctx.stroke(overlay.path)
        ctx.strokeStyle="#91ffe2"
        ctx.lineWidth=1.6
        ctx.stroke(overlay.path)
        ctx.restore()
      }else overlay=undefined
      ctx.fillStyle="#cedde5";ctx.font="12px monospace";ctx.textAlign="center"
      ctx.fillText(slice.axes[0]+" →",w/2,Math.min(h-4,plot.y+plot.height+18))
      ctx.textAlign="left";ctx.fillText(slice.axes[1]+" ↑",Math.max(4,plot.x-24),Math.max(14,plot.y-7))
      if(selection){
        const pointX=plot.x+(selection[0]+.5)*plot.width/width
        const pointY=plot.y+(selection[1]+.5)*plot.height/height
        ctx.strokeStyle="#fff8df";ctx.lineWidth=1.5
        ctx.beginPath()
        ctx.moveTo(pointX-8,pointY);ctx.lineTo(pointX+8,pointY)
        ctx.moveTo(pointX,pointY-8);ctx.lineTo(pointX,pointY+8)
        ctx.stroke()
      }
      return {ms:performance.now()-start,width:canvas.width,height:canvas.height}
    },
    pick(event){
      if(!plot)return
      const rect=canvas.getBoundingClientRect()
      if(!rect.width||!rect.height)return
      const localX=(event.clientX-rect.left)*plot.canvasWidth/rect.width
      const localY=(event.clientY-rect.top)*plot.canvasHeight/rect.height
      const x=Math.floor((localX-plot.x)*plot.slice.width/plot.width)
      const y=Math.floor((localY-plot.y)*plot.slice.height/plot.height)
      if(x>=0&&y>=0&&x<plot.slice.width&&y<plot.slice.height)return [x,y]
    },
  }
}
