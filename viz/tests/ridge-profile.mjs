// Verify checked Wasm transects against the independently authored fixture.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import {spawnSync} from "node:child_process"
import {createRuntime} from "../web/engine.js"

const wasm=readFileSync(process.argv[2]??new URL("../../target/viz/viz.wasm",import.meta.url))
const bin=process.argv[3]??process.env.VIZ_RIDGE_PROFILE_BIN
const arrow=readFileSync(new URL("../../arrow/fixtures/normalized.arrows",import.meta.url))
const sourceSHA=createHash("sha256").update(arrow).digest("hex")
const samples=JSON.parse(readFileSync(new URL("../examples/normalized.json",import.meta.url),"utf8"))
  .map(row=>row.map(Math.fround))
const runtime=await createRuntime(wasm,{compute:"wasm"})
const native=request=>spawnSync(bin,["ridge-profile","-"],{input:JSON.stringify(request),encoding:"utf8"})
function nativeRejects(request,code){
  const out=native(request)
  assert.notEqual(out.status,0)
  assert.equal(out.stdout,"")
  assert.equal(JSON.parse(out.stderr).code,code)
}
try{
  for(const ordinal of [0,101,511,512,2400]){
    const [east,north]=[ordinal%49,Math.floor(ordinal/49)]
    const selected=samples[ordinal]
    const cuts=[]
    for(const axis of [0,1]){
      const cut=runtime.ridgeProfile({axis,ordinal})
      assert.equal(cut.arrow_sha256,sourceSHA)
      assert.equal(cut.metadata.frame,"local-enu")
      assert.equal(cut.metadata.data_kind,"synthetic")
      assert.equal(cut.selected_row,axis===0?east:north)
      assert.deepEqual(cut.selected,{
        ordinal,east_km:selected[0],north_km:selected[1],
        elevation_cm:selected[2],elevation_m:selected[2]/100,
      })
      const expected=Array.from({length:49},(_,slot)=>axis===0?north*49+slot:slot*49+east)
      assert.deepEqual(cut.ordinals,expected)
      assert.deepEqual(cut.rows,expected.map(i=>[samples[i][axis],samples[i][2]]))
      assert.equal(cut.chart,axis===0?"ridge_east":"ridge_north")
      assert.equal(cut.definition,runtime.compiler.check(cut.source).definitions[cut.chart].id)
      assert.deepEqual(cut.units,["km","m"])
      assert.deepEqual(runtime.bind(cut.source,cut.chart,cut.rows).series[0].points,
        cut.rows.map(([x,z])=>[x,z/100,0]))
      assert.deepEqual(runtime.ridgeProfile(cut.request),cut)
      if(bin){
        const out=native(cut.request)
        assert.equal(out.status,0,out.stderr)
        assert.deepEqual(JSON.parse(out.stdout),cut)
      }
      assert.throws(()=>runtime.ridgeProfile({...cut.request,axis:1-axis}),{code:"E_STALE"})
      assert.throws(()=>runtime.ridgeProfile({...cut.request,expected_grid:"wrong"}),{code:"E_STALE"})
      cuts.push(cut)
    }
    assert.equal(cuts[0].grid,cuts[1].grid)
    assert.notEqual(cuts[0].identity,cuts[1].identity)
  }
  for(const bad of [{axis:2,ordinal:101},{axis:0,ordinal:2401}])
    assert.throws(()=>runtime.ridgeProfile(bad),{code:"E_RIDGE_PROFILE"})
  for(const bad of [{axis:0.5,ordinal:101},{axis:0,ordinal:101.5},{axis:0,ordinal:101,typo:1}])
    assert.throws(()=>runtime.ridgeProfile(bad),{code:"E_REQUEST"})
  if(bin){
    nativeRejects({axis:2,ordinal:101},"E_RIDGE_PROFILE")
    nativeRejects({axis:0,ordinal:101.5},"E_JSON")
    nativeRejects({...runtime.ridgeProfile({axis:0,ordinal:101}).request,axis:1},"E_STALE")
    nativeRejects({axis:0,ordinal:101,expected_identity:"x".repeat(16*1024)},"E_RIDGE_PROFILE")
  }
}finally{runtime.destroy()}
console.log("Checked ridge axes, Arrow identity, guards and CPU transects agree")
