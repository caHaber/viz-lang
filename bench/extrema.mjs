// End-to-end Wasm reference timing. Includes JSON input and chart output.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import {createRuntime} from "../viz/web/engine.js"

const [file="docs/viz.wasm",count="31"]=process.argv.slice(2)
const samples=Number(count),warmups=8
assert.ok(Number.isInteger(samples)&&samples>0&&samples<=10000)
const bytes=readFileSync(file)
const source=readFileSync(new URL("fixtures/extrema.viz",import.meta.url),"utf8")
const digest=value=>createHash("sha256").update(value).digest("hex")
const runtime=await createRuntime(bytes,{compute:"wasm"})
try{
  for(const [groups,size] of [[1024,2],[64,256]]){
    let seed=0x12345678
    const expected=Array.from({length:groups},()=>[Infinity,-Infinity])
    const rows=Array.from({length:groups*size},(_,i)=>{
      seed^=seed<<13
      seed^=seed>>>17
      seed^=seed<<5
      const value=((seed>>>10)-2097152)/128
      const group=i%groups
      const pair=expected[group]
      pair[0]=Math.min(pair[0],value)
      pair[1]=Math.max(pair[1],value)
      return [group,value]
    })
    const times=[]
    for(let i=0;i<warmups+samples;i++){
      const start=process.hrtime.bigint()
      const result=await runtime.prepare(source,"limits",rows)
      const elapsed=Number(process.hrtime.bigint()-start)
      assert.equal(result.execution.target,"Wasm")
      assert.equal(result.series.length,2)
      for(let j=0;j<2;j++){
        const points=result.series[j].points
        assert.equal(points.length,groups)
        for(let g=0;g<groups;g++)assert.equal(points[g][1],expected[g][j])
      }
      if(i>=warmups)times.push(elapsed)
    }
    // Match the compiler's JSON hash. Each dyadic result fits within
    // seven fractional digits, and serde keeps the .0 on an integral f64.
    const encoded="["+expected.map(pair=>"["+pair.map(v=>Number.isInteger(v)?v.toFixed(1):String(v)).join(",")+"]").join(",")+"]"
    console.log(JSON.stringify({schema:"viz-lang:extrema@1",lane:"wasm",groups,rows_per_group:size,
      seed:"12345678",warmups,expected_id:digest(encoded),source_id:digest(JSON.stringify(source)),
      wasm_sha256:digest(bytes),node:process.version,samples_ns:times,
      timed:"JSON encode, Wasm prepare and full chart response including decode"}))
  }
}finally{runtime.destroy()}
