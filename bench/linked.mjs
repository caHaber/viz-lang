// Run after node viz/build.mjs. Optionally pass another bundled compiler
// (for example a baseline checkout's docs/viz.wasm) to alternate revisions.
import {readFileSync} from "node:fs"
import {createHash} from "node:crypto"
import {createCompiler} from "../viz/web/engine.js"
import assert from "node:assert/strict"

const paths=process.argv.slice(2)
if(!paths.length)paths.push("target/viz/viz.wasm")
const n=101
const cases=[]
for(const path of paths){
  const bytes=readFileSync(path)
  const compiler=await createCompiler(bytes)
  const chart="use std::charts::braid;"
  const source=compiler.library().definitions.find(d=>d.name==="braid").linked_source
  const report=compiler.check(chart)
  assert.ok(report.definitions.braid)
  assert.match(source,/title "[^"]+"/)
  const tasks={
    check:()=>compiler.check(chart),
    edited:i=>compiler.check(source.replace(/title "[^"]+"/,'title "Field '+i+'"')),
    graph:()=>compiler.graph(chart,"braid"),
    compile:()=>compiler.compile(chart,"braid","webgpu"),
  }
  cases.push({compiler,source,tasks,times:{},digest:createHash("sha256").update(bytes).digest("hex")})
}
for(const name of Object.keys(cases[0].tasks)){
  for(const {tasks,times} of cases){
    times[name]=[]
    for(let i=-5;i<0;i++)tasks[name](i)
  }
  for(let i=0;i<n;i++){
    // Alternate which revision runs first. The compiler instances have
    // separate Wasm memories and independently populated program caches.
    for(let j=0;j<cases.length;j++){
      const {tasks,times}=cases[(i+j)%cases.length]
      const t=performance.now()
      tasks[name](i)
      times[name].push(performance.now()-t)
    }
  }
}
const results=cases.map(({compiler,digest,source,times})=>{
  const measurements={}
  for(const [name,raw] of Object.entries(times)){
    const sorted=raw.toSorted((a,b)=>a-b)
    const pct=p=>+sorted[Math.ceil(n*p)-1].toFixed(4)
    measurements[name]={p50_ms:pct(.5),p95_ms:pct(.95),raw_ms:raw}
  }
  const bytes=compiler.memoryBytes()
  compiler.destroy()
  return {sha256:digest,source_bytes:Buffer.byteLength(source),wasm_memory_bytes:bytes,measurements}
})
console.log(JSON.stringify({node:process.version,samples:n,chart:"braid",results},null,2))
