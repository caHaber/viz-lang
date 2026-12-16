// Offline full-library benchmark. Emits JSON only; reads flags/files and writes nothing.
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import {createCompiler} from "../viz/web/engine.js"
import {checkIDs,exercise,librarySource} from "../viz/tests/library-fast.mjs"

const [wasm="docs/viz.wasm",binary,rawSamples="21"]=process.argv.slice(2)
const samples=Number(rawSamples)
assert.ok(Number.isInteger(samples)&&samples>=1&&samples<=1000,"samples must be 1..1000")
const warmups=2
const digest=data=>createHash("sha256").update(data).digest("hex")
function measure(raw_ms,includes){
  const sorted=raw_ms.toSorted((a,b)=>a-b)
  const quantile=p=>+sorted[Math.ceil(p*sorted.length)-1].toFixed(4)
  return {includes,p50_ms:quantile(.5),p95_ms:quantile(.95),raw_ms}
}

const bytes=readFileSync(wasm)
const tCompile=performance.now()
const module=await WebAssembly.compile(bytes)
const module_compile_ms=performance.now()-tCompile

let definitions,modules,source,checker_id
const init=await createCompiler(module)
try{
  ({definitions,modules,source}=librarySource(init))
  const report=init.check(source)
  checkIDs(report,definitions)
  checker_id=report.checker
  assert.match(checker_id,/^[0-9a-f]{64}$/)
}finally{init.destroy()}

const freshInstance=[],coldCheck=[],freshTotal=[],warmCheck=[],exerciseMs=[],memory=[]
let exerciseCounts
for(let i=-warmups;i<samples;i++){
  const t0=performance.now()
  const compiler=await createCompiler(module)
  try{
    const t1=performance.now()
    const cold=compiler.check(source)
    const t2=performance.now()
    assert.equal(cold.cache_hit,false)
    checkIDs(cold,definitions)
    const t3=performance.now()
    const warm=compiler.check(source)
    const t4=performance.now()
    assert.equal(warm.cache_hit,true)
    checkIDs(warm,definitions)
    const t5=performance.now()
    const counts=exercise(compiler,source,definitions)
    const t6=performance.now()
    if(i>=0){
      freshInstance.push(t1-t0)
      coldCheck.push(t2-t1)
      freshTotal.push(t2-t0)
      warmCheck.push(t4-t3)
      exerciseMs.push(t6-t5)
      memory.push(compiler.memoryBytes())
      exerciseCounts=counts
    }
  }finally{compiler.destroy()}
}

let native=null
if(binary){
  const {definitions:stdDefs}=JSON.parse(execFileSync(binary,["std"],{encoding:"utf8",maxBuffer:8<<20}))
  const identities=defs=>new Map(defs.map(d=>[d.name,d.id]))
  assert.equal(stdDefs.length,definitions.length)
  assert.deepEqual(identities(stdDefs),identities(definitions))
  const raw_ms=[]
  let solver,provedKeys
  for(let i=-warmups;i<samples;i++){
    const t0=performance.now()
    const out=execFileSync(binary,["check","-"],{input:source,encoding:"utf8"})
    const dt=performance.now()-t0
    const res=JSON.parse(out)
    const checked=new Set(res.checked)
    assert.deepEqual(checked,new Set(definitions.map(d=>d.name)))
    const keys=Object.fromEntries(Object.entries(res.proofs.proved).map(([k,v])=>[k,v.key]))
    provedKeys??=keys
    assert.deepEqual(keys,provedKeys)
    solver??=res.proofs.solver
    assert.equal(res.proofs.solver,solver)
    if(i>=0)raw_ms.push(dt)
  }
  native={std_matches:true,solver,proved:Object.keys(provedKeys),proved_keys:provedKeys,
    check:measure(raw_ms,"native CLI process spawn + stdin check + native solver (excludes JSON parse)")}
}

console.log(JSON.stringify({
  node:process.version,samples,warmups,module_sha256:digest(bytes),module_bytes:bytes.length,
  module_compile_ms:+module_compile_ms.toFixed(4),source_sha256:digest(source),checker_id,
  counts:{definitions:definitions.length,modules:modules.size,charts:exerciseCounts.charts,validated_wasm_modules:exerciseCounts.modules},
  definitions:definitions.map(({name,id,kind,module:mod})=>({name,id,kind,module:mod})),
  wasm:{peak_memory_bytes:Math.max(...memory),
    fresh_instance:measure(freshInstance,"fresh compiler instance from precompiled WebAssembly.Module"),
    cold_check:measure(coldCheck,"first compiler.check(source) on fresh instance (excludes solver/device)"),
    fresh_total:measure(freshTotal,"precompiled WebAssembly.Module + fresh compiler instance + first compiler.check(source)"),
    warm_check:measure(warmCheck,"second compiler.check(source) on same warm compiler instance"),
    exercise:measure(exerciseMs,"full chart graph inspection + Wasm module compile/validate + bin checks + rejected edit")},
  native
},null,2))
