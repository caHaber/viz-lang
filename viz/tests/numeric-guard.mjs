import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {readFileSync} from "node:fs"
import {createCompiler} from "../web/engine.js"

const compiler=await createCompiler(readFileSync(process.env.VIZ_WASM??"target/viz/viz.wasm"))
const native=process.env.VIZ_BIN
const policy="use std::compiler::numeric_guard;"
const policyName="numeric_guard",symbol="std::compiler::numeric_guard"
const expected=(op,left,right)=>[
  left!==1&&right!==1,
  left!==1&&right!==1,
  left===0&&right===0,
  right!==2,
][op]
const numbers=args=>"["+args.map(value=>Object.is(value,-0)?"-0.0":String(value)).join(",")+"]"
function direct(source,name){
  const {module}=compiler.compile(source,name,"wasm")
  assert.deepEqual(WebAssembly.Module.imports(module),[])
  return new WebAssembly.Instance(module).exports[name]
}
const interpreted=(source,name,args)=>JSON.parse(compiler.evaluate(source,name,numbers(args)).result)
const rawCases=[
  [Number.MAX_VALUE,Number.MAX_VALUE],
  [Number.MAX_VALUE,Number.MIN_VALUE],
  [-0,1],[0,-0],[3,2],
]
const arith=[(a,b)=>a+b,(a,b)=>a-b,(a,b)=>a*b,(a,b)=>a/b]
try{
  const policyId=compiler.check(policy).definitions[policyName].id
  assert.match(policyId,/^[a-f0-9]{64}$/)
  const classify=direct(policy,policyName)
  for(const [op,operator] of ["+","-","*","/"].entries()){
    for(const [left,[a,aval]] of [["x",undefined],["-0.0",-0],["-1.0",-1]].entries()){
      for(const [right,[b,bval]] of [["y",undefined],["0.0",0],["1.0",1]].entries()){
        const keep=expected(op,left,right)
        const args=[op,left,right]
        assert.equal(interpreted(policy,policyName,args),keep)
        assert.equal(classify(...args.map(BigInt)),Number(keep))
        const source=`pub fn subject(x:f64,y:f64)->f64 { ${a} ${operator} ${b} }`
        const ir=compiler.ir(source,"subject")
        assert.equal(ir.format,"viz-lang:numeric-ir@1")
        const finiteGuards={symbol,definition_id:policyId,operations:[{
          slot:ir.result,op,left,right,required:keep,
        }]}
        assert.deepEqual(ir.finite_guards,finiteGuards)
        const graph=compiler.graph(source,"subject")
        assert.deepEqual(graph.nodes["backend/numeric-guards"].metadata,finiteGuards)
        const subject=direct(source,"subject")
        for(const input of rawCases){
          const aValue=aval??input[0],bValue=bval??input[1]
          const result=arith[op](aValue,bValue)
          if(!Number.isFinite(result)){
            assert.throws(()=>subject(...input),WebAssembly.RuntimeError)
            assert.throws(()=>interpreted(source,"subject",input),{code:"E_TRAP"})
          }else{
            assert.equal(subject(...input),result)
            assert.equal(interpreted(source,"subject",input),result)
          }
        }
      }
    }
  }
  for(const [axis,max] of [[0,3],[1,2],[2,2]]){
    for(const invalid of [-1,max+1]){
      const args=[0,0,0]
      args[axis]=invalid
      assert.throws(()=>interpreted(policy,policyName,args),{code:"E_REQUIRES"})
      assert.throws(()=>classify(...args.map(BigInt)),WebAssembly.RuntimeError)
    }
  }

  const source=`
    fn zeros(x:f64,unused:f64)->f64{x * -0.0}
    fn nested(x:f64)->f64{(x * 2.0) + -0.0}
    fn order(a:f64,b:f64)->f64
      requires a + -0.0 >= 0.0
      requires 1.0 / b < 0.0
      ensures result + -0.0 >= 0.0
      ensures result / a > 0.0
    { a / -1.0 }
    fn untouched(x:f64)->f64{x}
  `
  const zeros=direct(source,"zeros")
  assert.equal(zeros(1,4),-0)
  assert.equal(zeros(-1,4),0)
  for(const invalid of [NaN,Infinity,-Infinity]){
    assert.throws(()=>zeros(1,invalid),WebAssembly.RuntimeError)
    assert.throws(()=>zeros(invalid,4),WebAssembly.RuntimeError)
  }
  const nested=direct(source,"nested")
  assert.throws(()=>nested(Number.MAX_VALUE),WebAssembly.RuntimeError)
  const failure=compiler.irTrace(source,"nested",[Number.MAX_VALUE]).failure
  assert.equal(failure.code,"E_TRAP")
  assert.match(failure.message,/non-finite f64 result in \*/)
  const order=direct(source,"order")
  for(const [args,code,message] of [
    [[-1,0],"E_REQUIRES","requires clause 1"],
    [[1,0],"E_TRAP","requires clause 2 failed: division by zero"],
    [[1,-1],"E_ENSURES","ensures clause 1"],
    [[0,-1],"E_TRAP","ensures clause 2 failed: division by zero"],
  ]){
    assert.throws(()=>order(...args),WebAssembly.RuntimeError)
    const trace=compiler.irTrace(source,"order",args)
    assert.equal(trace.failure.code,code)
    assert.ok(trace.failure.message.includes(message),trace.failure.message)
  }
  const editSource=source.replace("x * -0.0","x * 2.0")
  const field=compiler.fields(editSource,"zeros").find(field=>field.id==="body")
  for(const [literal,right,required] of [["-0.0",1,false],["-1.0",2,false],["-2.0",0,true]]){
    const draft=compiler.preview(editSource,"zeros",[{id:field.id,hash:field.hash,value:"x * "+literal}])
    const ir=compiler.ir(draft.source,"zeros")
    assert.deepEqual(ir.finite_guards.operations,[{slot:ir.result,op:2,left:0,right,required}])
    assert.deepEqual(compiler.ir(draft.source,"untouched"),compiler.ir(source,"untouched"))
  }
  assert.equal(compiler.ir(source,"untouched").finite_guards,undefined)
  const shadow="fn numeric_guard(op:i64,left:i64,right:i64)->bool{false}\n"
  assert.deepEqual(compiler.ir(shadow+source,"nested"),compiler.ir(source,"nested"))
  if(native){
    const query=(op,name)=>JSON.parse(execFileSync(native,[op,"-",name],{input:source,encoding:"utf8"}))
    for(const name of ["zeros","nested","order","untouched"]){
      assert.deepEqual(query("ir",name),compiler.ir(source,name))
      assert.deepEqual(query("graph",name),compiler.graph(source,name))
    }
  }
  console.log("Numeric guard policy passed all 36 descriptors, checked metadata, exact Wasm and trap order")
}finally{compiler.destroy()}
