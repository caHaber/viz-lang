// Browser interface to the same parser, checker and layout code used by viz plot.
// A live Wasm instance is reusable across charts. No Wasm views escape a call.
export class ChartError extends Error {
  constructor(diagnostic) {
    super(diagnostic.message)
    this.name = "ChartError"
    Object.assign(this, diagnostic)
  }
}

// Host for the compiler's viz-lang:webgpu@1 import. WGSL, binding layout, row
// strides, memory reservations and workgroup arithmetic come from the module.
// The host only manages asynchronous devices, transfers and GPU resources.
export function createComputeHost() {
  const decoder = new TextDecoder("utf-8",{fatal:true})
  const pipelines = new Map()
  const modules = new Map()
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
        let disposed=false,summary
        const transfers={upload:reused?0:source.byteLength,readback:0,metadata:0,inspection:0,staging:uploaded?0:source.byteLength}
        const readSmall=async(buffer,offset,length,kind)=>{
          if(disposed)throw new Error("Surface already released")
          const staging=device.createBuffer({size:length,usage:GPUBufferUsage.COPY_DST|GPUBufferUsage.MAP_READ})
          try{
            const e=device.createCommandEncoder()
            e.copyBufferToBuffer(buffer,offset,staging,0,length)
            device.queue.submit([e.finish()])
            transfers[kind]+=length
            await staging.mapAsync(GPUMapMode.READ)
            const Typed=kind==="inspection"&&abi.precision==="i32"?Int32Array:Float32Array
            return new Typed(staging.getMappedRange()).slice()
          }finally{staging.destroy()}
        }
        const bins=mesh.links?buffer(mesh.histogram_bytes,GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_DST|GPUBufferUsage.COPY_SRC):null
        const retained={device,output,domain,bins,links:mesh.links,density:!!mesh.density,transfers,grid:mesh.grid,shader:mesh.drawing,spatial:mesh.spatial,uniforms:mesh.uniforms,labels:mesh.labels,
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
          destroy(){if(!disposed){disposed=true;domain.destroy();output.destroy();bins?.destroy();this.releaseInput?.()}}
        }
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

  async function execute(bytes,words,id,groupsRequested,mesh,block) {
    if (closed) throw new Error("Compute host closed")
    const mod=(id && modules.get(id)) || new WebAssembly.Module(bytes)
    const sections=WebAssembly.Module.customSections(mod,"viz-lang.webgpu")
    if(sections.length!==1) throw new Error("Missing WebGPU descriptor")
    const abi=JSON.parse(decoder.decode(sections[0]))
    if (abi.abi!=="viz-lang:webgpu@1" || (id && abi.kernel!==id) ||
        !["i32","f32"].includes(abi.precision) || abi.input_stride!==abi.columns*4 ||
        abi.output_stride!==abi.marks*16 || abi.status_lane!==3)
      throw new Error("Unsupported WebGPU module layout")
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
    const bytes = encoder.encode(JSON.stringify(payload, (_, v) => {
      if (typeof v === "number" && !Number.isFinite(v))
        throw new ChartError({code: "E_ROW", message: "Expected a finite value or an explicit null gap"})
      return v
    }))
    if (bytes.length > 32 * 1024 * 1024)
      throw new ChartError({code: "E_LIMIT", message: "Request exceeds 32 MiB"})
    return bytes
  }
  function request(bytes) {
    const pos = api.reserve(bytes.length)
    new Uint8Array(api.memory.buffer, pos, bytes.length).set(bytes)
    const ptr = api.execute()
    const reply = JSON.parse(decoder.decode(new Uint8Array(api.memory.buffer, ptr, api.response_len())))
    if (reply.error) throw new ChartError(reply.error)
    return reply.ok
  }
  function bind(source,name,rows,categories=[]) {
    return request(encode({op:"prepare",data:{source,name,rows,categories},receipts:[],dispatch:false})).chart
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
    add("Layout",execution.resident?"WebGPU":"Wasm",execution.resident?"f32":"reference")
    execution.stages=stages
    execution.transfers??={upload:0,readback:0}
    chart.execution=execution
    return chart
  }
  async function project(source,name,rows,categories=[],ipc,options={}) {
    const block=options.block
    const snapshot=encode({op:"prepare",data:{source,name,rows,categories},ipc,block:block?.desc,receipts,dispatch:useDevice,retain:!!options.resident})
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
        resident.retry=reason=>{
          const payload=JSON.parse(decoder.decode(snapshot))
          payload.dispatch=false
          const result=request(encode(payload))
          return reportExecution(result.chart,{...result.execution,reason})
        }
        return reportExecution(chart,execution)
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
      // A retry must use the exact snapshot, even with overlapping edits.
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
  async function prepareTable(source,name,handle,opts={}){
    const block=blocks.get(handle)
    if(!block||block.closed)throw new ChartError({code:"E_DENSE",message:"Table has been closed or belongs to a different runtime"})
    block.users++
    let keep=false
    const release=()=>{block.users--;block.release()}
    try{
      if(useDevice)await compute.device().catch(()=>{})
      const result=await project(source,name,[],[],null,{...opts,resident:opts.resident??true,block})
      if(result?.resident){result.resident.releaseInput=release;keep=true}
      return result
    }finally{if(!keep)release()}
  }
  const graph=(source,name)=>request(encode({op:"graph",source,name}))
  const compiler=Object.freeze({
    library:()=>request(encode({op:"catalog"})),
    fields:(source,name)=>request(encode({op:"fields",source,name})),
    preview:(source,name,fields)=>request(encode({op:"preview",source,name,fields})),
    check:source=>request(encode({op:"analyze",source})),
    graph,
    compile(source,name,target="auto"){
      const {binary,...output}=request(encode({op:"emit",source,name,target,receipts}))
      const bytes=new Uint8Array(api.memory.buffer,...binary).slice()
      return {...output,bytes,module:new WebAssembly.Module(bytes)}
    },
    memoryBytes:()=>api.memory.buffer.byteLength
  })
  return {
    compiler,std,bind,table,prepareTable,device:()=>compute.device(),
    prepare:(source,name,rows,categories=[],opts={})=>project(source,name,rows,categories,null,opts),
    inspectArrow:input=>ipcInput(input,ipc=>request(encode({op:"inspect",ipc}))),
    prepareArrow:(source,name,input,categories=[],opts={})=>ipcInput(input,ipc=>project(source,name,[],categories,ipc,opts)),
    graph,
    decodeGltf:bytes=>ipcInput(bytes,ipc=>request(encode({op:"decode_gltf",ipc}))),
    linkLayout:(width,height)=>request(encode({op:"link_layout",width,height})),
    planet:()=>request(encode({op:"planet"})),
    orbit:(day,{elements,path}={})=>request(encode({op:"orbit",day,elements,path})),
    sphere:points=>request(encode({op:"sphere",points})),
    match:spec=>request(encode({op:"match",request:spec})),
    memoryBytes:()=>api.memory.buffer.byteLength,
    layout(chart, width, height, ranges) {
      const data = request(encode({op: "layout", chart, width, height, ranges}))
      for (const key of ["triangles", "lines", "dots"]) {
        const [start, len] = data[key]
        data.scene[key] = new Float32Array(api.memory.buffer, start, len).slice()
      }
      return data.scene
    },
    destroy() {for(const handle of blocks.keys())handle.destroy();compute.destroy()}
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
    palette: array<vec4f,8>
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
@vertex fn dot_vertex(@location(0) point: vec4f, @location(1) radius: f32,
                      @builtin(vertex_index) i: u32) -> Varying {
    let corners = array(vec2f(-1,-1), vec2f(1,-1), vec2f(1,1),
                        vec2f(-1,-1), vec2f(1,1), vec2f(-1,1));
    var position = project(point.xyz);
    let d = corners[i];
    position = vec4f(position.xy + d * (2.0 * radius) / settings.viewport.xy,
                     position.z - 0.0005, 1);
    return Varying(position,settings.palette[u32(point.w)],d);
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
  const pipelines = {}
  for (const key of ["lines","triangles","dots"]) {
    const dots = key === "dots"
    const attributes = [{shaderLocation:0,offset:0,format:"float32x4"}]
    if (dots) attributes.push({shaderLocation:1,offset:16,format:"float32"})
    pipelines[key] = device.createRenderPipeline({
      label:key,layout:pipelineLayout,
      vertex:{module:shader,entryPoint:dots ? "dot_vertex" : key==="lines" ? "wire" : "vertex",
        buffers:[{arrayStride:dots?20:16,stepMode:dots?"instance":"vertex",attributes}]},
      fragment:{module:shader,entryPoint:"pigment",targets:[{format}]},
      primitive:{topology:key==="lines"?"line-list":"triangle-list"},
      depthStencil:{format:"depth24plus",depthWriteEnabled:true,depthCompare:"less-equal"},
      multisample:{count}
    })
  }
  const error = await device.popErrorScope()
  if (error) {closed=true; throw new Error(error.message)}
  const buffers = {}

  let depth, target, sizeKey, previous, meshGroup, lastMesh
  const drawingPipelines=new Map()
  let linked,density
  const texture = (format,size) => device.createTexture({size,format,sampleCount:count,usage:GPUTextureUsage.RENDER_ATTACHMENT})
  return {
    name:"WebGPU",
    ready:()=>device.queue.onSubmittedWorkDone(),
    nearest:target=>density?.nearest(target),
    draw(scene, cam) {
      const size = [canvas.width, canvas.height]
      if(scene.resident?.density){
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
      if (scene !== previous) {
        for (const key of Object.keys(pipelines)) {
          buffers[key]?.destroy()
          const data = scene[key]
          if (!data.length) continue
          buffers[key] = device.createBuffer({label:key,size:data.byteLength,usage:GPUBufferUsage.VERTEX|GPUBufferUsage.COPY_DST})
          device.queue.writeBuffer(buffers[key],0,data)
        }
        previous = scene
      }
      device.queue.writeBuffer(settings,0,new Float32Array([...cam.uniforms,...colors.flatMap(rgb)]))
      const encoder = device.createCommandEncoder()
      const pass = encoder.beginRenderPass({
        colorAttachments:[{view:target.createView(),resolveTarget:gpu.getCurrentTexture().createView(),
          clearValue:rgb(colors[6]),loadOp:"clear",storeOp:"discard"}],
        depthStencilAttachment:{view:depth.createView(),depthClearValue:1,depthLoadOp:"clear",depthStoreOp:"discard"}
      })
      pass.setBindGroup(0,bindings)
      for (const key of scene.spatial ? ["triangles","lines","dots"] : ["lines","triangles","dots"]) {
        if (!scene[key].length) continue
        pass.setPipeline(pipelines[key])
        pass.setVertexBuffer(0,buffers[key])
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
      closed=true
      depth?.destroy(); target?.destroy()
      for (const b of Object.values(buffers)) b.destroy()
      density?.destroy()
      linked?.destroy()
      settings.destroy()
      gpu.unconfigure()
    }
  }
}

export function canvas2D(canvas,colors) {
  const pen=canvas.getContext("2d",{alpha:false})
  return {
    name:"Canvas 2D",
    draw(scene,cam){
      pen.setTransform(canvas.width/cam.width,0,0,canvas.height/cam.height,0,0)
      pen.fillStyle=colors[6]
      pen.fillRect(0,0,cam.width,cam.height)
      const queue=[]
      const marks=(data,size)=>{
        const stride=size===1?5:size*4
        for(let i=0;i<data.length;i+=stride) {
          const p=[]
          let depth=0
          for(let j=0;j<size;j++){
            const start=i+j*4
            const v=cam.project(data.subarray(start,start+3))
            depth+=v[2]
            p.push(v)
          }
          queue.push({p,depth:depth/size,fill:colors[data[i+3]],radius:data[i+4]})
        }
      }
      marks(scene.lines,2);marks(scene.triangles,3);marks(scene.dots,1)
      if(scene.spatial) queue.sort((a,b)=>b.depth-a.depth||b.p.length-a.p.length)
      for (const {p,fill,radius} of queue) {
        pen.beginPath()
        if (p.length===1) pen.arc(p[0][0],p[0][1],radius,0,Math.PI*2)
        else {
          pen.moveTo(p[0][0],p[0][1])
          for (let i=1;i<p.length;i++) pen.lineTo(p[i][0],p[i][1])
        }
        if (p.length===2) {pen.lineWidth=0.8;pen.strokeStyle=fill;pen.stroke()}
        else {pen.fillStyle=fill;pen.fill()}
      }
    },
    destroy(){}
  }
}

// All three views consume one checked result and one GPU-resident selection.
// Keep uniforms separate from data transfers. Camera changes need no reduction.
function linkedRenderer(device,format,gpu,colors){
  const uniform=device.createBuffer({label:"Linked view",size:256,usage:GPUBufferUsage.UNIFORM|GPUBufferUsage.COPY_DST})
  const floats=new Float32Array(64), words=new Uint32Array(floats.buffer)
  let live,code,brushKey,pipelines,groups
  function bind(next){
    if(live===next)return
    if(next.device!==device)throw Error("Linked views must share a WebGPU device")
    live=next;brushKey=null
    if(code!==live.shader){
      code=live.shader
      const module=device.createShaderModule({label:"viz-lang linked projections and histogram",code})
      const draw=(entryPoint,topology,blend)=>device.createRenderPipeline({
        label:"Linked "+entryPoint,layout:"auto",primitive:{topology},
        vertex:{module,entryPoint},
        fragment:{module,entryPoint:"pigment",targets:[{format,blend}]}
      })
      pipelines={
        histogram:device.createComputePipeline({layout:"auto",compute:{module,entryPoint:"histogram"}}),
        particles:draw("particles","point-list",{color:{srcFactor:"one",dstFactor:"one",operation:"add"},alpha:{srcFactor:"one",dstFactor:"zero",operation:"add"}}),
        bars:draw("bars","triangle-list")
      }
    }
    const buffers=[live.output,live.domain,uniform,live.bins,live.bins]
    const make=(key,indices)=>device.createBindGroup({layout:pipelines[key].getBindGroupLayout(0),
      entries:indices.map(binding=>({binding,resource:{buffer:buffers[binding]}}))})
    groups={histogram:make("histogram",[0,1,2,3]),particles:make("particles",[0,1,2]),bars:make("bars",[2,4])}
  }
  return {
    draw(scene,cam,[width,height]){
      bind(scene.resident)
      const {main,projection,histogram}=scene.panels
      const {brush,slice,zoom}=scene.focus
      const key=[...brush,...slice].join()
      const selected=key!=="0,0,1,1,0,1"
      floats.set([cam.width,cam.height,zoom,+selected,...cam.uniforms.slice(4),...colors.flatMap(rgb)])
      words.set(live.uniforms,40)
      floats.set([...brush,...slice,width/cam.width,height/cam.height,...main,...projection,...histogram],44)
      device.queue.writeBuffer(uniform,0,floats)
      const encoder=device.createCommandEncoder()
      if(brushKey!==key){
        encoder.clearBuffer(live.bins)
        const compute=encoder.beginComputePass()
        compute.setPipeline(pipelines.histogram);compute.setBindGroup(0,groups.histogram)
        compute.dispatchWorkgroups(Math.min(256,Math.ceil(live.grid.points/128)));compute.end()
        brushKey=key
        live.reductions=(live.reductions||0)+1
      }
      const pass=encoder.beginRenderPass({colorAttachments:[{view:gpu.getCurrentTexture().createView(),
        clearValue:rgb(colors[4]),loadOp:"clear",storeOp:"store"}]})
      pass.setPipeline(pipelines.particles);pass.setBindGroup(0,groups.particles)
      pass.draw(live.grid.points,2)
      pass.setPipeline(pipelines.bars);pass.setBindGroup(0,groups.bars)
      pass.draw(live.links.bins*6,2)
      pass.end()
      device.queue.submit([encoder.finish()])
    },
    release(){live=undefined;groups=undefined},
    destroy(){uniform.destroy()}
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
