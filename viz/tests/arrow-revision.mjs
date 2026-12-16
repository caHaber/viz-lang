import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"

const wasm=process.env.VIZ_WASM||new URL("../../target/viz/viz.wasm",import.meta.url)
const runtime=await createRuntime(readFileSync(wasm),{compute:"wasm"})
const packet=bytes=>({
  ipc:Buffer.from(bytes).toString("base64"),
  data_id:createHash("sha256").update(bytes).digest("hex"),
})
function dense(columns,values,batchRows){
  const table=runtime.table(columns,new Float32Array(values))
  try{return runtime.exportArrow(table,{batchRows})}
  finally{table.destroy()}
}
const columns=["private_x","private_y"]
const before=packet(dense(columns,[-0,7,2,8,3,9],1))
const packed=packet(dense(columns,[-0,7,2,8,3,9],2))
const after=packet(dense(columns,[0,7,2,8,3,10,4,11],2))
const malformed=packet(Buffer.from(after.ipc,"base64").subarray(0,-4))
const same=(before,after)=>runtime.compiler.reviewArrow(before,after)
try{
  const comparison=same(before,after)
  assert.equal(comparison.logical_equal,false)
  assert.equal(comparison.bytes_equal,false)
  assert.deepEqual(comparison.rows.values,{count:2,sample:[0,2]})
  assert.deepEqual(comparison.cells.values,{count:2,sample:[[0,0],[2,1]]})
  assert.deepEqual(comparison.rows.added,{count:1,sample:[3]})
  assert.doesNotMatch(JSON.stringify(comparison),/private_/)
  assert.equal(same(before,before).bytes_equal,true)
  assert.equal(same(before,packed).bytes_equal,false)
  assert.equal(same(before,packed).logical_equal,true)
  const reordered=packet(dense([...columns].reverse(),[-0,7,2,8,3,9],1))
  assert.match(same(before,reordered).unavailable,/schemas/)
  const over={...before,ipc:"A".repeat(1_398_108)}
  assert.match(same(before,over).unavailable,/limits/)
  for(const bad of [malformed,{...after,data_id:before.data_id},{...after,ipc:"!bad"}])
    assert.throws(()=>same(before,bad),{code:"E_ARROW_REVISION"})

  if(process.env.VIZ_BIN){
    const pairs=[[before,after],[before,before],[before,packed],[before,reordered],[before,over]]
    const input=pairs.map(([before,after])=>JSON.stringify({op:"review_arrow",before,after})).join("\n")+"\n"
    const native=spawnSync(process.env.VIZ_BIN,["session"],{input,encoding:"utf8"})
    assert.ifError(native.error)
    assert.equal(native.status,0,native.stderr)
    assert.deepEqual(native.stdout.trim().split("\n").map(line=>JSON.parse(line).ok),
      pairs.map(pair=>same(...pair)))
  }
  console.log("Arrow revision exact identities, ordinal changes, errors and host parity passed")
} finally {
  runtime.destroy()
}
