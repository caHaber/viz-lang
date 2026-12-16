import assert from "node:assert/strict"
import {execFileSync, spawnSync} from "node:child_process"
import {readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"
import {flowDt,flowFields} from "../web/flow-data.js"
import {referenceFlowStep} from "./flow-oracle.mjs"

const native=process.env.VIZ_FLOW_PROFILE_CLI||process.env.VIZ_STUDY_CLI
const wasm=process.env.VIZ_FLOW_PROFILE_WASM||process.env.VIZ_FLOW_WASM||
  new URL("../../target/viz/viz.wasm",import.meta.url)
const rt=await createRuntime(readFileSync(wasm))
const source=readFileSync(new URL("../examples/flow.viz",import.meta.url),"utf8")
const chart=readFileSync(new URL("../examples/flow_speed.viz",import.meta.url),"utf8")

function wave(t){
  const centered=t-Math.floor(t+.5)
  const y=8*centered*(1-2*Math.abs(centered))
  return y+.225*(y*Math.abs(y)-y)
}
function referenceVelocity(field,[x,y],time){
  if(field==="cell")return [.45*x*(2-x)*(1-2*y),-.45*(2-2*x)*y*(1-y)]
  const bend=.25*wave(time/10)
  const f=bend*x*x+(1-2*bend)*x
  const derivative=2*bend*x+1-2*bend
  const amplitude=Math.PI/10
  return [-amplitude*wave(f/2)*wave(y/2+.25),amplitude*wave(f/2+.25)*wave(y/2)*derivative]
}
function rejectNative(spec,code){
  if(!native)return
  const result=spawnSync(native,["flow-profile","-"],{input:JSON.stringify(spec),encoding:"utf8"})
  assert.equal(result.error,undefined)
  assert.ok(result.status>0)
  assert.equal(JSON.parse(result.stderr).code,code)
}

for(const [name,{u,v}] of Object.entries(flowFields)){
  const field=rt.flowField(source,{u,v})
  const kernels=await Promise.all([u,v].map(component=>rt.std.wasm.compile(source,component)))
  const velocity=(x,y,t)=>kernels.map(k=>k.invoke(x,y,t))
  for(const [seed,index,steps] of [
    [{kind:"halton",count:1152},1151,1200],
    [{kind:"cluster",count:48,center:[0.6,0.4]},21,73],
    [{kind:"grid",grid:[2,3]},5,0],
  ]){
    const {points,sha256}=rt.flowSeeds(seed)
    const spec={field:name,seed,selected_seed:index,phase:10,steps,
      expected_field:field.id,expected_seed_sha256:sha256}
    const profile=rt.flowProfile(spec)
    assert.equal(profile.field_id,field.id)
    assert.equal(profile.field_abi,field.abi)
    assert.equal(profile.seed_sha256,sha256)
    assert.equal(profile.steps,steps)
    assert.equal(profile.chart,"flow_speed")
    assert.equal(profile.source,chart)
    assert.deepEqual(profile.columns,["elapsed","speed"])
    assert.deepEqual(profile.units,["s","m/s"])
    assert.equal(profile.precision,"f64")
    assert.deepEqual(profile,rt.flowProfile(profile.request))
    assert.deepEqual(profile.request,JSON.parse(profile.request_json))
    if(native){
      const input=JSON.stringify(spec)
      const receipt=JSON.parse(execFileSync(native,["flow-profile","-"],{input,encoding:"utf8"}))
      assert.deepEqual(receipt,profile)
    }
    for(const changed of [
      {...spec,expected_field:"stale"},
      {...spec,expected_seed_sha256:"stale"},
      {...profile.request,phase:9.75},
    ]){
      assert.throws(()=>rt.flowProfile(changed),e=>e.code==="E_STALE")
      rejectNative(changed,"E_STALE")
    }

    assert.equal(profile.rows.length,steps+1)
    assert.equal(profile.positions.length,steps+1)
    let point=Array.from(points.subarray(index*2,index*2+2))
    assert.deepEqual(profile.seed_position,point)
    let maxError=0
    for(let i=0;i<=steps;i++){
      const elapsed=i*flowDt,time=spec.phase+elapsed
      const [x,y]=point
      const expected=referenceVelocity(name,point,time)
      const actual=velocity(x,y,time)
      assert.equal(profile.rows[i][0],elapsed)
      maxError=Math.max(maxError,Math.abs(Math.hypot(...expected)-profile.rows[i][1]),
        ...expected.map((n,j)=>Math.abs(n-actual[j])),
        ...point.map((n,j)=>Math.abs(n-profile.positions[i][j])))
      if(i<steps)point=referenceFlowStep(velocity,point,time).point
    }
    assert.ok(maxError<2e-12,{name,seed,steps,maxError})
    console.log("Flow profile",name,seed.kind,steps,{native:!!native,maxError,identity:profile.identity})
  }
}
const rejected={field:"cell",seed:{kind:"halton",count:3},selected_seed:3,phase:0,steps:0}
assert.throws(()=>rt.flowProfile(rejected),e=>e.code==="E_FLOW_PROFILE")
rejectNative(rejected,"E_FLOW_PROFILE")
