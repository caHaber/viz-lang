import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"
import {flowDt,flowFields} from "../web/flow-data.js"
import {referenceFlowStep} from "./flow-oracle.mjs"

const file=process.argv[2]??new URL("../../target/viz/viz.wasm",import.meta.url)
const source=readFileSync(new URL("../examples/flow.viz",import.meta.url),"utf8")
const runtime=await createRuntime(readFileSync(file),{compute:"wasm"})
const close=(a,b)=>assert.ok(Math.abs(a-b)<2e-12,`${a} differs from ${b}`)
try{
  const helper="flow_advance_axis"
  const library=runtime.compiler.check(`use std::flow::${helper};`)
  const starts=[[0,0],[0,.39],[2,1],[.21,.59],[1.73,.17]]
  for(const [field,{u,v}] of Object.entries(flowFields)){
    const program=runtime.flowField(source,{u,v})
    assert.equal(program.advance.id,library.definitions[helper].id)
    const scalar=await Promise.all([u,v].map(name=>runtime.std.wasm.compile(source,name)))
    const velocity=(x,y,t)=>scalar.map(kernel=>kernel.invoke(x,y,t))
    const start_tick=1024,steps=64,phase=10
    const request={field,expected_field:program.id,phase,start_tick,steps,positions:starts}
    const actual=runtime.flowCanvas(request)
    assert.ok(actual instanceof Float64Array)
    assert.equal(actual.length,steps*starts.length*3)
    const positions=[...starts]
    for(let age=0;age<steps;age++)for(let i=0;i<positions.length;i++){
      const {point,speed}=referenceFlowStep(velocity,positions[i],phase+(start_tick+age)*flowDt)
      positions[i]=point
      const j=(age*positions.length+i)*3
      close(actual[j],point[0]); close(actual[j+1],point[1]); close(actual[j+2],speed)
    }
    const first=runtime.flowCanvas({...request,steps:32})
    const last=first.length-starts.length*3
    const next=starts.map((_,i)=>[first[last+3*i],first[last+3*i+1]])
    const second=runtime.flowCanvas({...request,start_tick:start_tick+32,steps:32,positions:next})
    assert.deepEqual([...first,...second],[...actual])
    assert.throws(()=>runtime.flowCanvas({...request,expected_field:"stale"}),{code:"E_STALE"})
    assert.throws(()=>runtime.flowCanvas({...request,positions:[[2.125,.5]]}),{code:"E_FLOW_PROFILE"})
    assert.throws(()=>runtime.flowCanvas({...request,start_tick:1200}),{code:"E_FLOW_PROFILE"})
  }
  const closure=`${source}\nuse std::flow::${helper};`
  const {u,v}=flowFields.gyre
  const standard=runtime.flowField(closure,{u,v,advance:helper})
  const [control]=runtime.compiler.fields(closure,helper)
  const slow="fmin(upper, fmax(0.0, position + 0.5 * step * velocity))"
  const proposed=runtime.compiler.preview(closure,helper,[{id:control.id,hash:control.hash,value:slow}])
  const changed=runtime.flowField(proposed.source,{u,v,advance:helper})
  assert.equal(changed.dependency_groups.velocity,standard.dependency_groups.velocity)
  assert.notEqual(changed.dependency_groups.integration,standard.dependency_groups.integration)
  assert.notEqual(changed.dependency_groups.eligible_device,standard.dependency_groups.eligible_device)
  assert.notEqual(changed.transport.shader_hash,standard.transport.shader_hash)
  assert.throws(()=>runtime.compiler.preview(proposed.source,helper,[{id:control.id,hash:control.hash,value:slow}]))
  assert.throws(()=>{
    const bad=runtime.compiler.preview(closure,helper,[{id:control.id,hash:control.hash,value:"position / step"}])
    runtime.flowField(bad.source,{u,v,advance:helper})
  },{code:"E_FLOW"})
  console.log("Checked Flow advance agrees with f64 midpoint trajectories and guards candidate identities")
}finally{runtime.destroy()}
