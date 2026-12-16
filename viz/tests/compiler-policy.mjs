// Exhaust the finite descriptor domain in both language execution paths,
// then inspect real compiled definitions in the Wasm and native checkers.
import assert from "node:assert/strict"
import {readFileSync,mkdtempSync,rmSync} from "node:fs"
import {createHash} from "node:crypto"
import {execFileSync} from "node:child_process"
import {createCompiler} from "../web/engine.js"

const emit=process.argv.includes("--emit")
const compiler=await createCompiler(readFileSync(process.env.VIZ_WASM??"target/viz/viz.wasm"))
const native=process.env.VIZ_BIN
const digest=input=>createHash("sha256").update(input).digest("hex")
const name="gpu_lowering",qualified="std::compiler::"+name
try{
  const def=compiler.library().definitions.find(d=>d.module==="compiler"&&d.name===name)
  const source=readFileSync("compiler/std/compiler.viz","utf8")
  const {id,module,bytes}=compiler.compile(source,name,"wasm")
  assert.equal(id,def.id)
  const classify=new WebAssembly.Instance(module).exports[name]
  const evaluate=args=>compiler.evaluate(source,name,JSON.stringify(args)).result
  // Each descriptor is one byte in row-major order. No host-specific
  // serialization, timestamps or interpreter caches enter this record.
  const interpreted=[],generated=[],bootstrap=[]
  const flags_lsb=["interaction","summary","explicit","all_i64"]
  assert.deepEqual(compiler.check(source).definitions[name].parameters.map(p=>p.name),["body",...flags_lsb])
  for(let body=0;body<3;body++){
    for(let bits=0;bits<16;bits++){
      const flags=[1,2,4,8].map(flag=>!!(bits&flag))
      const code=classify(BigInt(body),...flags)
      const args=[body,...flags]
      const expected=BigInt(evaluate(args))
      assert.ok(expected>=0n&&expected<=7n)
      assert.equal(code,expected)
      interpreted.push(Number(expected))
      generated.push(Number(code))
      if(native)bootstrap.push(JSON.parse(execFileSync(native,["run","-",name,JSON.stringify(args)],{input:source,encoding:"utf8"})))
    }
  }
  assert.deepEqual([...new Set(generated)].sort(),[0,1,2,3,4,5,6,7])
  assert.deepEqual(Buffer.from(generated),Buffer.from(interpreted))
  if(native){
    assert.deepEqual(bootstrap,generated)
    const dir=mkdtempSync("target/policy-")
    try{
      const file=dir+"/policy.wasm"
      execFileSync(native,["wasm","-",name,file],{input:source})
      assert.deepEqual(readFileSync(file),Buffer.from(bytes))
    }finally{rmSync(dir,{recursive:true,force:true})}
  }
  const receipt={
    schema:"viz-lang:gpu-lowering-table@1",symbol:qualified,policy_id:id,
    body_order:["other","kernel","chart"],flags_lsb,
    wasm_sha256:digest(bytes),table_hex:Buffer.from(generated).toString("hex"),
    table_sha256:digest(Buffer.from(generated)),
  }
  if(!emit){
    const validate=record=>assert.deepEqual(record,receipt,"GPU policy evidence differs from this build")
    const frozen=JSON.parse(readFileSync("bench/fixtures/gpu-lowering.json","utf8"))
    validate(frozen)
    for(const mutation of [{policy_id:digest("other policy")},{flags_lsb:[...flags_lsb].reverse()},
        {wasm_sha256:digest("stale module")},{table_hex:"ff"+receipt.table_hex.slice(2)}])
      assert.throws(()=>validate({...frozen,...mutation}),{code:"ERR_ASSERTION"})
  }
  for(const body of [-1,3]){
    assert.throws(()=>evaluate([body,false,false,false,false]),e=>e.code==="E_REQUIRES")
    assert.throws(()=>classify(BigInt(body),0,0,0,0),WebAssembly.RuntimeError)
  }
  // Editing a copy changes its semantic identity. It never reconfigures the
  // sealed policy that drives checking, even when both names are the same.
  const body=compiler.fields(source,name).find(field=>field.id==="body")
  const alter=value=>({id:body.id,hash:body.hash,value})
  const draft=compiler.preview(source,name,[alter("0")])
  assert.notEqual(compiler.check(draft.source).definitions[name].id,id)
  assert.equal(compiler.evaluate(draft.source,name,"[2,false,true,true,false]").result,"0")
  assert.equal(evaluate([2,false,true,true,false]),"7")
  assert.throws(()=>compiler.preview(draft.source,name,[alter("1")]),{code:"E_EDIT"})
  assert.throws(()=>compiler.preview(source,name,[alter("true")]),{code:"E_TYPE"})
  const program=`
    kernel mapped(x:f64)->f64 { x }
    chart points(x:f64,y:f64){ compute gpu; missing reject; scatter(x,y); }
    chart reduced(g:String,x:f64){ compute gpu; missing reject;
      data rows |> group_by(g) |> summarize(a=min(x)); scatter(group_index,a); }
    chart precise(x:f64,y:f64){missing reject; line(x,y);}
    chart picked(x:f64,y:f64){missing reject; interact select; line(x,y);}
    fn plain(x:f64)->f64{x}
  `
  for(const [symbol,stage] of [["mapped","map"],["points","project"],["reduced","reduce"],
      ["precise",null],["picked",null],["plain",null]]){
    const graph=compiler.graph(program,symbol)
    const {data,layout,presentation,eligible_device:device}=graph.dependency_groups
    for(const group of [data,layout,presentation])assert.ok(!Object.hasOwn(group.definitions,qualified))
    assert.equal(device.definitions[qualified],symbol==="plain"?undefined:id)
    assert.equal(device.eligible,!!stage)
    if(stage){
      const {metadata}=graph.nodes["backend/kernel"]
      assert.equal(metadata.stage,stage)
      assert.equal(metadata.precision,"f32")
      assert.equal(metadata.lowering_policy_id,id)
    }else assert.equal(device.diagnostic_code,symbol==="plain"?"E_CHART":"E_GPU_PRECISION")
    if(native){
      const checked=JSON.parse(execFileSync(native,["graph","-",symbol],{input:program,encoding:"utf8"}))
      assert.deepEqual(checked.dependency_groups,graph.dependency_groups)
    }
  }
  // The caller's program may bind an identically named ordinary function.
  // It cannot inject a replacement for the compiler's own definition.
  const shadow="fn gpu_lowering(x:i64)->i64{0}\n"+program
  assert.equal(compiler.graph(shadow,"points").nodes["backend/kernel"].metadata.lowering_policy_id,id)
  if(emit)console.log(JSON.stringify(receipt,null,2))
  else console.log("Compiler policy passed 48 descriptors, rejected inputs, stage and dependency checks")
}finally{compiler.destroy()}
