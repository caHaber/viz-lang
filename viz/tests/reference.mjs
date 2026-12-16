// Explicit scalar reference computation remains available independently
// of the browser renderer and preserves the checked resident requirement.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"
import {denseInput} from "../web/dense.js"

const input=process.env.VIZ_REFERENCE_WASM??new URL("../../target/viz/viz.wasm",import.meta.url)
const runtime=await createRuntime(readFileSync(input),{compute:"wasm"})
const examples=["scatter","surface","interference","braid","spiral"]
try{
  for(const name of examples){
    const definition=runtime.compiler.closure("use std::charts::"+name+";",name)
    const grid=name==="surface"||name==="interference"
    const count=grid?1089:2048
    const {values,columns}=denseInput(name,65536)
    const gridIndex=i=>Math.round(i/32*255)
    const rows=Array.from({length:count},(_,i)=>{
      const slot=grid?gridIndex(Math.floor(i/33))*256+gridIndex(i%33):i
      return Array.from(values.subarray(slot*columns.length,(slot+1)*columns.length))
    })
    assert.ok(rows.every(row=>row.length===columns.length&&row.every(Number.isFinite)))
    const result=runtime.referenceSample(definition.source,name,rows)
    assert.equal(result.id,definition.id)
    assert.equal(result.precision,"f64")
    assert.equal(result.device_plan_executed,false)
    assert.equal(result.rows,count)
    assert.equal(result.purpose,"reference_inspection")
    assert.equal(result.chart.resident,undefined)
    if(name==="braid"||name==="spiral"){
      assert.deepEqual(result.links.projection,["x","y"])
      assert.equal(result.links.bin,"linked_bin")
      assert.equal(result.links.selection,"linked_selected")
    }
    await assert.rejects(()=>runtime.prepare(definition.source,name,rows,[],{resident:false}),/GPU/)
  }
}finally{runtime.destroy()}
console.log("Explicit checked Wasm reference samples preserve the resident requirement")
