// Paired CPU-only benchmark through the deployed compiler host API.
// node bench/numeric_guard.mjs --before old.wasm --after new.wasm --samples 51 --out result.json
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync, writeFileSync} from "node:fs"
import {cpus, release} from "node:os"
import {parseArgs} from "node:util"
import {createCompiler} from "../viz/web/engine.js"

const {values:options}=parseArgs({options:{
  before:{type:"string"},after:{type:"string"},samples:{type:"string",default:"51"},
  out:{type:"string"},baseline:{type:"boolean"},facts:{type:"boolean"},
}})
const samples=Number(options.samples),warmups=5,calls=4096
assert.ok(options.before,"Provide --before PATH")
assert.ok(options.after||options.baseline,"Provide --after PATH or --baseline")
assert.ok(Number.isSafeInteger(samples)&&samples>=1&&samples<=1000,"--samples must be in 1..1000")
const name="guard_work",digest=data=>createHash("sha256").update(data).digest("hex")
const images=await Promise.all([options.before,options.after??options.before].map(async path=>{
  const bytes=readFileSync(path)
  return {path,bytes:bytes.length,sha256:digest(bytes),module:await WebAssembly.compile(bytes)}
}))
if(options.baseline)assert.equal(images[0].sha256,images[1].sha256,"Baseline requires identical bytes")
else assert.notEqual(images[0].sha256,images[1].sha256,"Identical bytes require --baseline")

const now=()=>process.hrtime.bigint()
const timed=operation=>{
  const start=now(),value=operation()
  return [value,Number(now()-start)]
}
function stats(raw_ns){
  const ordered=[...raw_ns].sort((a,b)=>a-b)
  const q=p=>ordered[Math.ceil(p*ordered.length)-1]
  return {p50_ns:q(.5),p95_ns:q(.95),raw_ns}
}
function thermal(){
  try{return Number(readFileSync("/sys/class/thermal/thermal_zone0/temp","utf8").trim())/1000}
  catch{return null}
}
function factor(i,count,variant){
  if(variant==="zero_chain"||variant==="live_chain")
    return i>0?"gain":variant==="zero_chain"?"0.0":"1.0"
  return variant==="dynamic"?"gain":variant==="nonunit"&&i===count-1?"1.25":"1.0"
}
function required(count,variant,inferred){
  if(variant==="zero_chain")return inferred?0:count-1
  if(variant==="live_chain")return count-1
  return variant==="unit"?0:variant==="nonunit"?1:count
}
function source(count,key,variant){
  // A new parameter spelling gives each pair an unseen checked definition.
  // Both sides of the literal edit within a pair have the same spelling,
  // fixed arity and exactly the same number and order of float operations.
  const param="value_"+key
  const factors=Array.from({length:count},(_,i)=>factor(i,count,variant))
  return `pub kernel ${name}(${param}: f64, gain: f64) -> f64 { ${param} * ${factors.join(" * ")} }\n`+
    "pub fn unchanged(a: f64) -> f64 { a }\n"
}
function expected(value,gain,count,variant){
  for(let i=0;i<count;i++){
    const operand=factor(i,count,variant)
    value*=operand==="gain"?gain:Number(operand)
    if(!Number.isFinite(value))return null
  }
  return value
}
function fn(module){
  assert.deepEqual(WebAssembly.Module.imports(module),[])
  return new WebAssembly.Instance(module).exports[name]
}
function expectCall(invoke,args,wanted){
  if(wanted===null)assert.throws(()=>invoke(...args),WebAssembly.RuntimeError)
  else assert.equal(invoke(...args),wanted) // Strict assert distinguishes signed zero.
}

const smallest=Number.MIN_VALUE,max=Number.MAX_VALUE
const probes=[
  [-0,1], [0,-1], [smallest,1],[-smallest,-1],
  [max,1],[-max,-1],[max,1.25],[max,0],[-max,-0],[1.25,1.25],[-1.25,-1.25],
]
const adversarial=[[NaN,1],[Infinity,1],[-Infinity,1],[1,NaN],[1,Infinity]]
const divisionCases=[[-0,-1,0],[smallest,-1,-smallest],[max,-1,-max],[-max,1,-max],
  [1,0,null],[1,-0,null],[0,-0,null],[max,0.5,null]]
const divisionSource=`pub kernel ${name}(value:f64, divisor:f64) -> f64 { value / divisor }`
function conformance(compiler,count,variant,policyRequired){
  const program=source(count,"probe",variant)
  const cpu=compiler.compile(program,name,"wasm")
  const invoke=fn(cpu.module)
  for(const args of probes)expectCall(invoke,args,expected(...args,count,variant))
  for(const args of adversarial)expectCall(invoke,args,null)
  const ir=compiler.ir(program,name)
  const guards=ir.finite_guards??null
  if(policyRequired)assert.ok(guards,"Candidate is missing its finite guard policy")
  if(guards){
    assert.equal(guards.operations.length,count)
    if(options.facts&&policyRequired)assert.ok(ir.operand_classes,"Candidate is missing operand classes")
    const expectedRequired=required(count,variant,!!ir.operand_classes)
    assert.equal(guards.operations.filter(item=>item.required).length,expectedRequired)
    assert.ok(guards.operations.every(item=>
      Number.isSafeInteger(item.slot)&&Number.isSafeInteger(item.left)&&Number.isSafeInteger(item.right)&&
      typeof item.required==="boolean"))
  }
  const divide=fn(compiler.compile(divisionSource,name,"wasm").module)
  const divideUnit=fn(compiler.compile(
    `pub kernel ${name}(value:f64) -> f64 { value / -1.0 }`,name,"wasm").module)
  for(const [value,divisor,output] of divisionCases)expectCall(divide,[value,divisor],output)
  for(const value of [-0,0,smallest,-smallest,max,-max])expectCall(divideUnit,[value],value/-1)
  return {source_sha256:digest(program),definition:cpu.id,guard_policy:guards,
    class_policy:ir.operand_classes??null,
    module_bytes:cpu.bytes.length,module_sha256:digest(cpu.bytes)}
}

