// The descriptor oracle is independent of actual f64 behavior. Test the
// installed table separately from the decisions taken at real instruction sites.
import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {readFileSync} from "node:fs"
import {createCompiler} from "../web/engine.js"

const compiler=await createCompiler(readFileSync(process.env.VIZ_WASM??"target/viz/viz.wasm"))
const source=`
pub fn exact(x:f64,y:f64)->f64 { (x * (y * -0.0)) + (x * fmin(-1.0, 1.0)) }
pub fn zero(x:f64,y:f64)->f64 { (x * (0.0 / y)) * fmax(-0.0, 0.0) }
pub fn bounded(x:f64)->f64
  requires x * -0.0 == 0.0
  ensures result * x == 0.0
{ x * 0.0 }
pub fn order(x:f64,y:f64)->f64 { ((x * 2.0) * 0.0) + (0.0 / y) }
pub fn identity(x:f64)->f64 { x }
`
const numbers=args=>"["+args.map(a=>Object.is(a,-0)?"-0.0":String(a)).join(",")+"]"
const definition="std::compiler::numeric_class"
const pairs=[[-0,0],[0,-0],[1,-1],[-1,1],[Number.MAX_VALUE,-1],[-Number.MAX_VALUE,0],
  [Number.MIN_VALUE,-Number.MIN_VALUE],[-0,Number.MIN_VALUE],[1,-0]]
const cases=[
  ["exact",[false,false,false,false],(x,y)=>x*(y*-0)+x*-1],
  ["zero",[true,false,false],(x,y)=>(x*(0/y))*-0],
  ["bounded",[false,false,false],x=>x*0],
  ["order",[true,false,true,false],(x,y)=>(x*2)*0+(0/y)],
]
try{
  const policyId=compiler.check("use "+definition+";").definitions.numeric_class.id
  const expected=[]
  for(const [name,guards,evaluate] of cases){
    const ir=compiler.ir(source,name),classes=ir.operand_classes
    assert.equal(classes.symbol,definition)
    assert.equal(classes.definition_id,policyId)
    assert.equal(classes.slots.length,ir.steps.length)
    const graph=compiler.graph(source,name)
    assert.deepEqual(graph.nodes["backend/numeric-classes"].metadata,classes)
    assert.deepEqual(graph.nodes["backend/numeric-guards"].metadata,ir.finite_guards)
    assert.deepEqual(graph.nodes["backend/numeric-guards"].input_nodes,["backend/numeric-classes"])
    assert.deepEqual(ir.finite_guards.operations.map(o=>o.required),guards,name)
    const artifact=compiler.compile(source,name,"wasm")
    const invoke=new WebAssembly.Instance(artifact.module).exports[name]
    for(const pair of pairs){
      const args=pair.slice(0,evaluate.length)
      const trace=compiler.irTrace(source,name,args)
      const interpreted=()=>JSON.parse(compiler.evaluate(source,name,numbers(args)).result)
      const result=evaluate(...args)
      if(Number.isFinite(result)){
        assert.equal(invoke(...args),result,name)
        assert.equal(interpreted(),result,name)
        assert.equal(trace.result,result,name)
      }else{
        assert.throws(()=>invoke(...args),WebAssembly.RuntimeError)
        assert.throws(interpreted,{code:"E_TRAP"})
        assert.equal(trace.failure.code,"E_TRAP")
        if(name==="order"&&!Number.isFinite(pair[0]*2))assert.match(trace.failure.message,/non-finite/)
        else assert.match(trace.failure.message,/division by zero/)
      }
      for(const [slot,value] of trace.values.entries()){
        if(typeof value==="boolean")assert.equal(classes.slots[slot],null)
        else if(classes.slots[slot]===1)assert.equal(Math.abs(value),0)
        else if(classes.slots[slot]===2)assert.equal(Math.abs(value),1)
        else assert.equal(classes.slots[slot],0)
      }
    }
    expected.push({name,ir,bytes:artifact.bytes})
  }
  assert.equal(compiler.ir(source,"identity").operand_classes,undefined)
  const draft="fn numeric_class(op:i64,left:i64,right:i64)->i64{2}\n"+source
  assert.deepEqual(compiler.ir(draft,"order"),compiler.ir(source,"order"))
  if(process.env.VIZ_BIN){
    const native=requests=>{
      const child=spawnSync(process.env.VIZ_BIN,["session"],{encoding:"utf8",
        input:requests.map(r=>JSON.stringify(r)).join("\n")+"\n"})
      assert.ifError(child.error)
      assert.equal(child.status,0,child.stderr)
      return child.stdout.trim().split("\n").map(raw=>{
        const r=JSON.parse(raw)
        assert.ok(r.ok,r.error?.message)
        return r.ok
      })
    }
    const check={op:"check",source}
    const [{program}]=native([check])
    const [, ...answers]=native([check,...expected.flatMap(({name})=>[
      {op:"ir",name,program},{op:"compile",name,program,target:"wasm"}])])
    for(const [i,item] of expected.entries()){
      assert.deepEqual(answers[2*i],item.ir)
      assert.deepEqual(Buffer.from(answers[2*i+1].binary,"base64"),Buffer.from(item.bytes))
    }
  }
  console.log("Operand classes passed signed zero, subnormals, ordered failure, sealed IDs and direct Wasm checks")
}finally{compiler.destroy()}
