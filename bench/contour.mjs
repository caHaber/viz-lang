// Paired contour transport benchmark on one Chromium renderer and one Wasm build.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFile} from "node:fs/promises"
import {createServer} from "node:http"
import {once} from "node:events"
import {cpus,release} from "node:os"
import {spawnSync} from "node:child_process"
import {launchChrome} from "../viz/tests/chrome.mjs"

const [wasmPath,enginePath,...extra]=process.argv.slice(2)
assert.equal(extra.length,0,"Usage: node bench/contour.mjs [BUILD.wasm [ENGINE.js]]")
const [wasm,engine]=await Promise.all([
  readFile(wasmPath??new URL("../target/viz/viz.wasm",import.meta.url)),
  readFile(enginePath??new URL("../target/viz/engine.js",import.meta.url)),
])
const sha256=bytes=>createHash("sha256").update(bytes).digest("hex")
const wasmSha256=sha256(wasm)
const warmups=3
const pairs=31

async function thermal(){
  const zone="/sys/class/thermal/thermal_zone0"
  try{
    const [raw,type]=await Promise.all([readFile(zone+"/temp","utf8"),readFile(zone+"/type","utf8")])
    const millidegrees=Number(raw.trim())
    if(!Number.isFinite(millidegrees))return null
    const throttle=spawnSync("vcgencmd",["get_throttled"],{encoding:"utf8"})
    return {zone:type.trim(),celsius:millidegrees/1000,
      raspberryPiThrottle:throttle.status===0?throttle.stdout.trim():null}
  }catch{return null}
}