const values=Float64Array.from({length:calls},(_,i)=>(i%257-128)/32)
const gains=Float64Array.from({length:calls},(_,i)=>i%2?1.25:1)
function batch(invoke){
  let sum=0
  for(let i=0;i<calls;i++)sum+=invoke(values[i],gains[i])
  return sum
}
const start=thermal()
const results=[]
const variants=options.facts?["zero_chain","live_chain"]:["unit","nonunit","dynamic"]
for(const count of [8,32])for(const variant of variants){
  const lanes=[]
  try{
    for(const image of images)lanes.push(await createCompiler(image.module))
    const sanity=lanes.map((compiler,index)=>
      conformance(compiler,count,variant,index===1&&!options.baseline))
    const records=[[],[]]
    const sum=values.reduce((total,value,i)=>total+expected(value,gains[i],count,variant),0)
    for(let i=0;i<warmups+samples;i++){
      const target=source(count,i,variant)
      const isEdit=variant!=="dynamic"
      const alternate=options.facts?(variant==="zero_chain"?"live_chain":"zero_chain"):
        variant==="unit"?"nonunit":"unit"
      const prior=isEdit?source(count,i,alternate):target
      // Reverse the image order on even pairs to balance warm host effects.
      for(const lane of i%2?[0,1]:[1,0]){
        const compiler=lanes[lane]
        const previous=compiler.check(prior)
        const [check,check_ns]=timed(()=>compiler.check(target))
        assert.equal(check.cache_hit,!isEdit)
        if(isEdit){
          assert.deepEqual(check.checked,[name])
          assert.notEqual(check.definitions[name].id,previous.definitions[name].id)
          assert.equal(check.definitions.unchanged.id,previous.definitions.unchanged.id)
        }
        const [edit,emit_ns]=timed(()=>compiler.compile(target,name,"wasm"))
        assert.equal(edit.cache.program,true)
        assert.equal(edit.cache.module,false)
        assert.equal(edit.id,check.definitions[name].id)
        const cold=await createCompiler(images[lane].module)
        let full_ns
        try{
          const [full,elapsed]=timed(()=>cold.compile(target,name,"wasm"))
          full_ns=elapsed
          assert.equal(full.cache.program,false)
          assert.equal(full.cache.module,false)
          assert.deepEqual(edit.bytes,full.bytes)
        }finally{cold.destroy()}
        const invoke=fn(edit.module)
        assert.equal(invoke(-0,1),-0)
        assert.equal(invoke(1.25,1.25),expected(1.25,1.25,count,variant))
        // Warm the already instantiated module outside the timed interval.
        assert.equal(batch(invoke),sum)
        const [checksum,call_ns]=timed(()=>batch(invoke))
        assert.equal(checksum,sum)
        if(i>=warmups)records[lane].push({check_ns,emit_ns,full_ns,call_ns,
          module_bytes:edit.bytes.length,module_sha256:digest(edit.bytes)})
      }
    }
    const timing=["check_ns","emit_ns","full_ns","call_ns"]
    results.push({binary_operations:count,variant,expected_finite_guards:required(count,variant,!!sanity[1].class_policy),
      check_mode:variant==="dynamic"?"exact-source cache-hit control":"one literal edit",
      checksum:sum,paired_order:"alternating after/before and before/after",
      lanes:records.map((rows,lane)=>({image:lane===0?"before":"after",...sanity[lane],
        timing:Object.fromEntries(timing.map(k=>[k,stats(rows.map(row=>row[k]))])),
        module_bytes_per_sample:rows.map(row=>row.module_bytes),
        module_sha256_per_sample:rows.map(row=>row.module_sha256)})),
      paired_after_minus_before:Object.fromEntries(timing.map(k=>[k,stats(records[1].map((row,i)=>row[k]-records[0][i][k]))])),
    })
  }finally{for(const compiler of lanes)compiler.destroy()}
}
const report={
  schema:"viz-lang:numeric-guard-bench@1",baseline:!!options.baseline,facts:!!options.facts,
  images:images.map(({module,...image})=>image),samples,warmups,calls_per_sample:calls,
  process:{node:process.version,platform:process.platform,arch:process.arch,kernel:release(),cpu:cpus()[0]?.model??null},
  thermal_zone0_celsius:{start,end:thermal()},
  denominators:{
    check_ns:"One check request after preparing a prior program. Dynamic control checks the same exact source.",
    emit_ns:"One emit request using the just-checked checkpoint, including emitted-module validation by V8.",
    full_ns:"One emit request using a fresh compiler instance, including first source check and emitted-module validation. Compiler initialization excluded.",
    call_ns:"4096 calls to an already instantiated Wasm function plus JS summation. Includes JS/Wasm boundary and V8 execution; does not isolate branch cost.",
    module_bytes:"Complete emitted Wasm module; carrier compiler Wasm bytes reported separately.",
    same_inputs:options.facts?
      "Both images compile the same definition. Only the first factor changes between zero_chain and live_chain. Subsequent factors are the same dynamic argument. Compare images within each case.":
      "Before/after each emit and execute the same source. Unit and dynamic variants have the same f64 multiply count and arity but use different operands and outputs; compare the image effect within each variant.",
  },
  results,
}
const json=JSON.stringify(report,null,2)+"\n"
if(options.out)writeFileSync(options.out,json)
else process.stdout.write(json)
