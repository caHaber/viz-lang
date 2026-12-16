import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"
import {compareStudioRevision,reviewStudioData} from "../web/edit.js"

const wasm=process.env.VIZ_WASM||new URL("../../target/viz/viz.wasm",import.meta.url)
const runtime=await createRuntime(readFileSync(wasm),{compute:"wasm"})
const source='pub chart station(x:i64,y:f64){title "Exact data"; missing reject; scatter(1.0,y) as "Signal";}'
const hash=text=>createHash("sha256").update(text).digest("hex")
const snapshot=(rows,categories,revision)=> {
  const inputJson='["viz-lang-data-1",'+rows+','+JSON.stringify(categories)+']'
  return {
    inputJson,data_id:hash(inputJson),revision,name:"station",checker:"unchanged",
    id:"unchanged",rules:"unchanged",callerMetadata:true,outside:{},
  }
}
const old=snapshot('[[9007199254740993,0.0],[1,-0.0],{"x":3,"y":1.0}]',
  ['hide "]\\, original',"retained","retained"],1)
const next=snapshot('[[9007199254740992,0.0],[1,0.0],{"x":3,"y":1.0},[4,1.0]]',
  ["retained","private incoming","retained"],2)
try{
  const compare=(a,b)=>reviewStudioData(runtime.compiler,a,b)
  const review=compare(old,next)
  assert.deepEqual(review.rows,{
    before:3,after:4,changed:{count:2,sample:[0,1]},removed:{count:0,sample:[]},added:{count:1,sample:[3]},
  })
  assert.deepEqual(review.categories.keysRemoved,{count:1,sample:[0]})
  assert.deepEqual(review.categories.keysAdded,{count:1,sample:[1]})
  assert.deepEqual(review.categories.changed,{count:2,sample:[0,1]})
  const [title]=runtime.compiler.fields(source,"station").filter(field=>field.id==="presentation/title")
  const draft={target:"station",edits:[{id:title.id,hash:title.hash,value:"Keep this title"}]}
  const reviewRevision=(before,after)=>compareStudioRevision(runtime.compiler,
    {snapshot:before,source},{snapshot:after,source},draft,true)
  const frozen=JSON.stringify([old,next,draft])
  const changed=reviewRevision(old,next)
  assert.deepEqual(changed.conflicts,["The pinned dataset changed."])
  const visible=JSON.stringify(changed.details)
  assert.match(visible,/changed at shared indices/)
  assert.doesNotMatch(visible,/900719925474099[23]|private incoming|original"/)
  assert.equal(JSON.stringify([old,next,draft]),frozen)
  const same=reviewRevision(old,{...old,revision:2})
  assert.deepEqual(same.conflicts,[])
  assert.doesNotMatch(JSON.stringify(same.details),/Pinned rows/)
  assert.ok(reviewRevision(old,{...next,revision:1}).conflicts.includes("The imported revision must be newer."))
  assert.match(compare(old,{...next,data_id:old.data_id}).unavailable,/verify/)
  assert.match(reviewRevision(old,{...next,data_id:old.data_id}).conflicts[0],/fingerprint/)
  let calls=0
  const bounded=reviewStudioData({reviewData(){calls++}},old,{...next,inputJson:"東".repeat(350_000)})
  assert.match(bounded.unavailable,/limit/)
  assert.equal(calls,0,"avoid copying an oversized UTF-8 packet into Wasm")
  assert.match(compare(old,{...next,inputJson:undefined}).unavailable,/two JSON snapshots/)
  assert.match(compare(old,{...next,inputJson:"é".repeat(600_000)}).unavailable,/limit/)
  const many=(n,value)=>"["+Array(n).fill(value).join(",")+"]"
  const bulk=compare(snapshot(many(12,"[0,0.0]"),[],1),snapshot(many(12,"[1,0.0]"),[],2))
  assert.deepEqual(bulk.rows.changed,{count:12,sample:[0,1,2,3,4,5,6,7]})
  assert.match(compare(old,snapshot(many(20_001,"[0,0.0]"),[],2)).unavailable,/limit/)
  const categories=Array(2_001).fill("redacted")
  assert.match(compare(old,snapshot("[]",categories,2)).unavailable,/limit/)
  console.log("Studio data revision review passed exact values, privacy, stale guards and bounds")
}finally{
  runtime.destroy()
}
