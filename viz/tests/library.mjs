// Browser-worker parity. No WebGPU adapter, DOM, network or native process
// participates in compiling the edited program inside this worker.
import {buildStandalone} from "./build.mjs"
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import {createServer} from "node:http"
import {fileURLToPath} from "node:url"
import {launchChrome} from "./chrome.mjs"

const root=fileURLToPath(new URL("../../",import.meta.url))
process.chdir(root)
buildStandalone()
const src=readFileSync("viz/examples/normalize.viz","utf8")
const native=(...args)=>process.env.VIZ_BIN?execFileSync(process.env.VIZ_BIN,args,{encoding:"utf8"}):
  execFileSync("cargo",["run","--quiet","--locked","--offline","--",...args],{encoding:"utf8"})
const bytes=path=>createHash("sha256").update(readFileSync(path)).digest("hex")
native("gpu","viz/examples/normalize.viz","terrain","target/viz/native.wasm")
native("wasm","viz/examples/normalize.viz","normalize","target/viz/scalar.wasm")
const shader=native("wgsl","viz/examples/normalize.viz","terrain")
const files={
 "/":["text/html","<!doctype html><title>Offline compiler test</title>"],
 "/engine.js":["text/javascript",readFileSync("target/viz/engine.js")],
 "/viz.wasm":["application/wasm",readFileSync("target/viz/viz.wasm")],
 "/worker.js":["text/javascript",`
   import {createCompiler} from "./engine.js"
   const compiler=await createCompiler()
   const digest=async bytes=>Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256",bytes)),v=>v.toString(16).padStart(2,"0")).join("")
   postMessage("ready")
   onmessage=async({data:source})=>{
    try{
      const info=compiler.check(source)
      const scalar=compiler.compile(source,"normalize")
      const gpu=compiler.compile(source,"terrain")
      const graph=compiler.graph(source,"terrain")
      const value=new WebAssembly.Instance(scalar.module).exports.normalize(37.5,100)
      const edited=compiler.compile(source.replace("100.0","50.0"),"terrain")
      const warm=compiler.compile(source,"terrain")
      let code
      try{compiler.check(source.replace("normalize(z","normalize(true"))}catch(e){code=e.code}
      const once=compiler.check(source).cache_hit
      const linkNames=compiler.library().definitions.filter(d=>d.module==="links").map(d=>d.name).sort()
      const diskSource="use std::links::linked_unit_disk_q10;"
      const diskBoundary=compiler.evaluate(diskSource,"linked_unit_disk_q10","[-1024,0]").result
      const diskCorner=compiler.evaluate(diskSource,"linked_unit_disk_q10","[1024,1024]").result
      const stats={value,proof:gpu.proof_required,root:graph.root,checker:info.checker,code,once,
        bindings:WebAssembly.Module.imports(gpu.module),k:gpu.abi.kernel,edited:edited.abi.kernel,
        shader:gpu.wgsl,scalar:await digest(scalar.bytes),gpu:await digest(gpu.bytes),
        cached:warm.cache,canonical:info.canonical,definitions:Object.keys(info.definitions),
        bytes:compiler.memoryBytes(),identity:info.definitions.terrain.id,linkNames,diskBoundary,diskCorner}
      compiler.destroy()
      postMessage(stats)
    }catch(e){postMessage({error:String(e.stack||e)})}
   }`]
}
const requests=[]
const server=createServer((req,res)=>{
  if(!files[req.url])return res.writeHead(404).end()
  requests.push(req.url)
  const [type,body]=files[req.url]
  res.writeHead(200,{"Content-Type":type}).end(body)
})
await new Promise(r=>server.listen(0,"127.0.0.1",r))
const browser=await launchChrome()
try{
  const page=await browser.newPage()
  await page.goto("http://127.0.0.1:"+server.address().port)
  await page.evaluate(()=>new Promise((resolve,reject)=>{
    window.c=new Worker("./worker.js",{type:"module"})
    c.onmessage=e=>e.data==="ready"?resolve():reject(new Error("missing compiler"))
    c.onerror=e=>reject(new Error(e.message))
  }))
  await page.context().setOffline(true)
  const result=await page.evaluate(source=>new Promise((resolve,reject)=>{
    c.onmessage=e=>resolve(e.data)
    c.onerror=e=>reject(new Error(e.message))
    c.postMessage(source)
  }),src)
  assert.ifError(result.error)
  assert.equal(result.scalar,bytes("target/viz/scalar.wasm"))
  assert.equal(result.gpu,bytes("target/viz/native.wasm"))
  assert.equal(result.shader,shader)
  assert.equal(result.value,0.375)
  assert.equal(result.root,result.identity)
  assert.deepEqual(result.linkNames,["linked_bin","linked_decile_rank","linked_density_gain","linked_selected","linked_unit_disk_q10","linked_unit_fraction"])
  assert.equal(result.diskBoundary,"true")
  assert.equal(result.diskCorner,"false")
  assert.ok(result.code?.startsWith("E_"))
  assert.notEqual(result.k,result.edited)
  assert.deepEqual(result.cached,{module:true,program:true})
  assert.deepEqual(result.definitions,["normalize","terrain"])
  assert.deepEqual(result.bindings,[{module:"viz-lang:webgpu@1",name:"submit",kind:"function"}])
  assert.deepEqual(requests.sort(),Object.keys(files).sort())
  console.log("Offline browser worker matched native Wasm, GPU Wasm and WGSL byte for byte. Scalar output",result.value,"· invalid edit",result.code)
}finally{await browser.close();await new Promise(r=>server.close(r))}
