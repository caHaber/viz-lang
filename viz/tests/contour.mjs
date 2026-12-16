// Independent physical plane extraction across Wasm, local volume files
// and the native CLI. The decoded sample order is part of the contract.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {spawnSync} from "node:child_process"
import {readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"
import {checkVolume,volumeContourPlane,sampleVoxel} from "../web/volume-data.js"

const bin=process.argv[2]??process.env.VIZ_BIN
const wasm=readFileSync(process.argv[3]??new URL("../../target/viz/viz.wasm",import.meta.url))
const runtime=await createRuntime(wasm,{compute:"wasm"})
function native(data,request,error){
  const result=spawnSync(bin,["volume-contours",data,"-"],{encoding:"utf8",input:JSON.stringify(request),maxBuffer:8<<20})
  assert.equal(result.status===0,!error,result.stderr)
  const answer=JSON.parse(error?result.stderr:result.stdout)
  if(error)assert.equal(answer.code,error)
  return answer
}
try{
  // Reuse the packed output for two requests without awaiting the first.
  // A returned plane must never alias the next response or Wasm memory.
  const json=await createRuntime(wasm,{compute:"wasm",contourFormat:"json"})
  try{
    const base={dimensions:[128,128],origin:[-32,12.5],spacing:[.25,1.5],spatial_units:"km",value_units:"K",level:0}
    const field=Float32Array.from({length:128*128},(_,i)=>[5,-2,-3,1][(i%2)+2*((i>>7)%2)])
    const [packed,empty]=await Promise.all([runtime.contours(base,field),runtime.contours({...base,level:6},field)])
    assert.equal(packed.segments.length,32258)
    assert.ok(!("segment_records" in packed))
    assert.deepEqual(empty.segments,[])
    assert.deepEqual(packed,await json.contours(base,field))
    const copy=structuredClone(packed.segments[0])
    packed.segments[0][0]=NaN
    const later=await runtime.contours(base,field)
    assert.deepEqual(later.segments[0],copy)
    assert.equal(later.identity,packed.identity)
  }finally{json.destroy()}
  const helperIDs=Object.fromEntries(runtime.compiler.library().definitions.map(e=>["std::"+e.module+"::"+e.name,e.id]))
  const plume=runtime.thermalVolume()
  const path="viz/examples/volume/strata.json"
  const shelf=checkVolume(JSON.parse(readFileSync(path)))
  const {values:raw,range:ignored,ingestedBytes,...metadata}=shelf
  const checked=await runtime.volumeGrid(metadata,raw)
  const cases=[]
  for(const [scene,grid,gridID] of [
    ["plume",{...plume.metadata,values:plume.values},plume.plan.grid],
    ["strata",shelf,checked.plan.grid],
  ]){
    const identities=new Set()
    for(const axis of [0,1,2]){
      const index=Math.floor(grid.dimensions[axis]/2)
      const [u,v]=[0,1,2].filter(k=>k!==axis)
      const {values,range,...meta}=volumeContourPlane(grid,axis,index)
      const expected=new Float32Array(grid.dimensions[u]*grid.dimensions[v])
      const at=[0,0,0]
      at[axis]=index
      let n=0
      for(at[v]=0;at[v]<grid.dimensions[v];at[v]++)for(at[u]=0;at[u]<grid.dimensions[u];at[u]++){
        expected[n++]=sampleVoxel(grid,...at)
      }
      assert.deepEqual(values,expected)
      assert.deepEqual(meta.origin,[grid.origin[u],grid.origin[v]])
      assert.deepEqual(meta.spacing,[grid.spacing[u],grid.spacing[v]])
      const level=(Math.min(...expected)+Math.max(...expected))/2
      const request={axis,index,level,expected_grid:gridID}
      const spec={...meta,level}
      const copy=values.slice()
      const promise=runtime.contours(spec,copy)
      copy.fill(NaN)
      const plane=await promise
      assert.equal(plane.format,"viz-contours@1")
      assert.match(plane.identity,/^[a-f0-9]{64}$/)
      identities.add(plane.identity)
      const bytes=new DataView(new ArrayBuffer(expected.byteLength))
      expected.forEach((value,i)=>bytes.setFloat32(i*4,value,true))
      assert.equal(plane.sample_sha256,createHash("sha256").update(bytes).digest("hex"))
      assert.equal(plane.input_bytes,values.byteLength)
      assert.equal(plane.automatic_readback_bytes,0)
      assert.equal(plane.value_units,grid.value_units)
      assert.equal(plane.spatial_units,grid.spatial_units)
      assert.equal(plane.stats.segments,plane.segments.length)
      assert.ok(plane.segments.length>0)
      assert.equal(plane.helpers.length,2)
      for(const helper of plane.helpers)assert.equal(helper.definition_id,helperIDs[helper.name])
      for(const line of plane.segments){
        assert.equal(line.length,4)
        for(let i=0;i<4;i++){
          const k=[u,v][i%2]
          assert.ok(line[i]>=grid.extent[k][0]&&line[i]<=grid.extent[k][1])
        }
      }
      if(bin){
        const result=native(scene,request)
        assert.deepEqual(result.plane,plane)
        assert.deepEqual(result.plane_axes,[u,v])
        assert.equal(result.coordinate,grid.origin[axis]+index*grid.spacing[axis])
        assert.equal(result.grid,gridID)
        const pinned={...request,expected_identity:result.identity}
        if(scene==="strata")assert.deepEqual(native(path,pinned),result)
        native(scene,{...pinned,index:index-1},"E_STALE")
        native(scene,{...pinned,level:level+1},"E_STALE")
      }
      cases.push([scene,axis,plane.segments.length])
    }
    assert.equal(identities.size,3)
  }
  const spec={dimensions:[2,2],origin:[-10,15],spacing:[4,1],spatial_units:"cm",value_units:"g/L",level:1}
  const plane=Float32Array.of(0,4,0,4)
  const line=await runtime.contours(spec,plane)
  assert.deepEqual(line.segments[0].slice().sort((a,b)=>a-b),[-9,-9,15,16])
  assert.deepEqual((await runtime.contours(spec,Float32Array.of(1,1,1,1))).segments,[])
  for(const invalid of [new Float64Array(4),Float32Array.of(0,0),Float32Array.of(0,NaN,0,1),new Float32Array(129*128)])
    await assert.rejects(runtime.contours(spec,invalid),{code:"E_CONTOUR"})
  await assert.rejects(runtime.contours({...spec,spacing:[0,1]},plane),{code:"E_CONTOUR"})
  await assert.rejects(runtime.contours({...spec,typo:1},plane),{code:"E_REQUEST"})
  if(bin){
    native("plume",{axis:3,index:0,level:0},"E_CONTOUR")
    native("strata",{axis:0,index:20,level:5},"E_CONTOUR")
    native("strata",{axis:0,index:0,level:5,expected_grid:plume.plan.grid},"E_STALE")
  }
  checked.destroy()
  plume.destroy()
  console.log("Six checked contour planes, physical bounds, sample hashes and helpers"+(bin?" with native identity guards":"")+" passed",cases)
}finally{runtime.destroy()}
