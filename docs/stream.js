// Arrow batches are packed in Wasm, then handed directly to queue.writeBuffer.
// The next batch waits for queue completion before more bytes are consumed.
function streamFailure(message) {
  return new Error(message)
}

function streamReader(input) {
  if (input instanceof Response) {
    if (!input.ok) throw streamFailure("Arrow request returned " + input.status)
    input = input.body
  }
  if (typeof input?.getReader !== "function") throw streamFailure("Expected an Arrow IPC response body or readable stream")
  try {
    return {reader:input.getReader({mode:"byob"}),byob:true}
  } catch (error) {
    if (!(error instanceof TypeError) || input.locked) throw error
    return {reader:input.getReader(),byob:false}
  }
}

export async function scopedStreamGpu(device, operation, flush = false) {
  for (const filter of ["internal","out-of-memory","validation"]) device.pushErrorScope(filter)
  let failure
  try {
    operation()
    if (flush) device.queue.submit([])
  } catch (error) {
    failure = error
  }
  const errors = await Promise.all([device.popErrorScope(),device.popErrorScope(),device.popErrorScope()])
  if (failure) throw failure
  const error = errors.find(Boolean)
  if (error) throw streamFailure(error.message)
  if (flush) await device.queue.onSubmittedWorkDone()
}

