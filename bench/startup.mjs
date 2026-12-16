// Alternate builds, using the same precompiled WebAssembly.Module per lane.
// Measure fresh instance + first semantic check, excluding network and V8
// module compilation. Record the first compile separately as one observation.
import {readFileSync} from "node:fs"
import {createHash} from "node:crypto"
import {createCompiler} from "../viz/web/engine.js"
import assert from "node:assert/strict"
const files=process.argv.slice(2)
if(!files.length)files.push("target/viz/viz.wasm")
const source=readFileSync(new URL("../viz/examples/terrain.viz",import.meta.url),"utf8")
const digest=bytes=>createHash("sha256").update(bytes).digest("hex")
const builds=[]
for(const path of files){
  const bytes=readFileSync(path)
  const t=performance.now()
  const module=await WebAssembly.compile(bytes)
  const compile_ms=performance.now()-t
  builds.push({module,compile_ms,bytes:bytes.length,sha256:digest(bytes),instance:[],check:[],total:[],memory:[]})
}
const n=31
let identity
for(let i=-3;i<n;i++){
  for(let j=0;j<builds.length;j++){
    const b=builds[(i+j+3)%builds.length]
    const t=performance.now()
    const compiler=await createCompiler(b.module)
    const ready=performance.now()
    const report=compiler.check(source)
    const done=performance.now()
    assert.equal(report.cache_hit,false)
    identity??=report.definitions.terrain.id
    assert.equal(report.definitions.terrain.id,identity)
    if(i>=0){
      b.instance.push(ready-t)
      b.check.push(done-ready)
      b.total.push(done-t)
      b.memory.push(compiler.memoryBytes())
    }
    compiler.destroy()
  }
}
function measure(raw_ms){
  const sorted=raw_ms.toSorted((a,b)=>a-b)
  const quantile=p=>+sorted[Math.ceil(p*sorted.length)-1].toFixed(4)
  return {p50_ms:quantile(.5),p95_ms:quantile(.95),raw_ms}
}
console.log(JSON.stringify({node:process.version,samples:n,terrain:identity,source_sha256:digest(source),
  builds:builds.map(b=>({sha256:b.sha256,bytes:b.bytes,module_compile_ms:b.compile_ms,
    peak_memory_bytes:Math.max(...b.memory),instance:measure(b.instance),first_check:measure(b.check),total:measure(b.total)}))},null,2))
