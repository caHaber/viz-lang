// Verify the reference execution, emitted modules and compiler queries
// against outputs frozen before the common scalar instruction path.
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import {createCompiler} from "../web/engine.js"

const file="bench/fixtures/numeric.viz"
const source=readFileSync(file,"utf8")
const suite=readFileSync("bench/fixtures/numeric.json","utf8")
const frozen=JSON.parse(readFileSync("bench/fixtures/numeric.expected.json","utf8"))
const hash=s=>createHash("sha256").update(s).digest("hex")
const native=process.env.VIZ_BIN
const compiler=await createCompiler(readFileSync(process.argv[2]??"target/viz/viz.wasm"))
try{
  assert.equal(hash(source),frozen.source_sha256)
  assert.equal(hash(suite),frozen.cases_sha256)
  let count=0
  for(const [name,cases] of Object.entries(JSON.parse(suite))){
    const ir=compiler.ir(source,name),graph=compiler.irFlow(source,name)
    assert.equal(ir.format,"viz-lang:numeric-ir@1")
    assert.deepEqual(ir,compiler.ir(source,name))
    if(native){
      const query=(...opts)=>JSON.parse(execFileSync(native,["ir",file,name,...opts],{encoding:"utf8"}))
      assert.deepEqual(ir,query())
      assert.deepEqual(graph,query("--flow"))
      assert.deepEqual(compiler.irTrace(source,name,[3,-3,2]),query("--trace","[3,-3,2]"))
    }
    assert.equal(ir.locations.length,ir.steps.length)
    assert.equal(graph.categories.length,ir.steps.length+1)
    assert.ok(graph.rows.every(([i,j])=>i<j))
    assert.deepEqual(graph.rows.at(-1),[ir.result,ir.steps.length,1])
    const cpu=compiler.compile(source,name,"wasm")
    assert.equal(cpu.id,ir.definition_id)
    assert.equal(hash(cpu.bytes),frozen.artifacts[name].module_sha256)
    const fn=new WebAssembly.Instance(cpu.module).exports[name]
    if(frozen.artifacts[name].shader_sha256){
      const gpu=compiler.compile(source,name,"webgpu")
      assert.equal(hash(gpu.wgsl),frozen.artifacts[name].shader_sha256)
      assert.equal(gpu.abi.precision,"f32")
    }
    for(const [input,want] of cases){
      const args=input.map(Number),trace=compiler.irTrace(source,name,args)
      if(want.startsWith("E_")){
        assert.equal(trace.failure.code,want)
        assert.equal(trace.result,null)
        assert.throws(()=>compiler.ir(source,name,args),{code:want})
        assert.throws(()=>fn(...args),WebAssembly.RuntimeError)
      }else{
        assert.equal(trace.failure,null)
        assert.equal(trace.result,Number(want))
        assert.equal(trace.values[ir.result],Number(want))
        assert.equal(compiler.ir(source,name,args),Number(want))
        assert.equal(fn(...args),Number(want))
      }
      count++
    }
  }
  const unsupported="fn g(x:f64)->f64{ if x>0.0 { x } else { -x } }"
  assert.throws(()=>compiler.ir(unsupported,"g"),{code:"E_IR_SUBSET"})
  const fn=new WebAssembly.Instance(compiler.compile(unsupported,"g","wasm").module).exports.g
  assert.equal(fn(-3),3)
  const deep="fn g(x:f64)->f64{"+Array(36).fill("x").join("+")+"}"
  assert.ok(compiler.ir(deep,"g").steps.length>64)
  assert.throws(()=>compiler.irFlow(deep,"g"),{code:"E_GRAPH_FLOW"})
  assert.throws(()=>compiler.ir(source,"contrast",[0]),{code:"E_ARG"})
  assert.equal(compiler.ir(source,"contrast",[3,1,2]),1)
  console.log(count+" numeric cases, four scalar modules, three shaders and guarded traces passed"+(native?" with native IR parity":""))
}finally{compiler.destroy()}
