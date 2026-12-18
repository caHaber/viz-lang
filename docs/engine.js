// Browser interface to the same parser, checker and layout code used by viz plot.
// A live Wasm instance is reusable across charts. No Wasm views escape a call.
// Avoid allocating one JS number per byte when opening an offline
// document or a local project. Older engines can still use atob.
export function decodeBase64Bytes(input){
  if(typeof Uint8Array.fromBase64==="function")return Uint8Array.fromBase64(input)
  const binary=atob(input)
  const bytes=new Uint8Array(binary.length)
  for(let i=0;i<bytes.length;i++)bytes[i]=binary.charCodeAt(i)
  return bytes
}

export class ChartError extends Error {
  constructor(diagnostic) {
    super(diagnostic.message)
    this.name = "ChartError"
    Object.assign(this, diagnostic)
  }
}

// A missing drawing device is an explicit terminal state for this mount.
// Keep compiler access and source controls outside the plot available.
export function showWebGPUError(root,reason){
  const warning=document.createElement("div")
  warning.setAttribute("role","alert")
  warning.setAttribute("data-webgpu-error","")
  warning.style.cssText="box-sizing:border-box;width:100%;padding:1.25rem;overflow-wrap:anywhere;font:500 15px/1.6 system-ui,sans-serif;color:var(--ink,CanvasText);background:var(--paper,Canvas);text-align:left"
  const title=document.createElement("strong")
  title.textContent="WebGPU required"
  const message=document.createElement("p")
  const hint=globalThis.isSecureContext===false?
    "Open this page over HTTPS or on localhost.":
    "Use a browser and device with WebGPU enabled, then reload this page."
  const detail=String(reason?.message||reason||"").trim()
  message.textContent="This visualization cannot be displayed. "+hint
  warning.append(title,message)
  if(detail){
    const note=document.createElement("small")
    note.textContent=detail
    warning.append(note)
  }
  root.replaceChildren(warning)
  return new ChartError({code:"E_WEBGPU",message:title.textContent+". "+message.textContent})
}

// Only the Runtime that prepared the linked surface can register its
// checked producer. Keep this separate from the editable public chart JSON.
const linkedOrigins=new WeakMap()
const linkedDensityPorts=new WeakMap()
let producerSerial=0
function retireLinkedResident(resident){
  const origin=linkedOrigins.get(resident)
  if(!origin)return
  linkedOrigins.delete(resident)
  linkedDensityPorts.delete(resident)
  for(const attempt of origin.replacements.values())attempt.controller.abort(new ChartError({
    code:"E_STALE",message:"Histogram producer was released during replacement",
  }))
  for(const child of origin.outputs.values())child.destroy()
}

// Host for the compiler's viz-lang:webgpu@1 import. WGSL, binding layout, row
// strides, memory reservations and workgroup arithmetic come from the module.
// The host only manages asynchronous devices, transfers and GPU resources.
export function createComputeHost() {
  const decoder = new TextDecoder("utf-8",{fatal:true})
  const pipelines = new Map()
  const modules = new Map()
  const projections = new WeakMap()
  let opening,active,closed=false,queue=Promise.resolve()

  async function open() {
    if (!globalThis.navigator?.gpu) throw new Error("WebGPU unavailable")
    const adapter = await navigator.gpu.requestAdapter()
    if (!adapter) throw new Error("No WebGPU adapter")
    const device = await adapter.requestDevice()
    if (closed) { device.destroy(); throw new Error("Compute host closed") }
    active=device
    device.lost.then(()=>{ if(active===device){active=undefined;opening=undefined;pipelines.clear()} })
    return device
  }
  function cache(map,key,value) {
    if (map.size>=24) map.delete(map.keys().next().value)
    map.set(key,value)
    return value
  }
  async function run(device,abi,code,source,out,groups,mesh,uploaded,reused) {
    const limits=device.limits
    if (groups>limits.maxComputeWorkgroupsPerDimension ||
        abi.workgroup>limits.maxComputeWorkgroupSizeX ||
        abi.workgroup>limits.maxComputeInvocationsPerWorkgroup ||
        Math.max(source.byteLength,out.byteLength)>Math.min(limits.maxStorageBufferBindingSize,limits.maxBufferSize))
      throw new Error("Chart exceeds WebGPU device limits")
    let live
    const buffers=[]
    const buffer=(size,usage)=>{
      const b=device.createBuffer({size,usage})
      buffers.push(b)
      return b
    }
    for (const filter of ["internal","out-of-memory","validation"]) device.pushErrorScope(filter)
    try {
      let pipeline = pipelines.get(code)
      if (!pipeline) {
        const shader=device.createShaderModule({code,label:"viz-lang "+abi.precision+" projection"})
        const descriptor={layout:"auto",compute:{module:shader,entryPoint:abi.entry}}
        pipeline=cache(pipelines,code,await device.createComputePipelineAsync(descriptor))
      }
      const input=uploaded||buffer(source.byteLength,GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_DST)
      const output=buffer(out.byteLength,GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_SRC)
      if(!uploaded)device.queue.writeBuffer(input,0,source)
      const group=device.createBindGroup({layout:pipeline.getBindGroupLayout(0),entries:[
        {binding:abi.input_binding,resource:{buffer:input}},
        {binding:abi.output_binding,resource:{buffer:output}}
      ]})
      const commands=device.createCommandEncoder()
      const pass=commands.beginComputePass()
      pass.setPipeline(pipeline)
      pass.setBindGroup(0,group)
      pass.dispatchWorkgroups(groups)
      pass.end()
      if(mesh){
        const domain=buffer(32*mesh.tiles,GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_SRC)
        let bounds=pipelines.get(mesh.bounds)
        if(!bounds){
          const module=device.createShaderModule({code:mesh.bounds,label:"viz-lang bounds"})
          bounds=cache(pipelines,mesh.bounds,await device.createComputePipelineAsync({
            layout:"auto",compute:{module,entryPoint:"bounds"}
          }))
        }
        const extent=commands.beginComputePass()
        extent.setPipeline(bounds)
        extent.setBindGroup(0,device.createBindGroup({layout:bounds.getBindGroupLayout(0),entries:[
          {binding:0,resource:{buffer:output}},{binding:1,resource:{buffer:domain}}
        ]}))
        extent.dispatchWorkgroups(mesh.tiles)
        extent.end()
        if(mesh.tiles>1){
          const key="merge\n"+mesh.bounds
          let merge=pipelines.get(key)
          if(!merge){
            const module=device.createShaderModule({code:mesh.bounds,label:"viz-lang tiled bounds"})
            merge=cache(pipelines,key,await device.createComputePipelineAsync({
              layout:"auto",compute:{module,entryPoint:"merge_bounds"}
            }))
          }
          const pass=commands.beginComputePass()
          pass.setPipeline(merge)
          pass.setBindGroup(0,device.createBindGroup({layout:merge.getBindGroupLayout(0),entries:[
            {binding:1,resource:{buffer:domain}}
          ]}))
          pass.dispatchWorkgroups(1)
          pass.end()
        }
        device.queue.submit([commands.finish()])
        // A camera change only changes uniforms. A view may request the 32-byte
        // bounds/guard record after drawing or inspect a single 16-byte point.
        let disposed=false,summary,holds=1
        const releaseOutput=()=>{if(--holds===0)output.destroy()}
        const transfers={upload:reused?0:source.byteLength,readback:0,metadata:0,inspection:0,staging:uploaded?0:source.byteLength}
        const readSmall=async(buffer,offset,length,kind)=>{
          if(disposed)throw new Error("Surface already released")
          const staging=device.createBuffer({size:length,usage:GPUBufferUsage.COPY_DST|GPUBufferUsage.MAP_READ})
          try{
            const e=device.createCommandEncoder()
            if(Array.isArray(offset)){
              offset.forEach((start,i)=>e.copyBufferToBuffer(buffer,start,staging,i*4,4))
            }else e.copyBufferToBuffer(buffer,offset,staging,0,length)
            device.queue.submit([e.finish()])
            transfers[kind]+=length
            await staging.mapAsync(GPUMapMode.READ)
            const Typed=kind==="inspection"&&abi.precision==="i32"?Int32Array:Float32Array
            return new Typed(staging.getMappedRange()).slice()
          }finally{staging.destroy()}
        }
        const bins=mesh.links?buffer(mesh.histogram_bytes,GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_DST|GPUBufferUsage.COPY_SRC):null
        const distribution=bins&&linkedDistribution(device,bins,mesh.cumulative,mesh.equalTail,async buffer=>{
          const data=await readSmall(buffer,0,buffer.size,"inspection")
          return new Uint32Array(data.buffer)
        })
        const retained={device,output,domain,bins,distribution,links:mesh.links,density:!!mesh.density,transfers,grid:mesh.grid,shader:mesh.drawing,spatial:mesh.spatial,uniforms:mesh.uniforms,labels:mesh.labels,linkedMarks:mesh.linkedMarks,linkedHistogram:mesh.linkedHistogram,
          projectionDensity:mesh.projectionDensity,
          async readProjectionDensity(offsets){
            return new Uint32Array((await readSmall(this.projectionDensityState.buffer,offsets,12,"inspection")).buffer)
          },
          summary(){
            return summary??=readSmall(domain,0,32,"metadata").then(v=>{
              if(v[7]>0||v[3]<1)throw new Error(v[7]>0?"GPU arithmetic guard failed":"Empty surface")
              return {count:v[3],ranges:[0,1,2].map(i=>[v[i],v[i+4]])}
            })
          },
          async selection(){
            if(!bins)throw new Error("Chart has no linked histogram")
            const data=await readSmall(bins,0,12,"inspection")
            const [total,selected,largest]=new Uint32Array(data.buffer)
            return {total,selected,largest}
          },
          async point(index){
            if(index<0||index>=mesh.grid.points)return null
            const v=await readSmall(output,index*16,16,"inspection")
            return v[3]===1?Array.from(v.subarray(0,3)):null
          },
          destroy(){if(!disposed){
            disposed=true
            retireLinkedResident(retained)
            projections.delete(retained)
            domain.destroy()
            distribution?.destroy()
            if(this.projectionDensityState){
              this.projectionDensityState.owner=undefined
              this.projectionDensityState.buffer.destroy()
            }
            bins?.destroy()
            releaseOutput()
            this.releaseInput?.()
          }}
        }
        if(mesh.links)projections.set(retained,()=>{
          holds++
          let released=false
          return {device,buffer:output,rows:mesh.grid.points,binsBytes:mesh.histogram_bytes,release(){
            if(!released){released=true;releaseOutput()}
          }}
        })
        // Transfer ownership only when the validation scopes also succeed.
        live=retained
        return retained
      }
      const read=buffer(out.byteLength,GPUBufferUsage.MAP_READ|GPUBufferUsage.COPY_DST)
      commands.copyBufferToBuffer(output,0,read,0,out.byteLength)
      device.queue.submit([commands.finish()])
      await read.mapAsync(GPUMapMode.READ)
      out.set(new Uint8Array(read.getMappedRange()))
      read.unmap()
    } finally {
      const errors=await Promise.all([device.popErrorScope(),device.popErrorScope(),device.popErrorScope()])
      const error=errors.find(Boolean)
      for(const b of buffers)if(error || (b!==live?.output && b!==live?.domain && b!==live?.bins)) b.destroy()
      if(error) throw new Error(error.message)
    }
  }

  async function execute(bytes,words,id,groupsRequested,mesh,block,uploadedOnly=false) {
    if (closed) throw new Error("Compute host closed")
    const mod=(id && modules.get(id)) || new WebAssembly.Module(bytes)
    const sections=WebAssembly.Module.customSections(mod,"viz-lang.webgpu")
    if(sections.length!==1) throw new Error("Missing WebGPU descriptor")
    const abi=JSON.parse(decoder.decode(sections[0]))
    if (abi.abi!=="viz-lang:webgpu@1" || (id && abi.kernel!==id) ||
        !["i32","f32"].includes(abi.precision) || abi.input_stride!==abi.columns*4 ||
        abi.output_stride!==abi.marks*16 || abi.status_lane!==3)
      throw new Error("Unsupported WebGPU module layout")
    if(uploadedOnly && (!mesh||abi.stage!=="project"||abi.external_buffer!==-1))
      throw new Error("Expected an external resident WebGPU projection")
    if(id && !modules.has(id)) cache(modules,id,mod)
    const rows=words.byteLength/abi.input_stride
    if(!Number.isInteger(rows)||rows<1||rows>abi.max_rows) throw new Error("Invalid input buffer length")
    const reduced=abi.stage==="reduce"
    const outputs=reduced?groupsRequested:rows
    if(!Number.isInteger(outputs)||outputs<1||outputs>rows) throw new Error("Invalid reduction size")
    let job,values,workgroups,staging=0,reused=false
    const submit=(shader,bytes,input,n,output,m,groups)=>{
      if(job||n!==words.byteLength||m!==outputs*abi.output_stride||groups!==(reduced?outputs:Math.ceil(rows/abi.workgroup)))
        throw new Error("Invalid GPU dispatch")
      const memory=instance.exports.memory.buffer
      const code=decoder.decode(new Uint8Array(memory,shader,bytes))
      const Typed=abi.precision==="i32"?Int32Array:Float32Array
      const external=input===-1 && output===-1 && abi.external_buffer===-1
      const device=active
      if(uploadedOnly && (!external||!device||block.device!==device||!block.buffer))
        throw new Error("Uploaded input belongs to a different WebGPU device")
      let source,uploaded,result
      if(external) {
        // writeBuffer snapshots its source at the call. No typed Wasm view
        // survives until the next asynchronous compiler or data operation.
        if(device){
          if(Math.max(n,m)>Math.min(device.limits.maxStorageBufferBindingSize,device.limits.maxBufferSize))
            throw new Error("Chart exceeds WebGPU buffer limits")
          if(block && block.device===device && block.buffer){
            uploaded=block.buffer
            reused=true
          }else{
            uploaded=device.createBuffer({label:"viz-lang packed columns",size:n,usage:GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_DST})
            try{device.queue.writeBuffer(uploaded,0,words)}
            catch(error){uploaded.destroy();throw error}
            if(block){
              block.buffer?.destroy()
              block.buffer=uploaded
              block.device=device
            }
          }
          source={byteLength:n}
        }else{
          // On first use the device may still be opening. Preserve this batch.
          source=new Uint8Array(words.buffer,words.byteOffset,n).slice()
          staging=n
        }
        result=mesh?{byteLength:m}:new Uint8Array(m)
        if(!mesh)values=new Typed(result.buffer)
      }else{
        source=new Uint8Array(memory,input,n)
        result=new Uint8Array(memory,output,m)
        values=new Typed(memory,output,m/4)
        staging=n
      }
      workgroups=groups
      job=queue.then(async()=>{
        try{return await run(device||await(opening??=open()),abi,code,source,result,groups,mesh,uploaded,reused)}
        finally{if(!block)uploaded?.destroy()}
      })
      queue=job.catch(()=>{})
      return 0
    }
    const instance=new WebAssembly.Instance(mod,{[abi.abi]:{submit}})
    if(instance.exports.dispatch_buffer && abi.external_buffer===-1){
      if(instance.exports.dispatch_buffer(rows,outputs)!==0 || !job)throw new Error("Wasm rejected the buffer dispatch")
    }else{
      if(uploadedOnly)throw new Error("Missing external WebGPU buffer dispatch")
      const ptr=instance.exports.reserve(rows,outputs)
      if(ptr<0) throw new Error("Wasm input allocation failed")
      new Uint8Array(instance.exports.memory.buffer,ptr,words.byteLength).set(new Uint8Array(words.buffer,words.byteOffset,words.byteLength))
      if(instance.exports.dispatch(rows)!==0 || !job) throw new Error("Wasm rejected the dispatch")
    }
    try {const resident=await job; if(resident)return {resident,abi,rows,workgroups}}
    catch(e) {
      if(opening) await opening.catch(()=>{opening=undefined})
      throw e
    }
    // Reject the entire batch before anyone can observe a partial projection.
    for(let i=0;i<values.length;i+=4) {
      const status=values[i+abi.status_lane]
      if(status!==0 && status!==1) throw new Error("GPU range or contract guard failed at row "+Math.floor(i/(4*abi.marks)))
      if(!Number.isFinite(values[i])||!Number.isFinite(values[i+1])||!Number.isFinite(values[i+2]))
        throw new Error("Non-finite GPU result")
    }
    return {values,abi,rows,workgroups,staging,reused}
  }

  return {
    // A device has a single error-scope stack. Serialize queue submission
    // and readback so concurrent chart edits cannot pop each other's scopes.
    device(){return opening??=open()},
    streamOperation(operation) {
      const job=queue.then(async()=>{
        if(closed)throw new Error("Compute host closed")
        return operation(await(opening??=open()))
      })
      queue=job.catch(()=>{})
      return job
    },
    acquireLinkedProjection(resident) {
      const acquire=projections.get(resident)
      if(closed||!acquire||resident.device!==active)throw new Error("Expected a live linked projection on this Runtime")
      return acquire()
    },
    dispatchUploaded(bytes,byteLength,id,mesh,block) {
      return execute(bytes,{byteLength},id,0,mesh,block,true)
    },
    dispatch(bytes,words,id,groups,mesh,block) {
      // An upload or snapshot completes before the first await. No
      // typed view into the reusable compiler instance can survive the call.
      return execute(bytes,words,id,groups,mesh,block)
    },
    destroy() {
      closed=true; pipelines.clear(); modules.clear()
      opening?.then(device=>device.destroy()).catch(()=>{})
    }
  }
}

