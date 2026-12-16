// In-process baseline for direct CPU and GPU compilation. The host compiles
// each emitted Wasm module. No GPU is requested or timed in this workload.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {createHash} from "node:crypto"
import {createCompiler} from "../viz/web/engine.js"

const [file="docs/viz.wasm",raw="101"]=process.argv.slice(2)
const samples=Number(raw),warmups=8
assert.ok(Number.isInteger(samples)&&samples>=1&&samples<=10000)
const digest=data=>createHash("sha256").update(data).digest("hex")
const bytes=readFileSync(file)
const fixture=readFileSync(new URL("fixtures/standalone.viz",import.meta.url),"utf8")
const module=await WebAssembly.compile(bytes)
const compiler=await createCompiler(module)
const results={}
let active=false
function time(name,operation){
  const start=performance.now()
  const value=operation()
  const elapsed=performance.now()-start
  if(active)(results[name]??=[]).push(elapsed)
  return value
}
const describe=values=>{
  assert.equal(values.length,samples)
  const sorted=values.toSorted((a,b)=>a-b)
  const q=p=>+sorted[Math.ceil(p*sorted.length)-1].toFixed(6)
  return {p50_ms:q(.50),p95_ms:q(.95),raw_ms:values}
}
try{
  const initial=compiler.check(fixture)
  let source=initial.canonical
  assert.match(source,/x \* 1\.25 \+ 0\.5/)
  let previous=compiler.check(source)
  const guard=previous.definitions.guarded.id
  let sink=0
  const batch=4096
  for(let i=0;i<warmups+samples;i++){
    active=i>=warmups
    const warm=time("warm_check",()=>compiler.check(source))
    assert.equal(warm.cache_hit,true)
    assert.deepEqual(warm.checked,[])
    // One canonical coefficient edit per round. The values are distinct
    // and exactly representable at both f32 and f64 precision.
    const gain=1.25+(i+1)/256
    source=initial.canonical.replace("1.25",Number.isInteger(gain)?gain.toFixed(1):String(gain))
    const current=time("edit_check",()=>compiler.check(source))
    assert.equal(current.cache_hit,false)
    assert.deepEqual(current.checked,["scale"])
    assert.notEqual(current.definitions.scale.id,previous.definitions.scale.id)
    assert.notEqual(current.definitions.profile.id,previous.definitions.profile.id)
    assert.equal(current.definitions.guarded.id,guard)
    const cpu=time("emit_cpu",()=>compiler.compile(source,"scale","wasm"))
    const gpu=time("emit_gpu",()=>compiler.compile(source,"scale","webgpu"))
    assert.equal(cpu.id,current.definitions.scale.id)
    assert.equal(gpu.id,cpu.id)
    assert.equal(gpu.cache.module,false)
    assert.equal(gpu.abi.precision,"f32")
    assert.equal(gpu.dispatch_eligible,true)
    assert.match(gpu.wgsl,/@compute/)
    const first=time("first_execution",()=>{
      const {scale}=new WebAssembly.Instance(cpu.module).exports
      return {scale,value:scale(2)}
    })
    assert.equal(first.value,2*gain+.5)
    const sum=time("execute_batch",()=>{
      let total=0
      for(let j=0;j<batch;j++)total+=first.scale(j)
      return total
    })
    assert.equal(sum,batch*(batch-1)/2*gain+batch*.5)
    sink+=sum
    const repeated=time("repeat_cpu",()=>compiler.compile(source,"scale","wasm"))
    const retained=time("repeat_gpu",()=>compiler.compile(source,"scale","webgpu"))
    assert.deepEqual(cpu.bytes,repeated.bytes)
    assert.equal(retained.cache.module,true)
    assert.deepEqual(gpu.bytes,retained.bytes)
    previous=current
  }
  assert.throws(()=>compiler.check(source.replace(" + 0.5"," + true")),{code:"E_TYPE"})
  assert.equal(compiler.check(source).definitions.scale.id,previous.definitions.scale.id)
  const functions=new WebAssembly.Instance(compiler.compile(source,"guarded","wasm").module)
  assert.equal(functions.exports.guarded(0n),0n)
  assert.throws(()=>functions.exports.guarded(-1n),WebAssembly.RuntimeError)
  // Sum each round before computing quantiles.
  for(const t of ["cpu","gpu"])
    results["edit_to_"+t]=results.edit_check.map((n,i)=>n+results["emit_"+t][i])
  console.log(JSON.stringify({
    schema:"viz-lang:direct@1",samples,warmups,batch,sink,compiler_sha256:digest(bytes),
    source_sha256:digest(fixture),checker:initial.checker,node:process.version,platform:process.platform,arch:process.arch,
    wasm_linear_memory_bytes:compiler.memoryBytes(),
    measurement:"One compiler instance. Emit includes host WebAssembly.Module compilation. GPU lane includes WGSL and launch module generation, with no device. First execution includes instantiation. Batch time includes JS calls.",
    results:Object.fromEntries(Object.entries(results).map(([k,v])=>[k,describe(v)]))
  },null,2))
}finally{compiler.destroy()}
