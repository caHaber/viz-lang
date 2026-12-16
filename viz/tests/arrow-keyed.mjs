import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"

const root=new URL("../../",import.meta.url)
const runtime=await createRuntime(readFileSync(process.env.VIZ_WASM||new URL("target/viz/viz.wasm",root)),
  {compute:"wasm"})
const fixture=name=>readFileSync(new URL("arrow/fixtures/"+name+".arrows",root))
const packet=bytes=>({ipc:bytes.toString("base64"),data_id:createHash("sha256").update(bytes).digest("hex")})
const input=fixture("buoy-before"),changed=fixture("buoy-after")
const before=packet(input),after=packet(changed)

// Reorder the original nonempty batches without rematerializing their cells.
// The IPC Message flatbuffer stores bodyLength at vtable field 3.
function nextMessage(bytes,start){
  assert.equal(bytes.readInt32LE(start),-1)
  const message=start+8,body=message+bytes.readUInt32LE(start+4)
  const table=message+bytes.readUInt32LE(message)
  const vtable=table-bytes.readInt32LE(table)
  const lengthOffset=bytes.readUInt16LE(vtable)>=12?bytes.readUInt16LE(vtable+10):0
  return body+(lengthOffset?Number(bytes.readBigInt64LE(table+lengthOffset)):0)
}
const first=nextMessage(input,0),second=nextMessage(input,first),end=nextMessage(input,second)
const reverse=packet(Buffer.concat([input.subarray(0,first),input.subarray(second,end),
  input.subarray(first,second),input.subarray(end)]))

try{
  const review=(...args)=>runtime.compiler.reviewArrow(...args)
  const positional=review(before,after)
  assert.equal(positional.rows.values.count,4)
  assert.equal(Object.hasOwn(positional,"keyed_equal"),false)
  const report=review(before,after,"station")
  assert.equal(report.key_column,0)
  assert.equal(report.keyed_equal,false)
  assert.ok(report.cells.values.sample.some(cell=>JSON.stringify(cell)==="[0,0,4]"),
    "the sign change from -0 to +0 must be visible")
  assert.deepEqual(report.rows.reordered,{count:0,sample:[]})
  const exact=review(before,after,"sample_id")
  assert.deepEqual(exact.rows.added,{count:2,sample:[0,4]})
  assert.deepEqual(exact.rows.removed,{count:1,sample:[0]})
  const reordered=review(before,reverse,"station")
  assert.equal(reordered.keyed_equal,true)
  assert.equal(reordered.logical_equal,false)
  assert.deepEqual(reordered.rows.reordered,{count:4,sample:[[0,3],[1,0],[2,1],[3,2]]})
  const duplicate=Buffer.from(input)
  const offset=duplicate.indexOf("B-12")
  assert.ok(offset>=0&&duplicate.includes("H-06"))
  duplicate.write("H-06",offset)
  assert.throws(()=>review(before,packet(duplicate),"station"),{code:"E_ARROW_REVISION",message:/duplicate key/})
  assert.throws(()=>review(before,packet(fixture("signed")),"station"),{code:"E_ARROW_REVISION",message:/After input lacks/})
  const signed=packet(fixture("signed"))
  assert.throws(()=>review(signed,signed,"i64"),{code:"E_ARROW_REVISION",message:/null key/})
  assert.throws(()=>review(before,after,"temperature"),{code:"E_ARROW_REVISION",message:/signed integer or UTF-8/})
  assert.throws(()=>review(before,{...after,data_id:before.data_id},"station"),{code:"E_ARROW_REVISION",message:/SHA-256/})
  assert.throws(()=>review(before,after,""),{code:"E_ARROW_REVISION",message:/nonempty/})
  for(const key of [null,{private_key:"private_value"},1])
    assert.throws(()=>review(before,after,key),{code:"E_REQUEST",message:/key must be a string/})
  for(const output of [report,exact,reordered])
    assert.doesNotMatch(JSON.stringify(output),/station|sample_id|B-12|H-06|900719925474099[23]/)
  if(process.env.VIZ_BIN){
    const pairs=[[before,after],[before,after,"station"],[before,after,"sample_id"],[before,reverse,"station"]]
    const input=pairs.map(([before,after,key])=>JSON.stringify({op:"review_arrow",before,after,key})).join("\n")+"\n"
    const native=spawnSync(process.env.VIZ_BIN,["session"],{input,encoding:"utf8"})
    assert.ifError(native.error)
    assert.equal(native.status,0,native.stderr)
    assert.deepEqual(native.stdout.trim().split("\n").map(line=>JSON.parse(line).ok),pairs.map(pair=>review(...pair)))
  }
  console.log("Keyed Arrow review keeps exact keys, signed zero, order and ordinal-only samples")
}finally{runtime.destroy()}
