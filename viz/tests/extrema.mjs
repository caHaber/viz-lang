// Shared pair semantics, actual checked summary results and graph placement.
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"

const bytes=readFileSync(process.argv[2]??new URL("../../target/viz/viz.wasm",import.meta.url))
const runtime=await createRuntime(bytes,{compute:"wasm"})
const lowering=runtime.compiler.library().definitions.find(d=>d.module==="compiler"&&d.name==="gpu_lowering").id
const chart=reducers=>`chart limits(g:String,x:f64) {
  missing drop; compute gpu;
  data rows |> group_by(g) |> summarize(${reducers});
  scatter(group_index,a);
}`
const min="std::stats::minimum_pair",max="std::stats::maximum_pair"
try{
  for(const [symbol,test] of [[min,(x,y)=>x<=y?x:y],[max,(x,y)=>x>=y?x:y]]){
    const name=symbol.split("::").at(-1),source="use "+symbol+";"
    const cpu=runtime.compiler.compile(source,name,"wasm")
    const step=new WebAssembly.Instance(cpu.module).exports[name]
    for(const x of [-0,0,-1,7,Number.MIN_VALUE,Number.MAX_VALUE,-Number.MAX_VALUE]){
      for(const y of [-0,0,-1,3,Number.MIN_VALUE,Number.MAX_VALUE,-Number.MAX_VALUE])
        assert.equal(step(x,y),test(x,y))
    }
    for(const nonfinite of [NaN,Infinity,-Infinity]){
      assert.throws(()=>step(nonfinite,3),WebAssembly.RuntimeError)
      assert.throws(()=>step(3,nonfinite),WebAssembly.RuntimeError)
    }
  }
  for(const [reducers,names] of [["a=mean(x)",[]],["a=min(x)",[min]],["a=max(x)",[max]],["a=min(x),b=max(x)",[max,min]]]){
    const source=chart(reducers),graph=runtime.graph(source,"limits")
    const groups=graph.dependency_groups
    assert.deepEqual(Object.keys(groups.data.definitions),names)
    assert.equal(groups.eligible_device.eligible,true)
    assert.deepEqual(groups.eligible_device.definitions,{"std::compiler::gpu_lowering":lowering,...groups.data.definitions})
    for(const symbol of names){
      const node=graph.nodes["summary/"+symbol.split("::").at(-1)]
      assert.equal(node.metadata.implementation,"viz-lang:extrema-fold@1")
      assert.equal(node.metadata.definition_id,groups.data.definitions[symbol])
      assert.equal(node.metadata.device_precision,"f32")
      assert.ok(groups.eligible_device.upstream_nodes.includes(node.id))
    }
    if(process.env.VIZ_BIN){
      const native=JSON.parse(execFileSync(process.env.VIZ_BIN,["graph","-","limits"],{input:source}))
      assert.deepEqual(native.dependency_groups,groups)
    }
  }
  const source=chart("a=min(x),b=max(x)").replace("scatter(group_index,a);","scatter(group_index,a); scatter(group_index,b);")
  const rows=[["z",3],["dropped",null],["a",-5],["z",2],["a",6],["a",6],["only",8]]
  const result=await runtime.prepare(source,"limits",rows)
  assert.deepEqual(result.categories,["z","a","only"])
  assert.deepEqual(result.execution.groups,[2,3,1])
  assert.deepEqual(result.series.map(s=>s.points.map(point=>point[1])),[[2,-5,8],[3,6,8]])
  const tiny=Number.MIN_VALUE
  const extremes=await runtime.prepare(source,"limits",[["x",-tiny],["x",tiny],["y",Number.MAX_VALUE],["y",-Number.MAX_VALUE]])
  assert.deepEqual(extremes.series.map(s=>s.points.map(point=>point[1])),[[-tiny,-Number.MAX_VALUE],[tiny,Number.MAX_VALUE]])
  await assert.rejects(runtime.prepare(source.replace("missing drop","missing reject"),"limits",rows),{code:"E_ROW"})
  assert.throws(()=>runtime.compiler.check(chart("a=min(x),b=quantile(x,0.9)")),{code:"E_SUMMARY"})
  console.log("Checked extrema passed scalar Wasm guards, ties, group order, missing values and precise dependency selection")
}finally{runtime.destroy()}
