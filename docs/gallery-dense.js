import {denseInput,generatedArrowOptions} from "./dense.js"

// Called by the module worker or a Node client. Check the gallery's definition
// against this build before sampling any rows. Dense inputs never need a GPU.
export function denseArrow(runtime,{name,id,rows}){
  const definition=runtime.compiler.library().definitions.find(d=>d.module==="charts"&&d.name===name)
  if(!definition||definition.id!==id)throw Error("The checked chart has changed. Refresh the gallery.")
  const {values,columns,recipe}=denseInput(name,rows)
  const table=runtime.table(columns,values)
  try{
    if(table.rows!==rows)throw Error("The sampler returned an unexpected row count.")
    return runtime.exportArrow(table,generatedArrowOptions(name,id,recipe))
  }finally{table.destroy()}
}

export async function exportDenseExample(example,rows,{signal}={}){
  signal?.throwIfAborted()
  const {generator:name,sizes}=example.input
  const id=example.programs.find(program=>program.name===name)?.id
  if(!id||!sizes.includes(rows))throw Error("Unknown dense chart or row count.")
  const worker=new Worker(new URL("./gallery-dense-worker.js",import.meta.url),{type:"module"})
  let cancel
  try{
    return await new Promise((resolve,reject)=>{
      cancel=()=>reject(signal.reason)
      signal?.addEventListener("abort",cancel,{once:true})
      worker.onerror=event=>{
        event.preventDefault()
        reject(Error(event.message||"Unable to open the Arrow worker."))
      }
      worker.onmessageerror=()=>reject(Error("The Arrow worker reply was unreadable."))
      worker.onmessage=({data})=>data.error?reject(Error(data.error)):resolve(data.bytes)
      worker.postMessage({name,id,rows})
    })
  }finally{
    signal?.removeEventListener("abort",cancel)
    worker.terminate()
  }
}
