// Profile the old handwritten midpoint host loop and the batched checked
// f64 Wasm integration on identical points, excluding drawing and setup.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import {performance} from "node:perf_hooks"
import {createRuntime} from "../viz/web/engine.js"
import {flowDt,flowFields} from "../viz/web/flow-data.js"
import {referenceFlowStep} from "../viz/tests/flow-oracle.mjs"

const [file,repeatsText="18"]=process.argv.slice(2)
const repeats=Number(repeatsText)
if(!file||!Number.isSafeInteger(repeats)||repeats<6||repeats>120)
  throw Error("Usage: node bench/flow-coordinate.mjs WASM [6..120 samples]")
const wasm=readFileSync(file)
const source=readFileSync(new URL("../viz/examples/flow.viz",import.meta.url),"utf8")
const runtime=await createRuntime(wasm,{compute:"wasm"})
const workloads=[
  {field:"gyre",particles:1,steps:400,phase:3.125},
  {field:"cell",particles:1,steps:1200,phase:7.0},
  {field:"gyre",particles:96,steps:16,phase:1.75},
  {field:"cell",particles:96,steps:16,phase:4.0},
]
const measure=call=>{
  const before=performance.now()
  const rows=call()
  return {rows,ms:performance.now()-before}
}
const summarize=ms=>{
  const sorted=[...ms].sort((a,b)=>a-b)
  return {count:ms.length,p50_ms:sorted[Math.ceil(.5*ms.length)-1],p95_ms:sorted[Math.ceil(.95*ms.length)-1],ms}
}
const results=[]
try{
  for(const workload of workloads){
    const {field,particles,steps,phase}=workload
    const {u,v}=flowFields[field]
    const kernels=await Promise.all([u,v].map(name=>runtime.std.wasm.compile(source,name)))
    const program=runtime.flowField(source,{u,v})
    const velocity=(x,y,t)=>kernels.map(kernel=>kernel.invoke(x,y,t))
    const {points}=runtime.flowSeeds({kind:"halton",count:particles})
    const positions=Array.from({length:particles},(_,i)=>[points[2*i],points[2*i+1]])
    const scalar=()=>{
      const state=[...positions]
      const out=new Float64Array(3*particles*steps)
      for(let tick=0;tick<steps;tick++)for(let i=0;i<state.length;i++){
        const at=phase+tick*flowDt
        const {point,speed}=referenceFlowStep(velocity,state[i],at)
        state[i]=point
        out.set([point[0],point[1],speed],3*(tick*particles+i))
      }
      return out
    }
    const batch=()=>runtime.flowCanvas({
      field,expected_field:program.id,phase,start_tick:0,steps,positions,
    })
    for(let i=0;i<3;i++){scalar();batch()}
    const samples={scalar:[],batch:[]}
    let max_delta=0
    for(let i=0;i<repeats;i++){
      const pair=i%2?Object.fromEntries([["batch",measure(batch)],["scalar",measure(scalar)]]):
        Object.fromEntries([["scalar",measure(scalar)],["batch",measure(batch)]])
      assert.equal(pair.scalar.rows.length,pair.batch.rows.length)
      for(let j=0;j<pair.scalar.rows.length;j++){
        max_delta=Math.max(max_delta,Math.abs(pair.scalar.rows[j]-pair.batch.rows[j]))
      }
      assert.ok(max_delta<2e-12)
      samples.scalar.push(pair.scalar.ms);samples.batch.push(pair.batch.ms)
    }
    results.push({...workload,field_id:program.id,advance_id:program.advance.id,
      scalar:summarize(samples.scalar),batch:summarize(samples.batch),max_delta})
  }
}finally{runtime.destroy()}
console.log(JSON.stringify({
  wasm_sha256:createHash("sha256").update(wasm).digest("hex"),node:process.version,
  platform:process.platform,arch:process.arch,
  scope:"CPU trajectory and midpoint speeds with JS transfer, excludes drawing",
  automatic_gpu_readback_bytes:0,results,
},null,2))