// Import this facade in a window, a worker or Node. Checking and code
// generation never touch the DOM, request a GPU or contact a build service.
export async function createCompiler(input,options={}){
  const runtime=await createRuntime(input,{...options,compute:"wasm"})
  return Object.freeze({...runtime.compiler,destroy:runtime.destroy})
}

export async function createRuntime(input = new URL("./viz.wasm", import.meta.url), options = {}) {
  if (typeof input === "string" || input instanceof URL) {
    const response = await fetch(input)
    if (!response.ok) throw new Error(`Wasm request returned ${response.status}`)
    input = await response.arrayBuffer()
  }
  const loaded = await WebAssembly.instantiate(input, {})
  const api = (loaded.instance || loaded).exports
  const encoder = new TextEncoder()
  const decoder = new TextDecoder()
  const compute = createComputeHost()
  // Only install native receipts at construction, outside user chart/data input.
  const receipts=JSON.parse(JSON.stringify(options.receipts||[]))
  const useDevice=options.compute!=="wasm"
  const nativeModules=new Map((options.modules||[]).map(m=>[m.id,m.bytes]))
  function encode(payload) {
    const exactZero=payload.op==="preview"||payload.op==="preview_requirements"||
      payload.op==="ir"||payload.op==="brush_endpoint"||payload.op==="brush_step"||payload.op==="align_time"||!!payload.chart?.interaction?.guides?.length
    const bytes = encoder.encode(JSON.stringify(payload, (_, v) => {
      if (typeof v === "number" && !Number.isFinite(v))
        throw new ChartError({code: "E_ROW", message: "Expected a finite value or an explicit null gap"})
      if(exactZero&&Object.is(v,-0)){
        if(!JSON.rawJSON)throw new ChartError(payload.op==="ir"?
          {code:"E_ARG",message:"This host cannot preserve signed zero for this input"}:
          {code:payload.op==="preview_requirements"?"E_ASSERTION_EDIT":"E_INTERACTION",
            message:"This host cannot preserve a signed zero in the request"})
        return JSON.rawJSON("-0.0")
      }
      return v
    }))
    if (bytes.length > 32 * 1024 * 1024)
      throw new ChartError({code: "E_LIMIT", message: "Request exceeds 32 MiB"})
    return bytes
  }
  const executeContour=options.contourFormat==="json"?api.execute:(api.execute_packed??api.execute)
  const executeLayout=options.layoutFormat==="json"?api.execute:(api.execute_packed??api.execute)
  function request(bytes,execute=api.execute) {
    const pos = api.reserve(bytes.length)
    new Uint8Array(api.memory.buffer, pos, bytes.length).set(bytes)
    const ptr = execute()
    const reply = JSON.parse(decoder.decode(new Uint8Array(api.memory.buffer, ptr, api.response_len())))
    if (reply.error) throw new ChartError(reply.error)
    return reply.ok
  }
  function bind(source,name,rows,categories=[]) {
    const {chart,execution}=request(encode({op:"prepare",data:{source,name,rows,categories},receipts:[],dispatch:false}))
    // Typed identity is local to the checked definition, even for the
    // synchronous binding API. Retain its ID when rows can be carried over.
    return chart.selection_keys?reportExecution(chart,execution):chart
  }
  // Standard-library operations share the compiler used by chart blocks.
  // Callers supply named columns. The compiler decides the argument order,
  // scalar types, workgroup geometry and permitted narrowing.
  const kernels=new Map()
  function compileScalar(source,name,gpu=false){
    const key=JSON.stringify([name,gpu,source])
    if(kernels.has(key))return kernels.get(key)
    const job=compileUncached(source,name,gpu).catch(e=>{kernels.delete(key);throw e})
    if(kernels.size>=24)kernels.delete(kernels.keys().next().value)
    kernels.set(key,job)
    return job
  }
  async function compileUncached(source,name,gpu){
    const info=request(encode({op:"compile",source,name,gpu,receipts}))
    const bytes=new Uint8Array(api.memory.buffer,...info.cpu).slice()
    const binary=info.module && new Uint8Array(api.memory.buffer,...info.module).slice()
    const {module,instance}=await WebAssembly.instantiate(bytes,{})
    const {id,parameters,result,abi,proof}=info
    const invoke=instance.exports[name]
    if(!gpu) return {name,id,parameters,result,module,invoke}
    const integer=result==="I64"
    async function map(columns) {
      const error=(message,details)=>new ChartError({code:"E_KERNEL_INPUT",message,definition:name,details})
      if(!columns || typeof columns!=="object" || Object.keys(columns).length!==parameters.length)
        throw error("Provide exactly the kernel's named columns")
      let count
      const arrays=parameters.map(({name:column})=>{
        if(!Object.hasOwn(columns,column))throw error("Missing column "+column)
        const src=columns[column]
        if(!Array.isArray(src) && !(ArrayBuffer.isView(src) && typeof src.length==="number"))
          throw error("Expected an array for "+column)
        if(count===undefined)count=src.length
        if(src.length!==count || count>abi.max_rows)throw error("Columns must have equal length and at most "+abi.max_rows+" rows")
        return integer?BigInt64Array.from(src,(v,row)=>{
          if(typeof v==="bigint"?BigInt.asIntN(64,v)!==v:!Number.isSafeInteger(v))
            throw error("Expected an exact i64",{row,column})
          return BigInt(v)
        }):Float64Array.from(src,(v,row)=>{
          if(!Number.isFinite(v))throw error("Expected a finite f64",{row,column})
          return v
        })
      })
      const execution={name,id,rows:count,kernel:abi.kernel,target:"Wasm",precision:integer?"i64":"f64",proved:Object.keys(proof?.proved||{})}
      const values=integer?new BigInt64Array(count):new Float64Array(count)
      if(!binary)execution.reason="No matching native proof for the integer transform"
      else if(useDevice && count){
        const packed=integer?new Int32Array(count*arrays.length):new Float32Array(count*arrays.length)
        try{
          for(let row=0,i=0;row<count;row++){
            for(const column of arrays){
              const v=column[row]
              if(integer && BigInt.asIntN(32,v)!==v) throw new Error("Input exceeds i32")
              if(!integer && (!Number.isFinite(Math.fround(v)) || (v!==0 && Math.abs(Math.fround(v))<2**-126)))
                throw new Error("Input outside normal f32 range")
              packed[i++]=Number(v)
            }
          }
          const out=await compute.dispatch(binary,packed,abi.kernel)
          for(let i=0;i<count;i++){
            if(out.values[4*i+3]!==1)throw new Error("Unexpected empty scalar result")
            const v=out.values[4*i]
            values[i]=integer?BigInt(v):v
          }
          Object.assign(execution,{target:"WebGPU compute",precision:abi.precision,approximate:!integer,workgroups:out.workgroups,
            transfers:{upload:packed.byteLength,readback:out.values.byteLength,staging:out.staging}})
          return {values,execution}
        }catch(e){execution.reason=e.message}
      }
      for(let row=0;row<count;row++){
        try{values[row]=invoke(...arrays.map(c=>c[row]))}
        catch(e){
          throw new ChartError({code:"E_KERNEL_TRAP",definition:name,details:{row},
            message:"Kernel arithmetic or contract failed at row "+row})
        }
      }
      return {values,execution}
    }
    return {name,id,parameters,result,abi,proof,map}
  }
  const std=Object.freeze({
    wasm:Object.freeze({compile:(source,name)=>compileScalar(source,name)}),
    gpu:Object.freeze({compile:(source,name)=>compileScalar(source,name,true),
      async map(source,name,columns){return (await compileScalar(source,name,true)).map(columns)}})
  })
  function reportExecution(chart,execution) {
    const stages=[]
    const op=execution.operations
    const gpu=execution.target==="WebGPU compute"
    const device=gpu?"WebGPU":"Wasm"
    const add=(operation,backend,precision)=>stages.push({operation,backend,precision})
    add(execution.input.format+" input","Wasm","typed")
    add("Missing · "+op.missing,"Wasm","schema")
    if(op.summary){
      if(op.summary.group)add("Group by "+op.summary.group,"Wasm","keys")
      add(op.summary.aggregates.map(a=>a.kind+" → "+a.alias).join(", "),device,execution.precision)
      if(op.summary.sort)add("Sort by "+op.summary.sort,"Wasm","stable")
      add("Coordinates","Wasm","f64")
    }else{
      if(op.filter)add("Filter",device,execution.precision)
      add("Transform and project",device,execution.precision)
    }
    if(execution.sampling)add("Sample · minmax ("+execution.sampling.budget+")","Wasm","reference")
    if(chart.uncertainty||chart.has_uncertainty)add("Uncertainty bounds","Wasm","reference")
    const facetCount=chart.facets?.length??chart.facet_count
    if(facetCount)add("Facet · "+facetCount+" shared scales","Wasm","reference")
    add("Layout",execution.resident?"WebGPU":"Wasm",execution.resident?"f32":"reference")
    execution.stages=stages
    execution.transfers??={upload:0,readback:0}
    chart.execution=execution
    return chart
  }
  const checkedLinkedCharts=new WeakMap()
  const compactors=new Set(),children=new Set(),replacements=new Set()
  function registerLinked(chart,source,name,kernel,readActivity) {
    const resident=chart.resident
    const {bins,domain,device,output,shader,links,linkedHistogram,projectionDensity}=resident
    const {projection:[x,y],histogram,bins:count}=links
    const rows=resident.grid.points,counted=!!resident.compacted
    let density
    const origin={source,name,kernel,resident,rows,counted,readActivity,producer:++producerSerial,
      outputs:new Map(),pending:new Set(),replacements:new Map(),
      valid:()=>!destroyed&&linkedOrigins.get(resident)===origin&&resident.bins===bins&&
        resident.domain===domain&&resident.output===output&&resident.device===device&&resident.shader===shader&&
        resident.linkedHistogram===linkedHistogram&&resident.grid.points===rows&&!!resident.compacted===counted&&
        resident.links.bins===count&&resident.links.histogram===histogram&&
        resident.links.projection[0]===x&&resident.links.projection[1]===y,
      densityPort(){
        return origin.valid()&&resident.projectionDensity===projectionDensity?
          linkedDensityPorts.get(resident):undefined
      },
      density(){
        if(!origin.valid()||resident.projectionDensity!==projectionDensity)
          throw Error("Expected the current checked projection density plan")
        if(!density){
          const result=request(encode({op:"projection_density",source,name,counted,shader_hash:projectionDensity.shaderHash}))
          if(result?.shaderHash!==projectionDensity.shaderHash||result.counted!==counted||typeof result.suffix!=="string")
            throw Error("Expected the checked density shader for this projection")
          density=result.suffix
        }
        return density
      },
    }
    linkedOrigins.set(resident,origin)
    checkedLinkedCharts.set(chart,origin)
  }
  function rememberLinked(chart,source,name) {
    if(chart.resident?.links && chart.execution.plan?.links)
      registerLinked(chart,source,name??chart.execution.name,chart.execution.kernel)
    return chart
  }
  async function project(source,name,rows,categories=[],ipc,options={},pinned) {
    const block=options.block
    const snapshot=encode({op:"prepare",data:{source,name,rows,categories,snapshot:pinned},ipc,block:block?.desc,receipts,dispatch:useDevice,retain:!!options.resident})
    const prepared=request(snapshot)
    const {chart,execution,module,packed,labels}=prepared
    if(!module) return reportExecution(chart,execution)
    try {
      // Native export can supply the validated module from the checked
      // revision. Ignore any packet whose kernel identity has changed.
      const native=nativeModules.get(execution.kernel)
      const binary=native||new Uint8Array(api.memory.buffer,...module)
      execution.cache.native_module=!!native
      const words=new Uint32Array(api.memory.buffer,...packed)
      const {values,abi,rows:count,workgroups,resident,staging,reused}=await compute.dispatch(binary,words,execution.kernel,
        labels.length,options.resident && prepared.mesh,block)
      if(resident){
        Object.assign(execution,{target:"WebGPU compute",precision:abi.precision,workgroups,
          approximate:abi.precision==="f32",abi:abi.abi,resident:true,transfers:resident.transfers})
        // The handles are intentionally excluded from serialization.
        Object.defineProperty(chart,"resident",{value:resident,enumerable:false})
        return rememberLinked(reportExecution(chart,execution),source,name)
      }
      execution.transfers={upload:reused?0:packed[1]*4,readback:values.byteLength,staging}
      let model=chart
      if(abi.stage==="reduce"){
        const dest=api.result_words(values.length)
        if(!dest)throw new Error("No room for reduction results")
        new Float32Array(api.memory.buffer,dest,values.length).set(values)
        const reduced=request(encode({op:"finish",source,name:execution.name,labels,counts:execution.groups}))
        execution.groups=reduced.groups
        model=reduced.chart
      }else{
        if(abi.marks!==chart.series.length) throw new Error("Unexpected series count")
        for (let row=0,i=0;row<count;row++){
          for(const s of chart.series){
            s.points.push(values[i+3]===1?[values[i],values[i+1],values[i+2]]:null)
            i+=4
          }
        }
      }
      Object.assign(execution,{target:"WebGPU compute",precision:abi.precision,workgroups,
        approximate:abi.precision==="f32",abi:abi.abi})
      return reportExecution(model,execution)
    } catch(error) {
      // A resident request cannot silently turn into host geometry on device failure.
      if(options.resident)throw error
      // A compute-only retry must use the exact snapshot, even with overlapping edits.
      const payload=JSON.parse(decoder.decode(snapshot))
      payload.dispatch=false
      const fallback=request(encode(payload))
      return reportExecution(fallback.chart,{...execution,groups:fallback.execution.groups,reason:error.message||String(error)})
    }
  }
  async function ipcInput(input,action) {
    let retained=false
    const id=api.ipc_open()
    if(!id)throw new Error("Too many open Arrow streams")
    const write=chunk=>{
      const view=ArrayBuffer.isView(chunk)?new Uint8Array(chunk.buffer,chunk.byteOffset,chunk.byteLength):
        chunk instanceof ArrayBuffer?new Uint8Array(chunk):null
      if(!view)throw new TypeError("Arrow IPC input must contain raw bytes")
      if(!view.length)return
      if(view.byteLength>128*1024*1024)throw new Error("IPC input exceeds 128 MiB")
      const pos=api.ipc_append(id,view.byteLength)
      if(!pos)throw new Error("IPC buffer limit exceeded")
      new Uint8Array(api.memory.buffer,pos,view.length).set(view)
    }
    try{
      if(ArrayBuffer.isView(input)||input instanceof ArrayBuffer)write(input)
      else if(input?.getReader){
        const reader=input.getReader()
        try{
          for(;;){
            const {done,value}=await reader.read()
            if(done)break
            write(value)
          }
        }finally{reader.releaseLock()}
      }else if(input?.[Symbol.asyncIterator]){
        for await(const chunk of input)write(chunk)
      }else if(input?.stream)return await ipcInput(input.stream(),action)
      else throw new TypeError("Expected Arrow IPC bytes, Blob or ReadableStream")
      const result=await action(id)
      if(result?.resident){
        retained=true
        result.resident.releaseInput=()=>{if(retained){retained=false;api.ipc_close(id)}}
      }
      return result
    }finally{if(!retained)api.ipc_close(id)}
  }
  // Only this instance can access its table handles. A retained table
  // remains immutable while edits reuse its GPU storage and schema check.
  const blocks=new Map()
  function table(columns,data){
    if(destroyed)throw new ChartError({code:"E_DENSE",message:"Runtime closed"})
    const precision=data instanceof Float32Array?"f32":data instanceof Int32Array?"i32":null
    if(!precision||!Array.isArray(columns)||!columns.length||!columns.every(c=>typeof c==="string")||
      new Set(columns).size!==columns.length||!data.length||data.length%columns.length)
        throw new ChartError({code:"E_DENSE_SHAPE",message:"Expected named columns and complete Float32Array or Int32Array rows"})
    const id=api.dense_open(data.length)
    if(!id)throw new ChartError({code:"E_LIMIT",message:"Dense input storage exhausted"})
    new Uint32Array(api.memory.buffer,api.dense_ptr(id),data.length)
      .set(new Uint32Array(data.buffer,data.byteOffset,data.length))
    const desc=Object.freeze({id,precision,columns:Object.freeze(columns.slice())})
    const block={desc,closed:false,users:0}
    function release(){
      if(!block.closed||block.users)return
      block.buffer?.destroy()
      api.dense_close(desc.id)
      blocks.delete(handle)
    }
    const handle=Object.freeze({columns:desc.columns,precision,rows:data.length/columns.length,byteLength:data.byteLength,
      destroy(){if(!block.closed){block.closed=true;release()}}})
    blocks.set(handle,Object.assign(block,{release}))
    return handle
  }
  function checkedBlock(handle){
    const block=blocks.get(handle)
    if(!block||block.closed)throw new ChartError({code:"E_DENSE",message:"Table has been closed or belongs to a different runtime"})
    return block
  }
  async function prepareTable(source,name,handle,opts={}){
    const block=checkedBlock(handle)
    block.users++
    let keep=false
    const release=()=>{block.users--;block.release()}
    try{
      if(useDevice)await compute.device()
      const result=await project(source,name,[],[],null,{...opts,resident:opts.resident??true,block})
      if(result?.resident){result.resident.releaseInput=release;keep=true}
      return result
    }finally{if(!keep)release()}
  }
  const ir=(source,name,args)=>request(encode({op:"ir",source,name,args}))
  const irTrace=(source,name,args)=>request(encode({op:"ir",source,name,args,trace:true}))
  const irFlow=(source,name)=>request(encode({op:"ir",source,name,flow:true}))
  const graph=(source,name)=>request(encode({op:"graph",source,name}))
  const graphFlow=(source,name,focus)=>request(encode({op:"graph_flow",source,name,focus}))
  const fractionSource="use std::charts::brush_fraction;"
  function histogramPlan(source,name,rows,{source:consumer=fractionSource,name:chart="brush_fraction",counted=false,port}={},kernel){
    return request(encode({op:"histogram_chart",source,name,rows,counted,port,kernel,consumer,chart}))
  }
  const compiler=Object.freeze({
    library:()=>request(encode({op:"catalog"})),
    closure:(source,name)=>request(encode({op:"closure",source,name})),
    evaluate(source,name,argumentsJson){
      if(typeof argumentsJson!=="string")throw TypeError("Pass JSON argument text to preserve signed 64-bit integers")
      return request(encode({op:"evaluate",source,name,arguments:argumentsJson}))
    },
    histogramChart:(source,name,rows,options)=>histogramPlan(source,name,rows,options),
    projectionDensity:(source,name,counted=false)=>request(encode({op:"projection_density",source,name,counted})),
    fields:(source,name)=>request(encode({op:"fields",source,name})),
    reviewArrow(before,after,key){
      if(destroyed)throw new Error("Runtime closed")
      return request(encode({op:"review_arrow",before,after,key}))
    },
    reviewData(before,after){
      if(destroyed)throw new Error("Runtime closed")
      return request(encode({op:"review_data",before,after}))
    },
    snapshotData(json,data_id){
      if(typeof json!=="string"||typeof data_id!=="string")
        throw TypeError("Pass the original Studio JSON text and fingerprint")
      return request(encode({op:"snapshot_data",input:{json,data_id}}))
    },
    previewRequirements(source,name,input_json,fixture_review_json,fixture,edits=[]){
      if(typeof input_json!=="string"||typeof fixture_review_json!=="string")
        throw TypeError("Pass the original snapshot JSON strings to review requirements")
      return request(encode({op:"preview_requirements",source,name,input_json,fixture_review_json,fixture,edits}))
    },
    reviewFixtures(source,name,input_json,fixture_review_json){
      if(typeof input_json!=="string"||typeof fixture_review_json!=="string")
        throw TypeError("Pass the original snapshot JSON strings to review fixtures")
      return request(encode({op:"review_fixtures",source,name,input_json,fixture_review_json}))
    },
    preview:(source,name,fields)=>request(encode({op:"preview",source,name,fields})),
    check:source=>request(encode({op:"analyze",source})),
    ir,
    irFlow,
    irTrace,
    graph,
    graphFlow,
    compile(source,name,target="auto"){
      const {binary,...output}=request(encode({op:"emit",source,name,target,receipts}))
      const bytes=new Uint8Array(api.memory.buffer,...binary).slice()
      return {...output,bytes,module:new WebAssembly.Module(bytes)}
    },
    memoryBytes:()=>api.memory.buffer.byteLength
  })
  let streamer,destroyed=false
  // Compile each checked geometry function once per runtime. Frame paints
  // call its scalar Wasm export directly, without a compiler or JSON request.
  const easings=new Map()
  let timelineKernel
  function timelineFrame(elapsedMs,periodMs,last){
    if(destroyed)throw new Error("Runtime closed")
    if(!Number.isSafeInteger(elapsedMs)||elapsedMs<0||elapsedMs>3_000_000_000||
      !Number.isInteger(periodMs)||periodMs<16||periodMs>60_000||
      !Number.isInteger(last)||last<0||last>=50_000)
      throw new ChartError({code:"E_INTERACTION",message:"Invalid playback time, period or observation count"})
    if(!timelineKernel){
      const {module}=compiler.compile("use std::geometry::timeline_frame;","timeline_frame","wasm")
      timelineKernel=new WebAssembly.Instance(module).exports.timeline_frame
    }
    return Number(timelineKernel(BigInt(elapsedMs),BigInt(periodMs),BigInt(last)))
  }
  function selectionEase(easing,t){
    if(destroyed)throw new Error("Runtime closed")
    if(!["linear","smoothstep"].includes(easing)||!Number.isFinite(t)||t<0||t>1)
      throw new ChartError({code:"E_INTERACTION",message:"Use linear or smoothstep with progress from 0 through 1"})
    let ease=easings.get(easing)
    if(!ease){
      const name="ease_"+easing
      const {module}=compiler.compile("use std::geometry::"+name+";",name,"wasm")
      ease=new WebAssembly.Instance(module).exports[name]
      easings.set(easing,ease)
    }
    return ease(t)
  }
  async function prepareArrowStream(...args){
    const factory=typeof createArrowStreamer==="function"
      ?createArrowStreamer
      :(await import("./stream.js")).createArrowStreamer
    if(destroyed)throw new Error("Runtime closed")
    streamer??=factory({api,request:payload=>request(encode(payload)),compute,reportExecution,enabled:useDevice})
    return rememberLinked(await streamer.prepare(...args),args[0],args[1])
  }
  async function prepareLinkedCompaction(chart,{sourceIndex=false,sourceGrid=null}={}) {
    const grid=sourceGrid===null?null:{canvas:sourceGrid.canvas,columns:sourceGrid.columns}
    const origin=checkedLinkedCharts.get(chart)
    if(!origin?.valid()||origin.counted)throw new Error("Expected this Runtime's live checked linked chart")
    const lease=compute.acquireLinkedProjection(origin.resident)
    try{
      const factory=typeof createLinkedCompaction==="function"
        ?createLinkedCompaction
        :(await import("./compact.js")).createLinkedCompaction
      if(destroyed)throw new Error("Runtime closed")
      const recipe=request(encode({op:"linked_compaction",source:origin.source,name:origin.name,kernel:origin.kernel}))
      const workspace=await factory({chart,source:origin.resident,recipe,lease,compute,linkedDistribution,
        sourceIndex,sourceGrid:grid,onCreated:(next,readActivity)=>registerLinked(next,origin.source,origin.name,origin.kernel,readActivity),
        onDestroy:(graph,resident)=>{retireLinkedResident(resident);compactors.delete(graph)}})
      if(destroyed){workspace.destroy();throw new Error("Runtime closed")}
      compactors.add(workspace)
      return workspace
    }catch(error){lease.release();throw error}
  }
  function histogramMemory(views){
    let sharedHistogramBytes=0,sharedDensityBytes=0,sharedDomainBytes=0,additionalPeakBytes=0
    for(const view of views){
      sharedHistogramBytes=Math.max(sharedHistogramBytes,view.sharedHistogramBytes)
      sharedDensityBytes=Math.max(sharedDensityBytes,view.sharedDensityBytes)
      sharedDomainBytes=Math.max(sharedDomainBytes,view.sharedDomainBytes)
      additionalPeakBytes+=view.additionalPeakBytes
    }
    return {sharedHistogramBytes,sharedDensityBytes,sharedDomainBytes,additionalPeakBytes,
      referencedBytes:sharedHistogramBytes+sharedDensityBytes+sharedDomainBytes+additionalPeakBytes}
  }
  const installedHistogramViews=origin=>Array.from(origin.outputs.values(),child=>child.handle.state())
  function histogramCharts(producer){
    const origin=checkedLinkedCharts.get(producer)
    if(!origin?.valid())throw Error("Expected this Runtime's live checked linked chart")
    const views=Object.fromEntries(Array.from(origin.outputs,([slot,child])=>[slot,child.handle.state()]))
    return {views,...histogramMemory(Object.values(views)),
      ...(origin.replacementPeak?{replacement:{
        logicalBytes:Array.from(origin.replacements.values()).reduce((n,a)=>n+a.logicalBytes,0),
        colorBytes:Array.from(origin.replacements.values()).reduce((n,a)=>n+a.colorBytes,0),
        ...origin.replacementPeak,
      }}:{})}
  }
  function histogramOrigin(producer,slot){
    const origin=checkedLinkedCharts.get(producer)
    if(!origin?.valid())throw Error("Expected this Runtime's live checked linked chart")
    if(slot!=="primary"&&slot!=="secondary")throw RangeError("Expected a primary or secondary chart slot")
    return origin
  }
  async function createHistogramSlot(origin,slot,{canvas,source,name,expectedId,line,attempt}){
    const port=line===undefined?undefined:"density-line"
    const recipe=histogramPlan(origin.source,origin.name,origin.rows,{source,name,counted:origin.counted,port},origin.kernel)
    if(expectedId!==undefined&&recipe.id!==expectedId)throw Error("Checked histogram chart identity changed")
    const factory=typeof createHistogramOutput==="function"?createHistogramOutput:
      (await import("./histogram-chart.js")).createHistogramOutput
    if(!origin.valid())throw Error("Histogram producer was released")
    let child
    attempt?.controller.signal.throwIfAborted()
    child=await factory({recipe,canvas,origin,compute,line,attempt,onDestroy:()=>{
      if(!child)return
      children.delete(child)
      if(origin.outputs.get(slot)===child)origin.outputs.delete(slot)
    }})
    if(!origin.valid()){
      child.destroy()
      throw Error("Histogram producer was released")
    }
    return child
  }
  function commitHistogramSlot(origin,slot,child){
    origin.outputs.set(slot,child)
    children.add(child)
    return child.handle
  }
  async function attachHistogramChart(producer,{canvas,source,name,expectedId,line,slot="primary"}={}){
    const origin=histogramOrigin(producer,slot)
    if(origin.pending.has(slot)||origin.outputs.has(slot))
      throw Error("This linked chart already supplies a histogram consumer in the "+slot+" slot")
    origin.pending.add(slot)
    try{
      const child=await createHistogramSlot(origin,slot,{canvas,source,name,expectedId,line})
      if(!origin.valid()){child.destroy();throw Error("Histogram producer was released")}
      return commitHistogramSlot(origin,slot,child)
    }finally{origin.pending.delete(slot)}
  }
  function replaceHistogramChart(producer,options){
    return replaceLinkedSlot(producer,options,false)
  }
  function replaceLinkedChart(producer,options){
    return replaceLinkedSlot(producer,options,true)
  }
  async function replaceLinkedSlot(producer,{canvas,source,name,expectedId,expected,slot="primary",line,signal}={},ports){
    const origin=histogramOrigin(producer,slot)
    const previous=origin.outputs.get(slot)
    const revision=expected&&typeof expected==="object"?Object.freeze({...expected}):null
    const selected=ports&&line!==undefined?Object.freeze({...line}):undefined
    const density=ports?origin.densityPort():null
    const densityVersion=density?.state.version,densityRange=density?.state.range
    const densityActive=density?.active,densityOwner=density?.owner
    function requireCurrent(){
      const current=previous?.handle.state().revision
      if(!origin.valid()||origin.outputs.get(slot)!==previous||!current||!revision||
        Object.keys(current).length!==Object.keys(revision).length||
        Object.keys(current).some(key=>current[key]!==revision[key])||
        ports&&(previous.selectorPending()||origin.densityPort()!==density||
          density?.state.version!==densityVersion||density?.state.range!==densityRange||
          density?.active!==densityActive||density?.owner!==densityOwner))
        throw new ChartError({code:"E_STALE",message:"Histogram chart replacement requires the current rendered slot revision"})
    }
    requireCurrent()
    if(!ports&&previous.densityLine)throw Error("Histogram chart replacement requires a histogram slot")
    if(origin.pending.has(slot))throw Error("A histogram chart update is already pending in the "+slot+" slot")
    signal?.throwIfAborted()
    const controller=new AbortController()
    const cancel=()=>controller.abort(signal.reason)
    signal?.addEventListener("abort",cancel,{once:true})
    const work={submissions:0,computePasses:0,draws:0,settingsUploadBytes:0,automaticReadbackBytes:0,
      ...(ports?{selectorUploadBytes:0,completedSubmissions:0}:{})}
    const before=ports?Object.freeze(histogramMemory(installedHistogramViews(origin))):null
    let peakLogicalBytes=0,peakColorBytes=0
    let peakAdditionalBytes=before?.additionalPeakBytes??0,peakReferencedBytes=before?.referencedBytes??0
    const attempt={controller,work,ports,logicalBytes:0,colorBytes:0,receipt:null,chargeOverlap(overlap){
      peakAdditionalBytes=Math.max(peakAdditionalBytes,overlap.additionalPeakBytes)
      peakReferencedBytes=Math.max(peakReferencedBytes,overlap.referencedBytes)
    },resources(logicalBytes,colorBytes,shared){
      attempt.logicalBytes=logicalBytes
      attempt.colorBytes=colorBytes
      attempt.memory=logicalBytes||colorBytes?{...shared,additionalPeakBytes:logicalBytes+colorBytes}:null
      peakLogicalBytes=Math.max(peakLogicalBytes,logicalBytes)
      peakColorBytes=Math.max(peakColorBytes,colorBytes)
      if(!logicalBytes&&!colorBytes)return
      const active=Array.from(origin.replacements.values())
      const peak=origin.replacementPeak??={}
      peak.peakLogicalBytes=Math.max(peak.peakLogicalBytes??0,active.reduce((n,a)=>n+a.logicalBytes,0))
      peak.peakColorBytes=Math.max(peak.peakColorBytes??0,active.reduce((n,a)=>n+a.colorBytes,0))
      const measured=active.filter(a=>a.ports)
      if(measured.length){
        const overlap=histogramMemory([...installedHistogramViews(origin),...active.flatMap(a=>a.memory?[a.memory]:[])])
        for(const a of measured)a.chargeOverlap(overlap)
      }
    }}
    const receipt=(status,nextRevision=null)=>Object.freeze({
      status,work:Object.freeze({...work}),peakLogicalBytes,peakColorBytes,
      ...(ports?{slot,fromPort:previous.densityLine?"density-line":"histogram",
        toPort:selected?"density-line":"histogram",previousRevision:revision,revision:nextRevision,
        before,after:Object.freeze(histogramMemory(installedHistogramViews(origin))),
        peakAdditionalBytes,peakReferencedBytes}:{})
    })
    origin.pending.add(slot)
    origin.replacements.set(slot,attempt)
    const releaseSlot=()=>{
      if(origin.replacements.get(slot)!==attempt)return
      origin.replacements.delete(slot)
      origin.pending.delete(slot)
    }
    controller.signal.addEventListener("abort",releaseSlot,{once:true})
    replacements.add(controller)
    let candidate
    try{
      candidate=await createHistogramSlot(origin,slot,{canvas,source,name,expectedId,line:selected,attempt})
      controller.signal.throwIfAborted()
      requireCurrent()
      await candidate.drawReplacement(previous,requireCurrent)
      controller.signal.throwIfAborted()
      requireCurrent()
      const nextRevision=candidate.handle.state().revision
      if(!nextRevision)throw Error("The replacement histogram draw is no longer current")
      const handle=commitHistogramSlot(origin,slot,candidate)
      previous.destroy()
      attempt.receipt=receipt("committed",Object.freeze(nextRevision))
      return handle
    }catch(error){
      candidate?.destroy()
      if(peakLogicalBytes||work.settingsUploadBytes||work.submissions){
        const rejected=new Error(error?.message??String(error),{cause:error})
        rejected.code=error?.code
        rejected.replacement=receipt("rejected")
        throw rejected
      }
      throw error
    }finally{
      signal?.removeEventListener("abort",cancel)
      replacements.delete(controller)
      controller.signal.removeEventListener("abort",releaseSlot)
      releaseSlot()
    }
  }
  // A layout snapshot owns a checked materialized chart in this Wasm instance.
  // Its handle never crosses the JS API. Scenes remain independent copies so
  // a later call can grow/reuse linear memory without changing an older result.
  const layouts=new Set()
  function copyScene(data,traffic){
    if(traffic)traffic.reply_json_bytes+=api.response_len()
    if(data.descriptor?.band_records){
      const [start,count]=data.descriptor.band_records
      const pairs=new Float64Array(api.memory.buffer,start,count*2)
      const bounds=new Array(count)
      for(let i=0;i<count;i++)
        bounds[i]=Number.isNaN(pairs[i*2])?null:[pairs[i*2],pairs[i*2+1]]
      delete data.descriptor.band_records
      data.descriptor.uncertainty=bounds
      if(traffic)traffic.band_copy_bytes+=pairs.byteLength
    }
    if(data.hit_records){
      // Read every value before another Wasm call can grow linear memory.
      // A returned hit has no reference to the shared staging buffers.
      const [start,count]=data.hit_records
      const [origin,boxes]=data.hit_rectangles
      const raw=api.memory.buffer
      const values=new Float64Array(raw,start,count*6)
      const positions=new Float32Array(raw,start,count*12)
      const words=new Uint32Array(raw,start,count*12)
      const bounds=new Float32Array(raw,origin,boxes*4)
      const hits=new Array(count)
      for(let i=0;i<count;i++){
        const p=i*12,j=i*6,box=words[p+11]
        const index=words[p+9],series=words[p+10]
        const pos=[positions[p+6],positions[p+7],positions[p+8]]
        const value=[values[j],values[j+1],values[j+2]]
        if(box){
          const r=4*(box-1)
          hits[i]={bounds:[bounds[r],bounds[r+1],bounds[r+2],bounds[r+3]],index,pos,series,value}
        }else hits[i]={index,pos,series,value}
      }
      data.scene.hits=hits
      if(traffic)traffic.hit_copy_bytes+=48*count+16*boxes
    }
    for(const key of ["triangles","lines","dots"]){
      const [start,len]=data[key]
      const buffer=new Float32Array(api.memory.buffer,start,len).slice()
      data.scene[key]=buffer
      if(traffic)traffic.geometry_copy_bytes+=buffer.byteLength
    }
    return data.scene
  }
  function retainLayout(chart,width,height){
    if(destroyed)throw new ChartError({code:"E_LAYOUT_HANDLE",message:"Runtime closed"})
    if(chart.resident)throw new ChartError({code:"E_LAYOUT",message:"Retained reference layout needs materialized chart coordinates"})
    return openLayout(encode({op:"layout",chart,width,height,domains:chart.domains,retain:true}))
  }
  // Explicit reference path. The chart is materialized and laid out in Wasm
  // before the first reply. Device contracts must pass through prepareTable.
  function retainTableLayout(source,name,handle,width,height){
    const block=checkedBlock(handle).desc
    return openLayout(encode({op:"layout_table",source,name,block,width,height}),handle.byteLength)
  }
  function openLayout(setup,tableBytes=0){
    const opened=request(setup,executeLayout)
    const id=opened.handle
    const traffic={profile:"viz-lang:wasm-layout@1",setup_request_bytes:setup.byteLength,
      table_input_bytes:tableBytes,retention_charge_bytes:opened.retention_charge_bytes,
      resize_request_bytes:0,resizes:0,geometry_copy_bytes:0,hit_copy_bytes:0,band_copy_bytes:0,reply_json_bytes:0,closed:false}
    let scene
    try{
      scene=copyScene(opened,traffic)
      if(opened.execution)reportExecution({...opened.descriptor},opened.execution)
    }
    catch(error){api.layout_close(id);throw error}
    const held=Object.freeze({
      descriptor:opened.descriptor,execution:opened.execution,
      get scene(){return scene},
      layout(width,height){
        if(traffic.closed||destroyed)throw new ChartError({code:"E_LAYOUT_HANDLE",message:"Layout closed"})
        const bytes=encode({op:"relayout",id,width,height})
        const reply=request(bytes,executeLayout)
        scene=copyScene(reply,traffic)
        traffic.resize_request_bytes+=bytes.byteLength
        traffic.resizes++
        return scene
      },
      report(){return {...traffic}},
      destroy(){
        if(traffic.closed)return
        traffic.closed=true
        layouts.delete(held)
        api.layout_close(id)
        scene=null
      }
    })
    layouts.add(held)
    return held
  }
  const flights=new Set()
  function flightInput(raw) {
    if(destroyed)throw new ChartError({code:"E_FLIGHT_HANDLE",message:"Runtime closed"})
    if(typeof raw!=="string")throw TypeError("Pass the original flight JSON string to preserve numeric and file identity")
    if(raw.length>1048576)throw new ChartError({code:"E_FLIGHT",message:"Flight JSON exceeds 1 MiB"})
  }
  function flightPlan(raw,spec_json){
    flightInput(raw)
    if(typeof spec_json!=="string")throw TypeError("Pass a flight-plan JSON string")
    return request(encode({op:"flight_plan",raw,spec_json}))
  }
  function flightScene(raw,expected_frame=null){
    flightInput(raw)
    const {id,metadata,timeline}=request(encode({op:"flight_open",raw,expected_frame}))
    let closed=false
    function check(){
      if(closed||destroyed)throw new ChartError({code:"E_FLIGHT_HANDLE",message:"Flight scene closed"})
    }
    try{
      const held=Object.freeze({
        ...seal(metadata),timeline:seal(timeline),raw,
        project(chart){
          check()
          return request(encode({op:"flight_project",id,chart}))
        },
        // Copy one f64 pose and optionally the thirty-second climb trace
        // before another Wasm call can reuse the scratch area.
        sample(elapsed,climb=false){
          check()
          if(!Number.isFinite(elapsed))throw new ChartError({code:"E_FLIGHT",message:"Expected finite elapsed seconds"})
          const ptr=api.flight_sample(id,elapsed,climb?1:0)
          if(!ptr)throw new ChartError({code:"E_FLIGHT_HANDLE",message:"Invalid flight handle or sample time"})
          const data=new Float64Array(api.memory.buffer,ptr,climb?29:11)
          const result={t:data[0],position:[data[1],data[2],data[3]],heading:data[4],
            pitch:data[5],bank:data[6],airspeed:data[7],wind_from:data[8],wind_speed:data[9],vertical:data[10]}
          if(climb){
            result.start_up=data[11]
            result.climb=data.slice(12)
          }
          return result
        },
        destroy(){
          if(closed)return
          closed=true
          flights.delete(held)
          api.flight_close(id)
        }
      })
      flights.add(held)
      return held
    }catch(error){api.flight_close(id);throw error}
  }
  function seal(data){
    if(data&&typeof data==="object"){
      for(const v of Object.values(data))seal(v)
      Object.freeze(data)
    }
    return data
  }
  // A volume handle keeps only a checked recipe in Wasm. The host's sample
  // snapshot feeds both the CPU slice and a single WebGPU texture upload.
  const volumes=new Set(),volumeSources=new WeakMap()
  function volumeRecipe(open,values){
    if(destroyed)throw new ChartError({code:"E_VOLUME_HANDLE",message:"Runtime closed"})
    const {id,metadata,plan,field_id,checker,samples,sample_sha256}=request(encode({op:"volume_open",...open}))
    try{
      if(samples)values=new Float32Array(api.memory.buffer,...samples).slice()
      let closed=false
      const held=Object.freeze({
        metadata:seal(metadata),plan:seal(plan),field_id,checker,
        // Expose an owned copy. Editing it never changes the checked recipe.
        get values(){return values?.slice()??null},
        // A single owner such as the volume viewer can instead take the
        // snapshot and keep the plan alone for later uniform updates.
        takeValues(){const owned=values;values=null;return owned},
        frame(size,view,inspect=null,style="ray_march"){
          if(closed||destroyed)throw new ChartError({code:"E_VOLUME_HANDLE",message:"Volume closed"})
          return request(encode({op:"volume_frame",id,size,view,inspect,style}))
        },
        column({source,name,stock}={}){
          if(closed||destroyed)throw new ChartError({code:"E_VOLUME_HANDLE",message:"Volume closed"})
          const info=seal(request(encode({op:"volume_column_plan",id,source,name,stock})))
          return Object.freeze({...info,select(spec){
            if(closed||destroyed)throw new ChartError({code:"E_VOLUME_HANDLE",message:"Volume closed"})
            return request(encode({op:"volume_column_select",id,plan:info.plan.id,request:spec}))
          }})
        },
        destroy(){
          if(closed)return
          closed=true
          values=null
          volumes.delete(held)
          const admitted=volumeSources.get(held)
          volumeSources.delete(held)
          for(const lease of admitted?.leases??[])lease.destroy()
          api.volume_close(id)
        },
      })
      volumes.add(held)
      volumeSources.set(held,{sample_sha256,leases:new Set()})
      return held
    }catch(error){api.volume_close(id);throw error}
  }
  function wireSamples(copy){
    let wire=copy
    if(new Uint8Array(new Uint32Array([1]).buffer)[0]!==1){
      wire=new DataView(new ArrayBuffer(copy.byteLength))
      copy.forEach((value,i)=>wire.setFloat32(i*4,value,true))
    }
    return wire
  }
  async function admitVolumeTexture(held,values){
    const admitted=volumeSources.get(held)
    if(!admitted||destroyed||!(values instanceof Float32Array)||values.byteLength!==held.plan.texture_bytes)
      throw new ChartError({code:"E_VOLUME_HANDLE",message:"Expected this runtime's checked volume samples"})
    const data=wireSamples(new Float32Array(values))
    const digest=await crypto.subtle.digest("SHA-256",data)
    const actual=Array.from(new Uint8Array(digest),v=>v.toString(16).padStart(2,"0")).join("")
    if(actual!==admitted.sample_sha256)throw new ChartError({code:"E_STALE",message:"Volume samples differ from the admitted grid"})
    return compute.streamOperation(async device=>{
      if(destroyed||volumeSources.get(held)!==admitted)
        throw new ChartError({code:"E_VOLUME_HANDLE",message:"Volume closed"})
      const size=held.plan.dimensions
      let texture,failed
      for(const scope of ["internal","out-of-memory","validation"])device.pushErrorScope(scope)
      try{
        texture=device.createTexture({label:"Checked scalar volume",dimension:"3d",format:"r32float",size,
          usage:GPUTextureUsage.COPY_DST|GPUTextureUsage.TEXTURE_BINDING})
        device.queue.writeTexture({texture},data,{bytesPerRow:size[0]*4,rowsPerImage:size[1]},size)
      }catch(error){failed=error}
      const errors=await Promise.all([device.popErrorScope(),device.popErrorScope(),device.popErrorScope()])
      const issue=failed??errors.find(Boolean)
      if(issue||volumeSources.get(held)!==admitted){
        texture?.destroy()
        throw new ChartError({code:"E_VOLUME_HANDLE",message:issue?.message??"Volume closed"})
      }
      let closed=false
      const lease=Object.freeze({texture,device,grid:held.plan.grid,
        valid:()=>!closed&&!destroyed&&volumeSources.get(held)===admitted,
        destroy(){
          if(closed)return
          closed=true
          admitted.leases.delete(lease)
          void device.queue.onSubmittedWorkDone().catch(()=>{}).then(()=>texture.destroy())
        },
      })
      admitted.leases.add(lease)
      return lease
    })
  }
  async function volumeGrid(metadata,values){
    if(!(values instanceof Float32Array)||values.byteLength>8*1024*1024)
      throw new ChartError({code:"E_VOLUME",message:"Expected up to 8 MiB of Float32 samples"})
    // Snapshot before crossing an async boundary, including shared input.
    const copy=new Float32Array(values)
    return ipcInput(wireSamples(copy),ipc=>volumeRecipe({metadata,ipc},copy))
  }
  async function contours(spec,values){
    if(destroyed)throw new ChartError({code:"E_VOLUME_HANDLE",message:"Runtime closed"})
    if(!(values instanceof Float32Array)||values.length>128*128)
      throw new ChartError({code:"E_CONTOUR",message:"Expected one plane of up to 128 × 128 Float32 samples"})
    const wire=wireSamples(new Float32Array(values))
    return ipcInput(wire,ipc=>{
      const result=request(encode({op:"contours",spec,ipc}),executeContour)
      if(result.segment_records){
        const [start,count]=result.segment_records
        if(count!==result.stats.segments||!Number.isSafeInteger(count)||count<0||count>2*127*127)
          throw new ChartError({code:"E_CONTOUR",message:"Invalid contour record count"})
        // Copy before any await or another Wasm call. Subsequent planes
        // reuse this storage, while every public result owns its arrays.
        const values=new Float64Array(api.memory.buffer,start,4*count)
        const rows=new Array(count)
        for(let i=0,at=0;i<count;i++,at+=4)
          rows[i]=[values[at],values[at+1],values[at+2],values[at+3]]
        result.segments=rows
        delete result.segment_records
      }
      return result
    })
  }
  return {
    flightPlan,flightScene,selectionEase,timelineFrame,
    brushEndpoint:(brush,endpoint,value)=>request(encode({op:"brush_endpoint",brush,endpoint,value})),
    brushStep:(brush,endpoint,steps)=>request(encode({op:"brush_step",brush,endpoint,steps})),
    volumeGrid,admitVolumeTexture,contours,
    thermalVolume:()=>volumeRecipe({}),
    volumeProfile(scene,axis=2,voxel=null,expectedGrid=null,expectedIdentity=null){
      if(destroyed)throw new ChartError({code:"E_VOLUME_HANDLE",message:"Runtime closed"})
      return request(encode({op:"volume_profile",scene,request:{axis,voxel,
        expected_grid:expectedGrid,expected_identity:expectedIdentity}}))
    },
    ridgeProfile(spec){
      if(destroyed)throw new ChartError({code:"E_RIDGE_PROFILE",message:"Runtime closed"})
      return request(encode({op:"ridge_profile",request:spec}))
    },
    alignTime:(source,spec)=>request(encode({op:"align_time",source,request:spec})),
    signalLag(input,spec){
      if(destroyed)throw new ChartError({code:"E_SIGNAL",message:"Runtime closed"})
      return request(encode({op:"signal_lag",input,request:spec}))
    },
    volumeShader:(style="ray_march")=>request(encode({op:"volume_shader",style})),
    retainLayout:typeof api.layout_close==="function"?retainLayout:undefined,
    retainTableLayout:typeof api.execute_packed==="function"?retainTableLayout:undefined,
    compiler,std,bind,table,prepareTable,prepareArrowStream,prepareLinkedCompaction,attachHistogramChart,replaceHistogramChart,replaceLinkedChart,histogramCharts,device:()=>compute.device(),
    prepare:(source,name,rows,categories=[],opts={})=>project(source,name,rows,categories,null,opts),
    prepareSnapshot(source,name,json,data_id,opts={}){
      if(typeof json!=="string"||typeof data_id!=="string")
        throw TypeError("Pass the original Studio JSON text and fingerprint")
      return project(source,name,[],[],null,opts,{json,data_id})
    },
    exportArrow(table,options={}){
      const {desc:block}=checkedBlock(table)
      if(!options||typeof options!=="object"||Array.isArray(options)||
        Object.keys(options).some(key=>!["metadata","fields","batchRows"].includes(key)))
        throw new ChartError({code:"E_ARROW_EXPORT",message:"Expected Arrow metadata, fields and optional batchRows"})
      const {metadata={},fields={},batchRows:batch_rows}=options
      const record=value=>value&&typeof value==="object"&&
        (Object.getPrototypeOf(value)===null||Object.getPrototypeOf(value)===Object.prototype)
      const strings=value=>record(value)&&Object.values(value).every(v=>typeof v==="string")
      if(!strings(metadata)||!record(fields)||!Object.values(fields).every(strings)||
         (batch_rows!==undefined&&(!Number.isSafeInteger(batch_rows)||batch_rows<1)))
        throw new ChartError({code:"E_ARROW_EXPORT",message:"Expected string metadata and a positive integer batchRows"})
      const {bytes}=request(encode({op:"export_arrow",block,metadata,fields,batch_rows}))
      try{return new Uint8Array(api.memory.buffer,...bytes).slice()}
      finally{api.arrow_export_close()}
    },
    inspectArrow:(input,{sha256=false}={})=>ipcInput(input,ipc=>request(encode({op:"inspect",ipc,sha256}))),
    prepareArrow:(source,name,input,categories=[],opts={})=>ipcInput(input,ipc=>project(source,name,[],categories,ipc,opts)),
    ir,
    irFlow,
    irTrace,
    graph,
    graphFlow,
    decodeGltf:bytes=>ipcInput(bytes,ipc=>request(encode({op:"decode_gltf",ipc}))),
    linkLayout:(width,height)=>request(encode({op:"link_layout",width,height})),
    lunarCatalogues:(gazetteer,apollo)=>request(encode({op:"lunar_catalogues",gazetteer,apollo})),
    planet:()=>request(encode({op:"planet"})),
    orbit:(day,{elements,path}={})=>request(encode({op:"orbit",day,elements,path})),
    sphere:points=>request(encode({op:"sphere",points})),
    match:spec=>request(encode({op:"match",request:spec})),
    flowProfile(spec){
      if(destroyed)throw new ChartError({code:"E_FLOW",message:"Runtime closed"})
      return request(encode({op:"flow_profile",request:spec}))
    },
    linkedNormalize(points,expected){
      if(destroyed)throw new ChartError({code:"E_LINK_NORMALIZATION",message:"Runtime closed"})
      const normalized=request(encode({op:"linked_normalize",points,expected})).points
      return new Float32Array(api.memory.buffer,...normalized).slice()
    },
    flowCanvas(spec){
      if(destroyed)throw new ChartError({code:"E_FLOW",message:"Runtime closed"})
      const {rows}=request(encode({op:"flow_canvas",request:spec}))
      return new Float64Array(api.memory.buffer,...rows).slice()
    },
    flowClock(start_s,dt_s,steps){
      if(destroyed)throw new ChartError({code:"E_FLOW",message:"Runtime closed"})
      return request(encode({op:"flow_clock",start_s,dt_s,steps}))
    },
    flowSeeds(recipe){
      if(destroyed)throw new ChartError({code:"E_FLOW",message:"Runtime closed"})
      const {points,sha256}=request(encode({op:"flow_seeds",recipe}))
      return {points:new Float32Array(api.memory.buffer,...points).slice(),sha256}
    },
    flowField:(source,{u,v,advance})=>request(encode({op:"flow_field",source,u,v,advance})),
    referenceSample:(source,name,rows)=>request(encode({op:"reference_sample",source,name,rows})),
    compare:(source,spec)=>request(encode({op:"compare",source,spec})),
    evaluatePair(source,name,fixture_json){
      if(typeof fixture_json!=="string")throw TypeError("Pass the original fixture_json string to preserve numeric identity")
      return request(encode({op:"evaluate_pair",source,name,fixture_json}))
    },
    memoryBytes:()=>api.memory.buffer.byteLength,
    layout(chart, width, height, ranges) {
      const data = request(encode({op: "layout", chart, width, height, ranges, domains:chart.domains}),executeLayout)
      return copyScene(data)
    },
    destroy() {
      destroyed=true
      easings.clear()
      for(const held of layouts)held.destroy()
      for(const held of volumes)held.destroy()
      for(const held of flights)held.destroy()
      streamer?.destroy()
      for(const controller of replacements)controller.abort(new ChartError({
        code:"E_STALE",message:"Runtime closed during histogram replacement",
      }))
      for(const child of children)child.destroy()
      for(const workspace of compactors)workspace.destroy()
      for(const handle of blocks.keys())handle.destroy()
      compute.destroy()
    }
  }
}