export function createArrowStreamer({api,request,compute,reportExecution,enabled}) {
  const active = new Set()
  let closed = false

  async function prepare(source,name,input,{rows,signal,sha256=false} = {}) {
    if (closed || !enabled) throw streamFailure(closed ? "Arrow stream host closed" : "Streaming requires WebGPU")
    if (!Number.isSafeInteger(rows) || rows < 1) throw streamFailure("Give the exact positive Arrow stream row count")
    signal?.throwIfAborted()
    const opened = request({op:"arrow_stream_open",source,name,rows,sha256})
    const {id,uploadBytes,outputBytes,maxChunkBytes,maxMetadataBytes,maxBatchBodyBytes} = opened
    const profile = {
      intakeBytes:0, decoderConsumedBytes:0, uploadBytes:0, maxChunkBytes:0, maxUploadBatchBytes:0, batchesUploaded:0,
      maxAllowedChunkBytes:maxChunkBytes, maxMetadataBytes, maxBatchBodyBytes,
      decodeAndPackMs:0, firstUploadBytes:0, firstUploadIntakeBytes:0, firstUploadConsumedBytes:0, additionalUploadBytes:0,
      firstUploadQueueCompleteMs:0, additionalUploadsQueueCompleteMs:0,
      projectionAndBoundsQueueCompleteMs:0, uploadSubmissions:0, projectionSubmissions:0,
    }
    let reader,buffer,device,live,inputDone=false,completed=false,cancelled=false,cancelReason
    const cancel = reason => {
      cancelled = true
      cancelReason = reason
      reader?.cancel(reason).catch(()=>{})
    }
    const abort = () => cancel(signal.reason)
    const checkCancelled = () => { if (cancelled) throw cancelReason }
    active.add(cancel)
    signal?.addEventListener("abort",abort,{once:true})
    try {
      const reading = streamReader(input)
      reader = reading.reader
      if (signal?.aborted) abort()
      checkCancelled()
      await compute.streamOperation(async current => {
        device = current
        const {maxStorageBufferBindingSize,maxBufferSize} = current.limits
        if (Math.max(uploadBytes,outputBytes) > Math.min(maxStorageBufferBindingSize,maxBufferSize))
          throw streamFailure("Arrow stream exceeds WebGPU buffer limits")
        await scopedStreamGpu(current,()=>{
          buffer = current.createBuffer({label:"viz-lang streamed Arrow input",size:uploadBytes,
            usage:GPUBufferUsage.STORAGE|GPUBufferUsage.COPY_DST})
        })
      })
      let scratch = reading.byob ? new Uint8Array(maxChunkBytes) : null
      while (true) {
        checkCancelled()
        const {done,value} = scratch ? await reader.read(scratch) : await reader.read()
        checkCancelled()
        if (done) { inputDone = true; break }
        if (!(value instanceof Uint8Array) || value.byteLength > maxChunkBytes)
          throw streamFailure("Arrow stream chunks must be byte arrays within the Wasm chunk limit")
        if (scratch) scratch = new Uint8Array(value.buffer)
        if (!value.byteLength) continue
        profile.intakeBytes += value.byteLength
        profile.maxChunkBytes = Math.max(profile.maxChunkBytes,value.byteLength)
        const offset = api.arrow_stream_reserve(id,value.byteLength)
        if (!offset) throw streamFailure("Could not reserve the next Arrow chunk")
        new Uint8Array(api.memory.buffer,offset,value.byteLength).set(value)
        let chunkDone = false
        while (!chunkDone) {
          checkCancelled()
          chunkDone = await compute.streamOperation(async current => {
            checkCancelled()
            if (current !== device) throw streamFailure("WebGPU device changed during Arrow upload")
            const decodeStart = performance.now()
            const step = request({op:"arrow_stream_step",id})
            profile.decodeAndPackMs += performance.now() - decodeStart
            profile.decoderConsumedBytes += step.consumed
            if (!step.packed) return step.chunkDone
            const [position,length] = step.packed
            const bytes = length * 4
            if (profile.uploadBytes + bytes > uploadBytes) throw streamFailure("Arrow stream upload exceeds declared rows")
            const uploadStart = performance.now()
            await scopedStreamGpu(device,()=>{
              // The source view exists only inside a synchronous writeBuffer call.
              device.queue.writeBuffer(buffer,profile.uploadBytes,new Uint32Array(api.memory.buffer,position,length))
            },true)
            const elapsed = performance.now() - uploadStart
            profile.uploadSubmissions++
            if (profile.batchesUploaded++ === 0) {
              profile.firstUploadBytes = bytes
              profile.firstUploadIntakeBytes = profile.intakeBytes
              profile.firstUploadConsumedBytes = profile.decoderConsumedBytes
              profile.firstUploadQueueCompleteMs = elapsed
            } else {
              profile.additionalUploadBytes += bytes
              profile.additionalUploadsQueueCompleteMs += elapsed
            }
            profile.uploadBytes += bytes
            profile.maxUploadBatchBytes = Math.max(profile.maxUploadBatchBytes,bytes)
            return step.chunkDone
          })
        }
      }
      const {chart,execution,module,mesh} = request({op:"arrow_stream_finish",id})
      if (profile.uploadBytes !== uploadBytes) throw streamFailure("Arrow stream upload did not fill its declared input")
      const projectStart = performance.now()
      const binary = new Uint8Array(api.memory.buffer,...module)
      const projected = await compute.dispatchUploaded(binary,uploadBytes,execution.kernel,mesh,{device,buffer})
      live = projected.resident
      profile.projectionSubmissions++
      profile.storage = {
        packedInputBytes:buffer.size,
        projectedBytes:live.output.size,
        sourceDomainBytes:live.domain.size,
        sourceHistogramBytes:live.bins.size,
      }
      await device.queue.onSubmittedWorkDone()
      profile.projectionAndBoundsQueueCompleteMs = performance.now() - projectStart
      buffer.destroy()
      buffer = undefined
      Object.assign(live.transfers,{upload:profile.uploadBytes,staging:0})
      live.retry = reason => {
        live.destroy()
        throw streamFailure("Streamed charts require a resident WebGPU view: "+reason)
      }
      checkCancelled()
      Object.assign(execution,{
        target:"WebGPU compute",precision:projected.abi.precision,workgroups:projected.workgroups,
        approximate:true,abi:projected.abi.abi,resident:true,transfers:live.transfers,
        stream:profile,
      })
      Object.defineProperty(chart,"resident",{value:live,enumerable:false})
      const result = reportExecution(chart,execution)
      completed = true
      return result
    } finally {
      signal?.removeEventListener("abort",abort)
      active.delete(cancel)
      // The producer owns its cancel callback and can leave it pending.
      // Release our reader and GPU/Wasm allocations once the read loop exits.
      if (!inputDone) reader?.cancel(cancelReason).catch(()=>{})
      reader?.releaseLock()
      request({op:"arrow_stream_close",id})
      if (!completed) {
        live?.destroy()
        buffer?.destroy()
      }
    }
  }

  return {
    prepare,
    destroy() {
      closed = true
      for (const cancel of active) cancel(streamFailure("Arrow stream host closed"))
    },
  }
}
