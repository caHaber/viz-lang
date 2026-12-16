import {createRuntime} from "./engine.js"
import {denseArrow} from "./gallery-dense.js"

// One worker per download. Transfer ownership and let the page release all
// linear memory by terminating the worker on completion or cancellation.
self.onmessage=async ({data})=>{
  let runtime
  try{
    runtime=await createRuntime(new URL("./viz.wasm",import.meta.url),{compute:"wasm"})
    const bytes=denseArrow(runtime,data)
    self.postMessage({bytes},[bytes.buffer])
  }catch(e){self.postMessage({error:e.message||String(e)})}
  finally{runtime?.destroy()}
}