// CSS-pixel camera. Positive Y points toward the back of the floor.
export function camera(width, height, spatial, view) {
  const scale = Math.min(width / 3.36, height / 2.94) * view.zoom
  const c = Math.cos(view.yaw), s = Math.sin(view.yaw)
  const cp = Math.cos(view.pitch), sp = Math.sin(view.pitch)
  return {
    width, height, spatial,
    uniforms: [width, height, scale, +spatial, c, s, cp, sp],
    project([x,y,z]) {
      if (!spatial) return [x,y,0]
      const far = s*x + c*y
      return [
        width/2 + (c*x - s*y) * scale,
        height/2 - (sp*far + cp*z) * scale,
        cp*far - sp*z
      ]
    }
  }
}

const wgsl = /* wgsl */ `
struct Settings {
    viewport: vec4f,
    rotation: vec4f,
    palette: array<vec4f,8>,
    dot_progress: f32
}
@group(0) @binding(0) var<uniform> settings: Settings;
struct Varying {
    @builtin(position) position: vec4f,
    @location(0) color: vec4f,
    @location(1) offset: vec2f
}

fn project(p: vec3f) -> vec4f {
    let wh = settings.viewport.xy;
    if settings.viewport.w < 0.5 {
        return vec4f(2.0*p.x/wh.x-1.0,1.0-2.0*p.y/wh.y,0.5,1.0);
    }
    let r = settings.rotation;
    let back = r.y*p.x + r.x*p.y;
    let flat = vec2f(r.x*p.x-r.y*p.y, r.w*back+r.z*p.z);
    return vec4f(flat * 2.0 * settings.viewport.z / wh,
                 0.5 + (r.z*back-r.w*p.z)*0.25, 1.0);
}
@vertex fn vertex(@location(0) point: vec4f) -> Varying {
    return Varying(project(point.xyz),settings.palette[u32(point.w)],vec2f(0.0));
}
@vertex fn wire(@location(0) point: vec4f) -> Varying {
    var position = project(point.xyz);
    if settings.viewport.w > 0.5 { position.z -= 0.00035; }
    return Varying(position,settings.palette[u32(point.w)],vec2f(0.0));
}
fn plot_dot(point: vec4f, radius: f32, i: u32) -> Varying {
    let corners = array(vec2f(-1,-1), vec2f(1,-1), vec2f(1,1),
                        vec2f(-1,-1), vec2f(1,1), vec2f(-1,1));
    var position = project(point.xyz);
    let d = corners[i];
    position = vec4f(position.xy + d * (2.0 * radius) / settings.viewport.xy,
                     position.z - 0.0005, 1);
    return Varying(position,settings.palette[u32(point.w)],d);
}
@vertex fn dot_vertex(@location(0) point: vec4f, @location(1) radius: f32,
                      @builtin(vertex_index) i: u32) -> Varying {
    return plot_dot(point,radius,i);
}
@vertex fn moving_dot(@location(0) point: vec4f, @location(1) radius: f32,
                     @location(2) origin: vec2f, @builtin(vertex_index) i: u32) -> Varying {
    let position = mix(origin,point.xy,settings.dot_progress);
    return plot_dot(vec4f(position,point.zw),radius,i);
}
@fragment fn pigment(in: Varying) -> @location(0) vec4f {
    if dot(in.offset,in.offset) > 1.0 { discard; }
    return in.color;
}
`

