// Compare the exact canonical native request, Wasm handle and an independent
// interpolation oracle. Pass a matching viz binary to include the CLI.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {execFileSync} from "node:child_process"
import {readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"
import {checkFlightScene,sampleFlight} from "./flight-oracle.mjs"

const read=file=>readFileSync(new URL("../../"+file,import.meta.url),"utf8")
const native=process.argv[2]
const runtime=await createRuntime(readFileSync(process.argv[3]||new URL("../../target/viz/viz.wasm",import.meta.url)))
const close=(a,b)=>assert.ok(Math.abs(a-b)<=2e-11,JSON.stringify({actual:a,expected:b}))
const error=code=>e=>e.code===code
const fixture=name=>"viz/examples/aircraft/"+name+".json"
for(const name of ["basin","coastal"]){
  const path=fixture(name)
  const raw=read(path)
  const spec=read("examples/flight/"+name+".json")
  const {chart,elapsed,expected_frame}=JSON.parse(spec)
  const ref=checkFlightScene(JSON.parse(raw))
  const scene=runtime.flightScene(raw,expected_frame)
  assert.equal(scene.raw,raw)
  assert.ok(Object.isFrozen(scene.timeline[0].position))
  assert.throws(()=>{scene.timeline[0].position[2]=7},TypeError)
  assert.equal(scene.identity.raw_sha256,createHash("sha256").update(raw).digest("hex"))
  assert.deepEqual(scene.timeline,ref.timeline)
  const plan=runtime.flightPlan(raw,spec)
  assert.deepEqual(plan.table,scene.project(chart))
  assert.deepEqual(plan.sample.values,scene.sample(elapsed))
  assert.equal(plan.chart.points_per_series,ref.timeline.length)
  assert.equal(plan.chart.definition,runtime.compiler.check(plan.chart.source).definitions[chart].id)
  assert.equal(plan.chart.name,chart)
  assert.deepEqual(plan.chart.dependencies,runtime.compiler.graph(plan.chart.source,chart).dependency_groups)
  assert.deepEqual(runtime.flightPlan(raw,plan.request_json),plan)
  assert.throws(()=>runtime.flightPlan(raw+" ",plan.request_json),error("E_FLIGHT_STALE"))
  assert.throws(()=>runtime.flightPlan(raw,JSON.stringify({...plan.request,elapsed:elapsed+1})),error("E_FLIGHT_STALE"))
  if(native){
    const result=JSON.parse(execFileSync(native,["flight-plan",path,"-"],{input:plan.request_json}))
    assert.deepEqual(result,plan)
  }
  const original=scene.sample(elapsed,true)
  const saved=structuredClone(original)
  for(const instant of [-1,0,1,elapsed,scene.duration+1,...scene.timeline.flatMap(row=>[row.t-1e-8,row.t,row.t+1e-8])]){
    const sample=scene.sample(instant,true)
    const expected=sampleFlight(ref,instant)
    for(const key of Object.keys(expected)){
      if(key==="position")sample.position.forEach((v,i)=>close(v,expected.position[i]))
      else close(sample[key],expected[key])
    }
    const start=Math.max(0,expected.t-30)
    close(sample.start_up,sampleFlight(ref,start).position[2])
    sample.climb.forEach((v,i)=>close(v,sampleFlight(ref,start+(expected.t-start)*i/16).vertical))
  }
  assert.deepEqual(original,saved)
  assert.throws(()=>scene.sample(NaN),error("E_FLIGHT"))
  assert.throws(()=>scene.sample(Infinity),error("E_FLIGHT"))
  assert.throws(()=>runtime.flightScene(raw,{...expected_frame,origin:"wrong frame"}))
  assert.throws(()=>runtime.flightScene(raw,{...expected_frame,orgin:"typo"}))
  assert.throws(()=>runtime.flightScene(JSON.parse(raw)),TypeError)
  scene.destroy()
  scene.destroy()
  assert.throws(()=>scene.project(chart),error("E_FLIGHT_HANDLE"))
  assert.throws(()=>scene.sample(elapsed),error("E_FLIGHT_HANDLE"))
}
const raw=read(fixture("basin"))
const signed=runtime.flightPlan(raw,'{"chart":"basin_path","elapsed":-0.0}')
assert.equal(Object.is(signed.request.elapsed,-0),true)
assert.equal(runtime.flightPlan(raw,signed.request_json).identity,signed.identity)
assert.notEqual(runtime.flightPlan(raw,'{"chart":"basin_path","elapsed":0.0}').identity,signed.identity)
const open=Array.from({length:8},()=>runtime.flightScene(raw))
assert.throws(()=>runtime.flightScene(raw),error("E_FLIGHT_HANDLE"))
open.pop().destroy()
const last=runtime.flightScene(raw)
runtime.destroy()
assert.throws(()=>last.sample(0),error("E_FLIGHT_HANDLE"))
assert.throws(()=>runtime.flightScene(raw),error("E_FLIGHT_HANDLE"))
console.log("Typed flight tables, f64 telemetry and bounded handle checks passed"+(native?" with native request parity":""))