const assets=new Map([
  ["/",["text/html; charset=utf-8",Buffer.from("<!doctype html><meta charset=utf-8><title>Contour benchmark</title>")]],
  ["/engine.js",["text/javascript; charset=utf-8",engine]],
  ["/viz.wasm",["application/wasm",wasm]],
])
const server=createServer((req,res)=>{
  const asset=assets.get(req.url)
  if(!asset){res.writeHead(req.url==="/favicon.ico"?204:404).end();return}
  const [mime,bytes]=asset
  res.writeHead(200,{"Content-Type":mime,"Content-Length":bytes.length,"Cache-Control":"no-store"})
  res.end(bytes)
})
let browser
try{
  server.listen(0,"127.0.0.1")
  await once(server,"listening")
  browser=await launchChrome()
  const page=await browser.newPage({viewport:{width:800,height:600}})
  const errors=[]
  page.on("pageerror",error=>errors.push(error.message))
  await page.goto("http://127.0.0.1:"+server.address().port)
  const startThermal=await thermal()
  const results=await page.evaluate(async({expectedWasmSha,warmups,pairs})=>{
    const require=(condition,message)=>{if(!condition)throw Error(message)}
    const digest=async bytes=>Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",bytes)),
      byte=>byte.toString(16).padStart(2,"0")).join("")
    const canonical=value=>{
      if(Array.isArray(value))return value.map(canonical)
      if(value!==null&&typeof value==="object")
        return Object.fromEntries(Object.keys(value).sort().map(key=>[key,canonical(value[key])]))
      return value
    }
    const pct=(sorted,p)=>sorted[Math.ceil(sorted.length*p)-1]
    const round=ms=>Number(ms.toFixed(4))
    const summarize=raw=>{
      const sorted=raw.slice().sort((a,b)=>a-b)
      return {p50_ms:round(pct(sorted,0.5)),p95_ms:round(pct(sorted,0.95)),raw_ms:raw.map(round)}
    }
    const words=(values,width)=>{
      const bytes=new DataView(new ArrayBuffer(values.length*width))
      values.forEach((value,i)=>{
        if(width===4)bytes.setFloat32(i*width,value,true)
        else bytes.setFloat64(i*width,value,true)
      })
      return bytes
    }
    const wasmResponse=await fetch("/viz.wasm")
    require(wasmResponse.ok,"Wasm binary request failed")
    const wasmBytes=await wasmResponse.arrayBuffer()
    require(await digest(wasmBytes)===expectedWasmSha,"Browser received a different Wasm build")
    const module=await WebAssembly.compile(wasmBytes)
    const {createRuntime}=await import("/engine.js")
    const n=128
    const spec={dimensions:[n,n],origin:[-32,12.5],spacing:[0.25,1.5],spatial_units:"km",
      value_units:"K anomaly",level:100.125}
    const fields=[
      {name:"affine",spec,values:Float32Array.from({length:n*n},(_,i)=>i%n+1.75*Math.floor(i/n)),
        segments:158,ambiguous:0},
      {name:"saddles",spec:{...spec,level:0},
        values:Float32Array.from({length:n*n},(_,i)=>[5,-2,-3,1][i%n%2+2*(Math.floor(i/n)%2)]),
        segments:32258,ambiguous:16129},
    ]
    const runtimeOptions=[{compute:"wasm"},{compute:"wasm",contourFormat:"json"}]
    const lanes=["packed","json"]
    const runtimes=[]
    const instances=[]
    const wasmInstantiate=WebAssembly.instantiate
    const decoder=new TextDecoder()
    try{
      // Exports are immutable. Present a shallow export facade to engine.js
      // to capture transport evidence only during untimed parity calls.
      WebAssembly.instantiate=async(...args)=>{
        const instance=await wasmInstantiate(...args)
        const api=instance.exports
        const trace={memory:api.memory,enabled:false,calls:[]}
        const exports={...api,reserve(bytes){
          const ptr=api.reserve(bytes)
          if(trace.enabled)trace.request=[ptr,bytes]
          return ptr
        }}
        for(const entry of ["execute","execute_packed"]){
          require(typeof api[entry]==="function","Missing Wasm export "+entry)
          exports[entry]=function(){
            if(!trace.enabled)return api[entry]()
            const [requestPtr,requestBytes]=trace.request
            const op=JSON.parse(decoder.decode(new Uint8Array(api.memory.buffer,requestPtr,requestBytes))).op
            const ptr=api[entry]()
            const responseBytes=api.response_len()
            const {ok}=JSON.parse(decoder.decode(new Uint8Array(api.memory.buffer,ptr,responseBytes)))
            const records=ok?.segment_records??null
            const recordBytes=records?records[1]*4*8:0
            require(!records||(Array.isArray(records)&&records.length===2&&
              records.every(Number.isSafeInteger)&&records[0]>=0&&records[1]>=0&&
              records[0]+recordBytes<=api.memory.buffer.byteLength),"Invalid packed contour range")
            trace.calls.push({entry,op,request_bytes:requestBytes,response_json_bytes:responseBytes,
              segment_records:records,response_record_bytes:recordBytes,embedded_segments:ok?.segments?.length??null})
            return ptr
          }
        }
        instances.push(trace)
        return {exports}
      }
      try{for(const options of runtimeOptions)runtimes.push(await createRuntime(module,options))}
      finally{WebAssembly.instantiate=wasmInstantiate}
      require(instances.length===2&&instances[0].memory!==instances[1].memory,"Each lane needs independent Wasm memory")
      const results=[]
      for(const field of fields){
        const {name,spec,values,segments,ambiguous}=field
        const sourceSha=await digest(words(values,4))
        const controls=[]
        const transport=[]
        for(let lane=0;lane<runtimes.length;lane++){
          const instance=instances[lane]
          instance.calls=[]
          instance.enabled=true
          try{controls.push(await runtimes[lane].contours(spec,values))}
          finally{instance.enabled=false}
          require(instance.calls.length===1,name+": expected one raw contour response per call")
          const [call]=instance.calls
          require(call.op==="contours",name+": wrong raw operation")
          require(lane===0?call.entry==="execute_packed"&&call.segment_records?.[1]===segments&&call.embedded_segments===null:
            call.entry==="execute"&&call.segment_records===null&&call.embedded_segments===segments,
            name+": lane did not use the requested return transport")
          transport.push(call)
        }
        require(transport[0].response_json_bytes+transport[0].response_record_bytes<transport[1].response_json_bytes,
          name+": packed transport did not reduce return bytes")
        const [{segments:packedSegments,...packed},{segments:jsonSegments,...json}]=controls
        require(packedSegments.length===segments&&jsonSegments.length===segments&&
          packed.stats.segments===segments&&packed.stats.ambiguous_cells===ambiguous,
          name+": wrong fixture counts")
        require(packed.sample_sha256===sourceSha&&json.sample_sha256===sourceSha&&
          packed.input_bytes===values.byteLength&&packed.automatic_readback_bytes===0,
          name+": source bytes or CPU placement differ")
        require(JSON.stringify(canonical(packed))===JSON.stringify(canonical(json)),
          name+": receipt metadata differs")
        for(let i=0;i<segments;i++){
          require(packedSegments[i].length===4&&jsonSegments[i].length===4,name+": invalid segment width")
          for(let j=0;j<4;j++)require(Object.is(packedSegments[i][j],jsonSegments[i][j]),
            name+": segment words differ at "+i+","+j)
        }
        const segmentSha=await digest(words(packedSegments.flat(),8))
        const raw=[[],[]]
        for(let i=0;i<warmups+pairs;i++){
          for(const lane of [i%2,1-i%2]){
            const start=performance.now()
            const receipt=await runtimes[lane].contours(spec,values)
            const elapsed=performance.now()-start
            require(receipt.identity===packed.identity&&receipt.segments.length===segments,
              name+": measured receipt drifted")
            if(i>=warmups)raw[lane].push(elapsed)
          }
        }
        const pairedDelta=raw[0].map((ms,index)=>ms-raw[1][index]).sort((a,b)=>a-b)
        results.push({name,spec,samples:values.length,segments,ambiguous_cells:ambiguous,
          source_bytes:values.byteLength,sample_sha256:sourceSha,segment_f64le_sha256:segmentSha,
          identity:packed.identity,checker:packed.checker,helpers:packed.helpers,
          observed_transport:Object.fromEntries(lanes.map((name,index)=>[name,transport[index]])),
          wasm_linear_memory_bytes:Object.fromEntries(lanes.map((name,index)=>[name,instances[index].memory.buffer.byteLength])),
          timings:Object.fromEntries(lanes.map((name,index)=>[name,summarize(raw[index])])),
          paired_median_packed_minus_json_ms:round(pct(pairedDelta,0.5))})
      }
      return results
    }finally{for(const runtime of runtimes)runtime.destroy()}
  },{expectedWasmSha:wasmSha256,warmups,pairs})
  const endThermal=await thermal()
  assert.deepEqual(errors,[])
  console.log(JSON.stringify({
    profile:"browser-contour-transport@1",browser:browser.version(),node:process.version,
    os_release:release(),architecture:process.arch,cpu:cpus()[0]?.model,warmups,pairs,
    wasm_sha256:wasmSha256,engine_sha256:sha256(engine),
    thermal:{before:startThermal,after:endThermal},results,
  },null,2))
}finally{
  try{await browser?.close()}finally{server.close()}
}