function rgb(hex) {
  if (!/^#[0-9a-f]{6}$/i.test(hex)) throw new Error("Palette entries must be six-digit hex colors")
  return [1,3,5].map(i => parseInt(hex.slice(i, i+2), 16) / 255).concat(1)
}

export async function webGPU(canvas, colors, onLost, runtime) {
  if (!navigator.gpu) throw new Error("WebGPU is unavailable in this context")
  const device = await runtime.device()
  const gpu = canvas.getContext("webgpu")
  if (!gpu) { throw new Error("Canvas has no WebGPU context") }
  let closed = false
  device.lost.then(info => { if (!closed) onLost(info.message || "Device lost") })
  const format = navigator.gpu.getPreferredCanvasFormat()
  gpu.configure({device,format,alphaMode:"opaque"})
  device.pushErrorScope("validation")
  const shader = device.createShaderModule({label:"viz-lang plot",code:wgsl})
  const settings = device.createBuffer({size:176,usage:GPUBufferUsage.UNIFORM|GPUBufferUsage.COPY_DST})
  const layout = device.createBindGroupLayout({entries:[
    {binding:0, visibility:GPUShaderStage.VERTEX, buffer:{type:"uniform"}}
  ]})
  const pipelineLayout = device.createPipelineLayout({bindGroupLayouts:[layout]})
  const bindings = device.createBindGroup({layout,entries:[{binding:0,resource:{buffer:settings}}]})
  const count = 4
  const makePipeline=(label,entryPoint,buffers,topology="triangle-list")=>device.createRenderPipeline({
    label,layout:pipelineLayout,
    vertex:{module:shader,entryPoint,buffers},
    fragment:{module:shader,entryPoint:"pigment",targets:[{format}]},
    primitive:{topology},
    depthStencil:{format:"depth24plus",depthWriteEnabled:true,depthCompare:"less-equal"},
    multisample:{count}
  })
  const position={shaderLocation:0,offset:0,format:"float32x4"}
  const markLayout={arrayStride:16,stepMode:"vertex",attributes:[position]}
  const dotLayout={arrayStride:20,stepMode:"instance",attributes:[position,
    {shaderLocation:1,offset:16,format:"float32"}]}
  const pipelines={
    lines:makePipeline("lines","wire",[markLayout],"line-list"),
    triangles:makePipeline("triangles","vertex",[markLayout]),
    dots:makePipeline("dots","dot_vertex",[dotLayout]),
  }
  const error = await device.popErrorScope()
  if (error) {closed=true; settings.destroy();gpu.unconfigure();throw new Error(error.message)}
  const buffers = {}

  let depth, target, sizeKey, previous, meshGroup, lastMesh
  let dotPipeline, originBuffer, originArray, dotArray, motionSettingsActive=false, lastProgress
  const motionSettings=new Float32Array(40)
  const motionPalette=[]
  const progressWord=new Float32Array(1)
  const drawingPipelines=new Map()
  let linked,density
  function releaseOrigins(){
    originBuffer?.destroy()
    originBuffer=originArray=undefined
    motionSettingsActive=false
    lastProgress=undefined
  }
  function validateMotion(scene){
    const {dotOrigins:origins,dotProgress:progress,dots}=scene
    if(origins===undefined&&progress===undefined)return false
    if(scene.spatial||scene.resident||!(origins instanceof Float32Array)||!(dots instanceof Float32Array)||
      dots.length%5!==0||origins.length!==dots.length/5*2)
      throw TypeError("Dot motion requires a materialized 2D scene and a Float32 XY origin for each dot")
    if(!Number.isFinite(progress)||progress<0||progress>1)
      throw RangeError("Dot motion progress must be finite and between 0 and 1")
    if(origins!==originArray&&!origins.every(Number.isFinite))
      throw RangeError("Dot origins must be finite")
    return origins.length>0
  }
  function uploadVertices(label,data){
    const buffer=device.createBuffer({label,size:data.byteLength,usage:GPUBufferUsage.VERTEX|GPUBufferUsage.COPY_DST})
    device.queue.writeBuffer(buffer,0,data)
    return buffer
  }
  function writeMotionSettings(cam,progress){
    let changed=!motionSettingsActive
    for(let i=0;i<8;i++){
      const value=Math.fround(cam.uniforms[i])
      if(value!==motionSettings[i]){motionSettings[i]=value;changed=true}
    }
    for(let i=0;i<colors.length;i++){
      const color=colors[i]
      if(color!==motionPalette[i]){
        motionSettings.set(rgb(color),8+i*4)
        motionPalette[i]=color
        changed=true
      }
    }
    if(changed){
      device.queue.writeBuffer(settings,0,motionSettings)
      motionSettingsActive=true
    }
    const value=Math.fround(progress)
    if(value!==lastProgress){
      progressWord[0]=value
      // The mesh uses this tail for resident parameters. Dot motion is
      // exclusive to the materialized path and uses only its first word.
      device.queue.writeBuffer(settings,160,progressWord)
      lastProgress=value
    }
  }
  const texture = (format,size) => device.createTexture({size,format,sampleCount:count,usage:GPUTextureUsage.RENDER_ATTACHMENT})
  return {
    name:"WebGPU",
    get distributionOwner(){return linked?.owner},
    ready:()=>device.queue.onSubmittedWorkDone(),
    nearest:target=>density?.nearest(target),
    inspectProjectionCell:(column,row)=>linked?.inspectDensity(column,row),
    draw(scene, cam) {
      if(closed)throw Error("WebGPU view closed")
      const moving=validateMotion(scene)
      if(!moving&&originArray)releaseOrigins()
      const size = [canvas.width, canvas.height]
      if(scene.resident?.density){
        linked?.release()
        if(!density)density=densityRenderer(device,format,gpu,colors)
        density.draw(scene,cam)
        return
      }
      density?.release()
      if(scene.resident?.links){
        if(!linked)linked=linkedRenderer(device,format,gpu,colors)
        linked.draw(scene,cam,size)
        return
      }
      linked?.release()
      if (sizeKey !== size.join()) {
        depth?.destroy()
        target?.destroy()
        depth = texture("depth24plus",size)
        target = texture(format,size)
        sizeKey = size.join()
      }
      if(!scene.resident){lastMesh=undefined;meshGroup=undefined}
      if(scene!==previous||moving&&scene.dots!==dotArray){
        for(const key of Object.keys(pipelines)){
          const data=scene[key]
          const next=data.length?uploadVertices(key,data):undefined
          buffers[key]?.destroy()
          buffers[key]=next
        }
        previous=scene
        dotArray=scene.dots
      }
      if(moving){
        dotPipeline??=makePipeline("moving dots","moving_dot",[dotLayout,{
          arrayStride:8,stepMode:"instance",attributes:[{shaderLocation:2,offset:0,format:"float32x2"}],
        }])
        if(originArray!==scene.dotOrigins){
          const next=uploadVertices("dot origins",scene.dotOrigins)
          originBuffer?.destroy()
          originBuffer=next
          originArray=scene.dotOrigins
        }
        writeMotionSettings(cam,scene.dotProgress)
      }else{
        device.queue.writeBuffer(settings,0,new Float32Array([...cam.uniforms,...colors.flatMap(rgb)]))
      }
      const encoder = device.createCommandEncoder()
      const pass = encoder.beginRenderPass({
        colorAttachments:[{view:target.createView(),resolveTarget:gpu.getCurrentTexture().createView(),
          clearValue:rgb(colors[6]),loadOp:"clear",storeOp:"discard"}],
        depthStencilAttachment:{view:depth.createView(),depthClearValue:1,depthLoadOp:"clear",depthStoreOp:"discard"}
      })
      pass.setBindGroup(0,bindings)
      for (const key of scene.spatial ? ["triangles","lines","dots"] : ["lines","triangles","dots"]) {
        if (!scene[key].length) continue
        const movingDots=moving&&key==="dots"
        pass.setPipeline(movingDots?dotPipeline:pipelines[key])
        pass.setVertexBuffer(0,buffers[key])
        if(movingDots)pass.setVertexBuffer(1,originBuffer)
        if (key==="dots") pass.draw(6,scene.dots.length/5)
        else pass.draw(scene[key].length/4)
      }
      if(scene.resident) {
        const live=scene.resident
        if(live.device!==device)throw new Error("A resident mesh must use the same device as its view")
        let meshPipeline=drawingPipelines.get(live.shader)
        if(!meshPipeline){
          const module=device.createShaderModule({code:live.shader,label:"viz-lang GPU surface"})
          meshPipeline=device.createRenderPipeline({
            label:"Resident mesh",layout:"auto",
            vertex:{module,entryPoint:"surface"},
            fragment:{module,entryPoint:"pigment",targets:[{format}]},
            primitive:{topology:"triangle-list"},
            depthStencil:{format:"depth24plus",depthWriteEnabled:true,depthCompare:"less-equal"},
            multisample:{count}
          })
          drawingPipelines.set(live.shader,meshPipeline)
        }
        if(lastMesh!==live){
          device.queue.writeBuffer(settings,160,new Uint32Array(live.uniforms))
          meshGroup=device.createBindGroup({layout:meshPipeline.getBindGroupLayout(0),entries:[
            {binding:0,resource:{buffer:live.output}},{binding:1,resource:{buffer:live.domain}},
            {binding:2,resource:{buffer:settings}}
          ]})
          lastMesh=live
        }
        pass.setPipeline(meshPipeline)
        pass.setBindGroup(0,meshGroup)
        pass.draw(live.grid.triangles*3)
      }
      pass.end()
      device.queue.submit([encoder.finish()])
    },
    destroy() {
      if(closed)return
      closed=true
      depth?.destroy(); target?.destroy()
      releaseOrigins()
      for (const b of Object.values(buffers)) b?.destroy()
      density?.destroy()
      linked?.destroy()
      settings.destroy()
      gpu.unconfigure()
    }
  }
}

// Optional reductions use the raw bins independently. A new selection
// invalidates both, even when one presentation is temporarily switched off.
function linkedDistribution(device,bins,recipe,equalTailRecipe,inspect){
  let prefix,markers,closed=false,revision=0,prefixRevision=-1,markerRevision=-1,owner
  const check=(view,expected)=>{
    if(closed||!revision||view!==owner||revision!==expected)
      throw Error("Draw the current linked distribution before inspection")
  }
  return {
    recipe,equalTailRecipe,
    get revision(){return revision},
    get bytes(){return prefix?.size??0},
    get equalTailBytes(){return markers?.size??0},
    needsHistogram(view){return view!==owner},
    needsPrefix(){return revision!==prefixRevision},
    needsEqualTail(){return revision!==markerRevision},
    acquireEqualTail(){
      if(closed)throw Error("Linked distribution closed")
      if(equalTailRecipe?.abi!=="viz-lang:linked-equal-tail@1"||
        equalTailRecipe.summaryBytes!==32||equalTailRecipe.pass.shader!=="linked"||
        equalTailRecipe.pass.dispatch!=="single")throw Error("Missing checked equal-tail plan")
      return markers??=device.createBuffer({label:"Linked rank bins",size:equalTailRecipe.summaryBytes,
        usage:GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_SRC})
    },
    acquire(){
      if(closed)throw Error("Linked distribution closed")
      if(!recipe||recipe.shader!=="linked"||recipe.dispatch!=="single")throw Error("Missing cumulative distribution plan")
      return prefix??=device.createBuffer({label:"Linked cumulative counts",size:bins.size,
        usage:GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_SRC})
    },
    submitted(view,reduced,scanned,ranked){
      owner=view
      if(reduced)revision++
      if(scanned)prefixRevision=revision
      if(ranked)markerRevision=revision
    },
    async readEqualTail(view){
      check(view,markerRevision)
      const version=revision
      const words=await inspect(markers)
      if(closed||view!==owner||version!==revision)return null
      const group=index=>{
        const [count,a,b,c]=words.subarray(index,index+4)
        if(!count&&[a,b,c].every(x=>x===equalTailRecipe.emptyBin))
          return {count,p10:null,p50:null,p90:null}
        if(!count||a>b||b>c||c>=(bins.size/4-4)/2)throw Error("Invalid linked rank bins")
        return {count,p10:a,p50:b,p90:c}
      }
      return {all:group(0),selected:group(4)}
    },
    async read(mode,view){
      const cumulative=mode==="cumulative"
      check(view,cumulative?prefixRevision:revision)
      const version=revision
      const words=await inspect(cumulative?prefix:bins)
      if(closed||view!==owner||version!==revision)return null
      const split=4+(words.length-4)/2
      return {mode,total:words[0],selected:words[1],denominator:words[2],bytes:words.byteLength,
        all:Array.from(words.subarray(4,split)),brushed:Array.from(words.subarray(split))}
    },
    destroy(){
      closed=true
      prefix?.destroy()
      markers?.destroy()
      prefix=markers=owner=undefined
    }
  }
}

// All three views consume one checked result and one GPU-resident selection.
// Keep uniforms separate from data transfers. Camera changes need no reduction.
function linkedRenderer(device,format,gpu,colors){
  const uniform=device.createBuffer({label:"Linked view",size:256,usage:GPUBufferUsage.UNIFORM|GPUBufferUsage.COPY_DST})
  const floats=new Float32Array(64), words=new Uint32Array(floats.buffer)
  const sent=new Uint32Array(words.length)
  const palette=[]
  const owner=Symbol("Linked view")
  let live,code,style,pipelines,groups,revision
  let densityPipelines,densityActive=false
  let initialized=false,newBinding=false
  function writeChangedRange(start,end,stats){
    if(initialized){
      while(start<end&&words[start]===sent[start])start++
      while(start<end&&words[end-1]===sent[end-1])end--
      if(start===end)return false
    }
    const bytes=4*(end-start)
    device.queue.writeBuffer(uniform,4*start,words.buffer,4*start,bytes)
    sent.set(words.subarray(start,end),start)
    stats.uniform_writes++
    stats.uniform_upload_bytes+=bytes
    stats.last_uniform_upload_bytes+=bytes
    return true
  }
  function suspendDensity(){
    if(!live)return
    const port=linkedDensityPorts.get(live)
    if(port?.owner===owner){
      port.active=false
      const origin=linkedOrigins.get(live)
      if(origin)for(const child of origin.outputs.values())child.suspendDensity()
    }
  }
  function bind(next){
    if(live===next)return
    if(next.device!==device)throw Error("Linked views must share a WebGPU device")
    suspendDensity()
    live=next
    newBinding=true
    densityActive=false
    live.interaction??={frames:0,render_submissions:0,histogram_dispatches:0,cumulative_dispatches:0,equal_tail_dispatches:0,uniform_writes:0,
      full_histogram_dispatches:0,brush_dispatches:0,histogram_clear_bytes:0,
      uniform_upload_bytes:0,last_uniform_upload_bytes:0,
      density_dispatches:0,density_brush_dispatches:0,density_draws:0,density_clear_bytes:0,
      density_bytes:0,density_inspection_bytes:0}
    live.interaction.uniform_buffer_bytes=uniform.size
    const marks=live.linkedMarks
    const histogram=live.linkedHistogram
    if(histogram&&histogram.abi!=="viz-lang:linked-histogram@2")throw Error("Unknown linked histogram plan")
    if(code!==live.shader||style!==marks?.style){
      code=live.shader
      style=marks?.style
      const module=device.createShaderModule({label:"viz-lang linked projections and histogram",code})
      const draw=(entryPoint,topology,blend,fragment="pigment")=>device.createRenderPipeline({
        label:"Linked "+entryPoint,layout:"auto",primitive:{topology},
        vertex:{module,entryPoint},
        fragment:{module,entryPoint:fragment,targets:[{format,blend}]}
      })
      pipelines={module,
        histogram:device.createComputePipeline({layout:"auto",compute:{module,entryPoint:histogram?.fullEntry??"histogram"}}),
        particles:draw(marks?.vertexEntry??"particles",marks?.topology??"point-list",
          {color:{srcFactor:"one",dstFactor:"one",operation:"add"},alpha:{srcFactor:"one",dstFactor:"zero",operation:"add"}},
          marks?.fragmentEntry),
        bars:draw("bars","triangle-list")
      }
    }
    const buffers=[live.output,live.domain,uniform,live.bins,live.bins]
    const extra=live.compacted?[live.countBinding]:[]
    if(live.compacted)buffers[live.countBinding]=live.countBuffer
    const make=(key,indices)=>device.createBindGroup({layout:pipelines[key].getBindGroupLayout(0),
      entries:indices.map(binding=>({binding,resource:{buffer:buffers[binding]}}))})
    groups={histogram:make("histogram",[0,1,2,3,...extra]),particles:make("particles",[0,1,2,...extra]),bars:make("bars",[2,4])}
    if(live.sourceGrid){
      const {index,settings,recipe,format:gridFormat}=live.sourceGrid
      const draw=(label,vertex,fragment,target)=>device.createRenderPipeline({
        label,layout:"auto",primitive:{topology:"triangle-list"},
        vertex:{module:pipelines.module,entryPoint:vertex},
        fragment:{module:pipelines.module,entryPoint:fragment,targets:[{format:target}]},
      })
      pipelines.sourceGrid??=draw("Linked source grid",recipe.vertexEntry,recipe.fragmentEntry,gridFormat)
      pipelines.sourceFocus??=draw("Linked source focus",recipe.focusVertex,recipe.focusFragment,format)
      const resources={rows:live.output,view:uniform,domain:live.domain,count:live.countBuffer,
        sourceIndex:index,sourceGridSettings:settings}
      for(const key of ["sourceGrid","sourceFocus"])groups[key]=device.createBindGroup({
        layout:pipelines[key].getBindGroupLayout(0),
        entries:recipe.bindings.map(([binding,name])=>({binding,resource:{buffer:resources[name]}})),
      })
    }
    if(histogram?.brushClear){
      pipelines.brush??=device.createComputePipeline({label:"Linked selection bins",layout:"auto",
        compute:{module:pipelines.module,entryPoint:histogram.brushEntry}})
      groups.brush=make("brush",[0,1,2,3,...extra])
    }
  }
  function bindCumulative(){
    if(groups.prefix)return
    const prefix=live.distribution.acquire()
    const {entry,bindings}=live.distribution.recipe
    pipelines.prefix??=device.createComputePipeline({label:"Cumulative linked distribution",layout:"auto",
      compute:{module:pipelines.module,entryPoint:entry}})
    const sources={histogram:live.bins,cumulative:prefix}
    groups.prefix=device.createBindGroup({layout:pipelines.prefix.getBindGroupLayout(0),
      entries:bindings.map(([binding,name])=>({binding,resource:{buffer:sources[name]}}))})
    groups.cumulative=device.createBindGroup({layout:pipelines.bars.getBindGroupLayout(0),entries:[
      {binding:2,resource:{buffer:uniform}},{binding:4,resource:{buffer:prefix}}]})
  }
  function bindEqualTail(){
    if(groups.rank)return
    const recipe=live.distribution.equalTailRecipe
    const buffers={histogram:live.bins,equalTail:live.distribution.acquireEqualTail(),settings:uniform}
    const module=pipelines.module
    pipelines.rank??=device.createComputePipeline({label:"Linked rank bins",layout:"auto",
      compute:{module,entryPoint:recipe.pass.entry}})
    pipelines.markers??=device.createRenderPipeline({label:"Linked rank markers",layout:"auto",
      primitive:{topology:recipe.markerTopology},vertex:{module,entryPoint:recipe.markerEntry},
      fragment:{module,entryPoint:recipe.markerFragment,targets:[{format}]}})
    const group=(pipeline,bindings)=>device.createBindGroup({layout:pipeline.getBindGroupLayout(0),
      entries:bindings.map(([binding,name])=>({binding,resource:{buffer:buffers[name]}}))})
    groups.rank=group(pipelines.rank,recipe.pass.bindings)
    groups.markers=group(pipelines.markers,recipe.markerBindings)
  }
  function bindProjectionDensity(){
    const recipe=live.projectionDensity
    if(groups.density)return groups.density
    if(recipe?.abi!=="viz-lang:linked-density@1"||recipe.counted!==!!live.compacted||
      recipe.side!==32||recipe.bytes!==8216||recipe.statusOffset!==16||recipe.peakOffset!==20||
      recipe.allOffset!==24||recipe.selectedOffset!==4120||recipe.drawOffset!==0||
      recipe.brushClear?.offset!==4120||recipe.brushClear.bytes!==4096||
      recipe.vertices!==6144||recipe.workgroupRows!==128||recipe.maxGroups!==256||
      recipe.cellInspectionBytes!==12||recipe.automaticReadbackBytes!==0||
      typeof recipe.shaderHash!=="string")
      throw Error("Missing checked projection density plan")
    if(densityPipelines?.shaderHash!==recipe.shaderHash){
      const suffix=linkedOrigins.get(live)?.density()??recipe.suffix
      if(typeof suffix!=="string")throw Error("Missing checked projection density shader")
      const module=device.createShaderModule({label:"Checked linked projection density",code:live.shader+suffix})
      const compute=entryPoint=>device.createComputePipeline({layout:"auto",compute:{module,entryPoint}})
      const cells=device.createRenderPipeline({label:"Linked projection density cells",layout:"auto",
        primitive:{topology:"triangle-list"},vertex:{module,entryPoint:recipe.vertexEntry},
        fragment:{module,entryPoint:recipe.fragmentEntry,targets:[{format}]}})
      densityPipelines={shaderHash:recipe.shaderHash,full:compute(recipe.fullEntry),brush:compute(recipe.brushEntry),cells}
    }
    const cached=linkedDensityPorts.get(live)
    const state=cached?.state??{version:0,
      buffer:device.createBuffer({label:"Linked projection density counts",size:recipe.bytes,
        usage:GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_SRC|GPUBufferUsage.COPY_DST|GPUBufferUsage.INDIRECT})}
    const port=cached??{recipe,state,owner:null,active:false}
    const group=(pipeline,bindings)=>device.createBindGroup({layout:pipeline.getBindGroupLayout(0),
      entries:bindings.map(([binding,buffer])=>({binding,resource:{buffer}}))})
    const {buffer}=state
    const inputs=[[0,live.output],[1,live.domain],[2,uniform],[11,buffer]]
    if(live.compacted)inputs.push([live.countBinding,live.countBuffer])
    try{
      const {full,brush,cells}=densityPipelines
      const bindings={recipe,state,port,full:group(full,inputs),brush:group(brush,inputs),
        cells:group(cells,[[2,uniform],[12,buffer]])}
      linkedDensityPorts.set(live,port)
      live.projectionDensityState=state
      live.interaction.density_bytes=buffer.size
      return groups.density=bindings
    }catch(error){
      if(!cached)buffer.destroy()
      throw error
    }
  }
  return {
    owner,
    draw(scene,cam,[width,height]){
      bind(scene.resident)
      const cumulative=scene.focus.distribution==="cumulative"
      const equalTail=!!scene.focus.equalTail
      const density=scene.focus.projection==="density"?bindProjectionDensity():null
      if(cumulative)bindCumulative()
      if(equalTail)bindEqualTail()
      const {main,projection,histogram}=scene.panels
      const {brush,slice,zoom}=scene.focus
      const stats=live.interaction
      if(stats.range_revision!==(live.revision??null)){
        stats.range_revision=live.revision??null
        stats.revision_start={
          renderSubmissions:stats.render_submissions,histogramDispatches:stats.histogram_dispatches,
          fullHistogramDispatches:stats.full_histogram_dispatches,brushDispatches:stats.brush_dispatches,
          histogramClearBytes:stats.histogram_clear_bytes,
          cumulativeDispatches:stats.cumulative_dispatches,equalTailDispatches:stats.equal_tail_dispatches,
          uniformWrites:stats.uniform_writes,uniformUploadBytes:stats.uniform_upload_bytes,
          densityDispatches:stats.density_dispatches,densityBrushDispatches:stats.density_brush_dispatches,
          densityDraws:stats.density_draws,densityClearBytes:stats.density_clear_bytes,
          densityInspectionBytes:stats.density_inspection_bytes,
        }
      }
      stats.frames++
      stats.last_uniform_upload_bytes=0
      const selected=brush[0]!==0||brush[1]!==0||brush[2]!==1||brush[3]!==1||slice[0]!==0||slice[1]!==1
      floats.set(cam.uniforms)
      floats[2]=zoom
      floats[3]=+selected
      for(let i=0;i<colors.length;i++)if(palette[i]!==colors[i]){
        floats.set(rgb(colors[i]),8+4*i)
        palette[i]=colors[i]
      }
      words.set(live.uniforms,40)
      floats.set(brush,44)
      floats.set(slice,48)
      floats[50]=width/cam.width
      floats[51]=height/cam.height
      floats.set(main,52)
      floats.set(projection,56)
      floats.set(histogram,60)
      // Compare the exact f32/u32 words the device consumes. A redundant
      // redraw uploads nothing, and a camera change never reruns binning.
      // New counted projections can change coordinates and the domain without
      // changing their row count. Only a brush on this exact revision may keep
      // the full histogram and its peak.
      const full=newBinding||revision!==live.revision||live.distribution?.needsHistogram(owner)||
        words.subarray(40,44).some((word,i)=>word!==sent[40+i])
      let reduce=full,paletteChanged=!initialized
      if(!initialized){
        writeChangedRange(0,64,stats)
        initialized=true
      }else{
        writeChangedRange(0,8,stats)
        paletteChanged=writeChangedRange(8,40,stats)
        if(writeChangedRange(40,50,stats))reduce=true
        writeChangedRange(50,64,stats)
      }
      const encoder=device.createCommandEncoder()
      const densityFull=density&&(!densityActive||full||density.state.owner!==owner)
      const densityBrush=density&&!densityFull&&reduce
      if(densityFull||densityBrush){
        const {recipe,state}=density
        const mode=densityBrush?"brush":"full"
        const {offset,bytes}=densityBrush?recipe.brushClear:{offset:0,bytes:state.buffer.size}
        encoder.clearBuffer(state.buffer,offset,bytes)
        const pass=encoder.beginComputePass({label:"Count linked projection density"})
        pass.setPipeline(densityPipelines[mode])
        pass.setBindGroup(0,density[mode])
        pass.dispatchWorkgroups(Math.max(1,Math.min(recipe.maxGroups,Math.ceil(live.grid.points/recipe.workgroupRows))))
        pass.end()
      }
      if(reduce){
        const brush=!full&&groups.brush
        if(brush){
          for(const {offset,bytes} of live.linkedHistogram.brushClear){
            encoder.clearBuffer(live.bins,offset,bytes)
            stats.histogram_clear_bytes+=bytes
          }
          stats.brush_dispatches++
        }else{
          encoder.clearBuffer(live.bins)
          stats.histogram_clear_bytes+=live.bins.size
          stats.full_histogram_dispatches++
        }
        const compute=encoder.beginComputePass()
        compute.setPipeline(brush?pipelines.brush:pipelines.histogram)
        compute.setBindGroup(0,brush||groups.histogram)
        if(live.compacted)compute.dispatchWorkgroupsIndirect(live.indirectArguments,0)
        else compute.dispatchWorkgroups(Math.min(256,Math.ceil(live.grid.points/128)))
        compute.end()
        revision=live.revision
        newBinding=false
        stats.histogram_dispatches++
        live.reductions=(live.reductions||0)+1
      }
      const scan=cumulative&&(reduce||live.distribution.needsPrefix())
      if(scan){
        // A separate pass observes all workgroups of the previous dispatch.
        // Empty indirect workloads still run this one group to clear old data.
        const compute=encoder.beginComputePass({label:"Accumulate linked bins"})
        compute.setPipeline(pipelines.prefix)
        compute.setBindGroup(0,groups.prefix)
        compute.dispatchWorkgroups(1)
        compute.end()
        stats.cumulative_dispatches++
      }
      const rank=equalTail&&(reduce||live.distribution.needsEqualTail())
      if(rank){
        const compute=encoder.beginComputePass({label:"Find linked rank bins"})
        compute.setPipeline(pipelines.rank)
        compute.setBindGroup(0,groups.rank)
        compute.dispatchWorkgroups(1)
        compute.end()
        stats.equal_tail_dispatches++
      }
      const outputs=linkedOrigins.get(live)?.outputs
      let childFrames
      if(outputs?.size){
        const inputs={reduce,densityPort:density?.port,densityUpdate:!!(densityFull||densityBrush)}
        const palette=floats.subarray(8,40)
        for(const child of outputs.values()){
          const frame=child.encode(encoder,inputs,palette)
          if(frame)(childFrames??=[]).push([child,frame])
        }
      }
      stats.equal_tail=equalTail
      stats.equal_tail_bytes=live.distribution?.equalTailBytes??0
      stats.distribution=cumulative?"cumulative":"histogram"
      stats.cumulative_bytes=live.distribution?.bytes??0
      const texture=gpu.getCurrentTexture()
      if(stats.presentation?.width!==texture.width||stats.presentation?.height!==texture.height){
        stats.presentation={format:texture.format,width:texture.width,height:texture.height,
          logicalColorBytes:texture.width*texture.height*4}
      }
      const pass=encoder.beginRenderPass({colorAttachments:[{view:texture.createView(),
        clearValue:rgb(colors[4]),loadOp:"clear",storeOp:"store"}]})
      pass.setPipeline(pipelines.particles);pass.setBindGroup(0,groups.particles)
      if(live.compacted){
        if(density)pass.drawIndirect(density.state.buffer,density.recipe.drawOffset)
        else pass.drawIndirect(live.indirectArguments,live.drawArgumentOffset)
      }
      else {
        const marks=live.linkedMarks
        const panelCount=density?1:(marks?.panelCount??2)
        pass.draw(marks?.verticesPerInstance??live.grid.points,panelCount*(marks?.verticesPerInstance?live.grid.points:1))
      }
      if(density){
        pass.setPipeline(densityPipelines.cells)
        pass.setBindGroup(0,density.cells)
        pass.draw(density.recipe.vertices,1)
      }
      pass.setPipeline(pipelines.bars);pass.setBindGroup(0,cumulative?groups.cumulative:groups.bars)
      pass.draw(live.links.bins*6,2)
      if(equalTail){
        const recipe=live.distribution.equalTailRecipe
        pass.setPipeline(pipelines.markers)
        pass.setBindGroup(0,groups.markers)
        pass.draw(recipe.markerVertices,recipe.markerInstances)
      }
      const companion=live.sourceGrid
      const drawFocus=companion?.prepareFocus()
      if(drawFocus){
        pass.setPipeline(pipelines.sourceFocus)
        pass.setBindGroup(0,groups.sourceFocus)
        pass.draw(companion.recipe.focusVertices,companion.recipe.focusInstances)
      }
      pass.end()
      const drawGrid=companion&&(reduce||paletteChanged)
      if(drawGrid){
        const gridTexture=companion.context.getCurrentTexture()
        if(gridTexture.width!==companion.size[0]||gridTexture.height!==companion.size[1])
          throw Error("Source grid canvas dimensions changed")
        const grid=encoder.beginRenderPass({label:"Linked source grid",
          colorAttachments:[{view:gridTexture.createView(),clearValue:rgb(colors[6]),loadOp:"clear",storeOp:"store"}]})
        grid.setPipeline(pipelines.sourceGrid)
        grid.setBindGroup(0,groups.sourceGrid)
        grid.draw(companion.recipe.vertices)
        grid.end()
      }
      device.queue.submit([encoder.finish()])
      densityActive=!!density
      if(density){
        stats.density_draws++
        if(densityFull||densityBrush){
          stats.density_dispatches++
          stats.density_brush_dispatches+=+!!densityBrush
          stats.density_clear_bytes+=densityBrush?density.recipe.brushClear.bytes:density.state.buffer.size
          density.state.owner=owner
          density.state.range=live.revision??null
          density.state.version++
        }
        density.port.owner=owner
        density.port.active=true
      }else suspendDensity()
      companion?.submitted(drawGrid,drawFocus)
      stats.render_submissions++
      live.distribution?.submitted(owner,reduce,scan,rank)
      if(childFrames)for(const [child,frame] of childFrames)child.submitted(frame)
      if(live.compacted)live.histogramRevision=live.revision
    },
    async inspectDensity(column,row){
      const subject=live
      const {recipe,state}=groups?.density??{}
      if(!densityActive||state?.owner!==owner||state.range!==(subject.revision??null))return null
      const version=state.version
      const index=row*recipe.side+column
      const current=()=>densityActive&&live===subject&&state.owner===owner&&state.version===version&&
        state.range===(subject.revision??null)
      let values
      try{
        const read=subject.readProjectionDensity([recipe.statusOffset,recipe.allOffset+index*4,recipe.selectedOffset+index*4])
        subject.interaction.density_inspection_bytes+=12
        values=await read
      }catch(error){if(current())throw error;return null}
      if(!current())return null
      const [guard,all,selected]=values
      if(guard!==0)throw Object.assign(new Error(guard===1?"Projection density has an invalid device projection.":
        "Projection density requires finite positive spans on all axes."),{code:"E_LINKED_DENSITY_GUARD",guard})
      if(selected>all||all>subject.grid.points)throw Error("Invalid checked projection density counts")
      return {column,row,all,selected,bytes:12,revision:state.range,brushRevision:subject.distribution?.revision??state.version,
        extent:[column,row].map(value=>[value/recipe.side,(value+1)/recipe.side])}
    },
    release(){suspendDensity();live=undefined;groups=undefined;densityActive=false},
    destroy(){suspendDensity();uniform.destroy()}
  }
}

// A dense scatter uses one vertex per record and additive accumulation.
// Inspection is explicitly requested. Its temporary buffers never participate
// in the chart's automatic transfer or allocation plan.
function densityRenderer(device,format,gpu,colors){
  const settings=device.createBuffer({label:"Density camera",size:176,usage:GPUBufferUsage.UNIFORM|GPUBufferUsage.COPY_DST})
  const payload=new Float32Array(44),asU32=new Uint32Array(payload.buffer)
  let live,code,draw,group,nearest,finish
  const binding=(pipeline,entries)=>device.createBindGroup({layout:pipeline.getBindGroupLayout(0),
    entries:entries.map(([binding,buffer])=>({binding,resource:{buffer}}))})
  function bind(next){
    if(next===live)return
    live=next
    if(live.device!==device)throw Error("Density views must share a WebGPU device")
    if(live.shader!==code){
      code=live.shader
      const module=device.createShaderModule({label:"viz-lang point density",code})
      draw=device.createRenderPipeline({label:"Point density",layout:"auto",primitive:{topology:"point-list"},
        vertex:{module,entryPoint:"density"},
        fragment:{module,entryPoint:"density_color",targets:[{format,blend:{
          color:{srcFactor:"one",dstFactor:"one",operation:"add"},alpha:{srcFactor:"one",dstFactor:"zero",operation:"add"}
        }}]}})
      nearest=device.createComputePipeline({layout:"auto",compute:{module,entryPoint:"nearest"}})
      finish=device.createComputePipeline({layout:"auto",compute:{module,entryPoint:"nearest_final"}})
    }
    group=binding(draw,[[0,live.output],[1,live.domain],[2,settings]])
  }
  return {
    draw(scene,cam){
      bind(scene.resident)
      const {zoom,x,y}=scene.density
      payload.set([cam.width,cam.height,zoom,0,x,y,0,0,...colors.flatMap(rgb)])
      asU32.set(live.uniforms,40)
      device.queue.writeBuffer(settings,0,payload)
      const encoder=device.createCommandEncoder()
      const pass=encoder.beginRenderPass({colorAttachments:[{view:gpu.getCurrentTexture().createView(),clearValue:rgb(colors[4]),loadOp:"clear",storeOp:"store"}]})
      pass.setPipeline(draw);pass.setBindGroup(0,group);pass.draw(live.grid.points);pass.end()
      device.queue.submit([encoder.finish()])
    },
    async nearest(target){
      if(!live)return
      const subject=live
      const groups=Math.min(128,Math.ceil(live.grid.points/64))
      const hits=device.createBuffer({label:"Pick reduction",size:32*groups,usage:GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_SRC})
      const read=device.createBuffer({label:"One picked sample",size:32,usage:GPUBufferUsage.COPY_DST|GPUBufferUsage.MAP_READ})
      try{
        device.queue.writeBuffer(settings,24,new Float32Array(target))
        const encoder=device.createCommandEncoder()
        for(const [pipeline,entries,count] of [[nearest,[[0,live.output],[1,live.domain],[2,settings],[3,hits]],groups],[finish,[[3,hits]],1]]){
          const pass=encoder.beginComputePass()
          pass.setPipeline(pipeline);pass.setBindGroup(0,binding(pipeline,entries));pass.dispatchWorkgroups(count);pass.end()
        }
        encoder.copyBufferToBuffer(hits,0,read,0,32)
        device.queue.submit([encoder.finish()])
        subject.transfers.inspection+=32
        await read.mapAsync(GPUMapMode.READ)
        const [x,y,index,d2,u,v]=new Float32Array(read.getMappedRange())
        if(subject!==live || index<0 || d2>22*22)return null
        return {value:[x,y,0],index,series:0,normalized:[u,v]}
      }finally{read.destroy();hits.destroy()}
    },
    release(){live=undefined;group=undefined},
    destroy(){settings.destroy()}
  }
}
