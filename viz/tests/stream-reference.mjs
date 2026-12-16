// Independent numeric reference for the streamed ridge. This test does not mount a view.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {createRuntime} from "../web/engine.js"

const stage=resolve(process.env.VIZ_STREAM_REFERENCE_DIR??"target/viz")
const fixture=readFileSync(new URL("../../arrow/fixtures/normalized.arrows",import.meta.url))
const rows=JSON.parse(readFileSync(new URL("../examples/normalized.json",import.meta.url),"utf8"))
const runtime=await createRuntime(readFileSync(resolve(stage,"viz.wasm")),{compute:"wasm"})
const footprint={shape:"box",east:50,north:50,width:100,height:100,min_cm:35,max_cm:110}
try{
  const receipt=await runtime.inspectArrow(fixture,{sha256:true})
  assert.equal(receipt.rows,2401)
  for(const axis of [0,1]){
    for(const ordinal of [101,1200,2400]){
      for(const options of [footprint,{...footprint,min_cm:60},{...footprint,shape:"ellipse"}]){
        const profile=runtime.ridgeProfile({axis,ordinal,footprint:options})
        for(const [i,source] of profile.ordinals.entries()){
          const [x,y,z]=rows[source]
          const expected=z>=options.min_cm&&z<=options.max_cm&&
            (options.shape==="box"||((x*1024/3|0)**2+(y*1024/3|0)**2<=1024**2))
          assert.equal(profile.footprint.retained[i],expected)
          const position=axis===0?x:y
          assert.equal(profile.rows[i][0],position)
          assert.ok(Math.abs(profile.rows[i][1]-z)<1e-5)
        }
      }
    }
  }
  assert.throws(()=>runtime.ridgeProfile({axis:0,ordinal:2401}),/ordinal|outside/i)
  console.log("Independent numeric Stream ridge reference passed")
}finally{runtime.destroy()}
