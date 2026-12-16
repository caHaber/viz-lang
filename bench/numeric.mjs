// Portable reference for the common numeric subset. Native interpreter calls
// and cross-checks are deliberately outside the timing loop. No device needed.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {createHash} from "node:crypto"
import {spawnSync} from "node:child_process"
import {fileURLToPath} from "node:url"
import {createCompiler} from "../viz/web/engine.js"

const [file="docs/viz.wasm",count="31"]=process.argv.slice(2)
const samples=Number(count),warmups=8,batch=4096
assert.ok(Number.isInteger(samples)&&samples>=1&&samples<=10000)
const fixture=fileURLToPath(new URL("fixtures/numeric.viz",import.meta.url))
const source=readFileSync(fixture,"utf8")
const suite=readFileSync(new URL("fixtures/numeric.json",import.meta.url),"utf8")
const cases=JSON.parse(suite)
const bytes=readFileSync(file)
const hash=bytes=>createHash("sha256").update(bytes).digest("hex")
const compiler=await createCompiler(bytes)
const input=Array.from({length:batch},(_,i)=>[i%257/32,1+i%16/16,2+i%7/8])
const references={
  affine:(a,b,c)=>a*b+c,
  window:(a,b,c)=>{const x=a>=b?a:b;return x<=c?x:c},
  contrast:(a,b,c)=>(a-b)/(a+b)*c,
  guarded:(a,b,c)=>a/b+c,
}

const native=process.env.VIZ_BIN
const raw=args=>"["+args.map(n=>n==="-0"?"-0.0":n).join(",")+"]"
function checkNative(name,input,expected){
  const r=spawnSync(native,["run",fixture,name,raw(input)],{encoding:"utf8"})
  assert.ifError(r.error)
  if(expected.startsWith("E_")){
    assert.notEqual(r.status,0)
    assert.equal(JSON.parse(r.stderr).code,expected)
  }else{
    assert.equal(r.status,0,r.stderr)
    assert.equal(JSON.parse(r.stdout),Number(expected),name+" "+input)
  }
}

function runBatch(fn){
  let sum=0
  for(let i=0;i<batch;i++){
    const row=input[i]
    sum+=fn(row[0],row[1],row[2])
  }
  return sum
}

try {
  const report=compiler.check(source)
  for(const [name,tests] of Object.entries(cases)){
    const cpu=compiler.compile(source,name,"wasm")
    const {exports}=new WebAssembly.Instance(cpu.module)
    assert.deepEqual(WebAssembly.Module.imports(cpu.module),[])
    const fn=exports[name]
    const shader=name==="guarded"?null:compiler.compile(source,name,"webgpu").wgsl
    for(const [args,expected] of tests){
      if(native)checkNative(name,args,expected)
      if(expected.startsWith("E_"))assert.throws(()=>fn(...args.map(Number)),WebAssembly.RuntimeError)
      else assert.equal(fn(...args.map(Number)),Number(expected),name+" "+args)
    }
    for(const x of [NaN,Infinity,-Infinity]){
      for(let i=0;i<3;i++)assert.throws(()=>fn(...[1,1,1].with(i,x)),WebAssembly.RuntimeError)
    }
    const reference=references[name]
    for(const row of input)assert.equal(fn(...row),reference(...row))
    const checksum=runBatch(reference),times=[]
    for(let i=0;i<samples+warmups;i++){
      const t=process.hrtime.bigint()
      const value=runBatch(fn)
      const elapsed=Number(process.hrtime.bigint()-t)
      assert.equal(value,checksum)
      if(i>=warmups)times.push(elapsed)
    }
    console.log(JSON.stringify({schema:"viz-lang:numeric-bench@1",backend:"wasm",name,
      source_sha256:hash(source),cases_sha256:hash(suite),checker:report.checker,definition:cpu.id,
      module_sha256:hash(cpu.bytes),module_bytes:cpu.bytes.length,shader_sha256:shader&&hash(shader),
      node:process.version,architecture:process.arch,compiler_bytes:compiler.memoryBytes(),
      native_interpreter:!!native,checked_cases:tests.length,warmups,batch,checksum,
      timed:"4096 JS to Wasm scalar calls plus summation",samples_ns:times}))
  }
}finally{compiler.destroy()}
