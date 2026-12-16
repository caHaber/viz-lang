// Compare two local Wasm builds on an identical checked profile workload.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import {performance} from "node:perf_hooks"
import {createRuntime} from "../viz/web/engine.js"

const [before,after,count="24"]=process.argv.slice(2)
if(!before||!after||!/^\d+$/.test(count)||Number(count)<6||Number(count)>300){
  throw new Error("Usage: node bench/volume-profile.mjs BEFORE.wasm AFTER.wasm [6..300 warm requests per scene and build]")
}
const runs=Number(count)
const workloads={
  plume:[{axis:0,voxel:[4,8,16]},{axis:2,voxel:[12,46,3]},{axis:1,voxel:[34,23,54]}],
  strata:[{axis:1,voxel:[1,5,8]},{axis:0,voxel:[12,3,9]},{axis:2,voxel:[5,12,10]}],
}
const digest=value=>createHash("sha256").update(value).digest("hex")
const summarize=samples=>{
  const sorted=[...samples].sort((a,b)=>a-b)
  const percentile=p=>sorted[Math.ceil(p*sorted.length)-1]
  return {count:samples.length,p50_ms:percentile(.5),p95_ms:percentile(.95),ms:samples}
}
const builds=[["before",readFileSync(before)],["after",readFileSync(after)]]
const open=bytes=>createRuntime(bytes,{compute:"wasm"})
const invoke=(runtime,scene,request)=>{
  const start=performance.now()
  const value=runtime.volumeProfile(scene,request.axis,request.voxel)
  return {value,ms:performance.now()-start}
}
const reports={}
for(const [scene,requests] of Object.entries(workloads)){
  const runtimes=[]
  const lanes=Object.fromEntries(builds.map(([label,bytes])=>[
    label,{wasm_sha256:digest(bytes),cold:[],warm:[]},
  ]))
  try{
    for(let rep=0;rep<4;rep++){
      const order=rep%2?[...builds].reverse():builds
      const round={}
      for(const [label,bytes] of order){
        const runtime=await open(bytes)
        try{
          const sample=invoke(runtime,scene,requests[0])
          lanes[label].cold.push(sample.ms)
          round[label]=sample.value
        }finally{runtime.destroy()}
      }
      assert.deepEqual(round.before,round.after)
    }
    for(const [label,bytes] of builds){
      const runtime=await open(bytes)
      runtimes.push([label,runtime])
      for(const request of requests) invoke(runtime,scene,request)
    }
    const identities=new Set()
    for(let index=0;index<runs;index++){
      const request=requests[index%requests.length]
      const order=index%2?[...runtimes].reverse():runtimes
      const round={}
      for(const [label,runtime] of order){
        const sample=invoke(runtime,scene,request)
        lanes[label].warm.push(sample.ms)
        round[label]=sample.value
      }
      assert.deepEqual(round.before,round.after)
      identities.add(round.after.identity)
    }
    assert.equal(identities.size,requests.length)
  }finally{
    for(const [,runtime] of runtimes) runtime.destroy()
  }
  reports[scene]=Object.fromEntries(Object.entries(lanes).map(([label,lane])=>[label,{
    wasm_sha256:lane.wasm_sha256,cold:summarize(lane.cold),warm:summarize(lane.warm),
  }]))
}
console.log(JSON.stringify({
  node:process.version,platform:process.platform,arch:process.arch,
  workload:workloads,scope:"CPU Wasm profile request with JSON result",
  parity:"identical complete results on every paired request",reports,
},null,2))
