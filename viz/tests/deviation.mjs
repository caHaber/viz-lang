// Exercise checked summary closures through the Wasm renderer and its graph.
// Keep the ordinate unscaled so subnormal values reach the assertion directly.
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"

const native=process.argv[2]
const wasm=readFileSync(process.argv[3]??new URL("../../target/viz/viz.wasm",import.meta.url))
const runtime=await createRuntime(wasm,{compute:"wasm"})
const source=stat=>`chart deviation(g:String,x:f64) {
  missing drop;
  data rows |> group_by(g) |> summarize(spread=${stat}(x));
  scatter(group_index,spread);
}`
const pair=(stat,a,b)=>runtime.prepare(source(stat),"deviation",[["a",a],["a",b]])
const value=chart=>chart.series[0].points[0][1]
const tiny=Number.MIN_VALUE, max=Number.MAX_VALUE
try{
  for(const stat of ["sd","se"]){
    const input=source(stat)
    const name="sample_"+stat+"_from_norm"
    const graph=runtime.graph(input,"deviation")
    const deps=graph.dependency_groups.data.definitions
    const key="std::stats::"+name
    assert.deepEqual(Object.keys(deps),[key])
    assert.match(deps[key],/^[a-f0-9]{64}$/)
    assert.equal(graph.nodes["summary/"+name].metadata.implementation,"viz-lang:reference-deviation@1")
    if(native){
      const checked=JSON.parse(execFileSync(native,["graph","-","deviation"],{input,encoding:"utf8"}))
      assert.deepEqual(checked.dependency_groups,graph.dependency_groups)
    }
    const data=[["a",1],["absent",null],["b",3],["a",5],["b",3]]
    const ordinary=await runtime.prepare(input,"deviation",data)
    assert.deepEqual(ordinary.execution.data_helpers,deps)
    assert.deepEqual(ordinary.execution.groups,[2,2])
    const spread=value(ordinary)
    assert.ok(Math.abs(spread-(stat==="sd"?2*Math.SQRT2:2))<1e-14)
    assert.deepEqual(ordinary.series[0].points[1],[1,0,0])
    assert.equal(value(await pair(stat,1e16,1e16+2)),stat==="sd"?Math.SQRT2:1)
    assert.equal(value(await pair(stat,max,max)),0)
    assert.equal(value(await pair(stat,-0,0)),0)
    await assert.rejects(runtime.prepare(input,"deviation",[["one",1],["one",null]]),{code:"E_SUMMARY"})
    const helper="use "+key+";"
    assert.throws(()=>runtime.compiler.evaluate(helper,name,"[1,1,false]"),{code:"E_REQUIRES"})
  }
  assert.equal(value(await pair("se",-max,max)),max)
  await assert.rejects(pair("sd",-max,max),{code:"E_SUMMARY"})
  for(const [ticks,expected] of [[1,0],[3,2],[5,2],[7,4]]){
    assert.equal(value(await pair("se",0,ticks*tiny)),expected*tiny)
    assert.equal(value(await pair("sd",0,ticks*tiny)),Math.round(ticks/Math.SQRT2)*tiny)
  }
  console.log("Wasm checked sample SD and SE, ordinary groups, missing rows, ties, extreme finite values and guards passed")
}finally{runtime.destroy()}
