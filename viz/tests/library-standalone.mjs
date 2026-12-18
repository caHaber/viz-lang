// Cross-check the installed CLI against a separately built browser compiler.
// No network, solver or GPU. Only the two compiler distributions are read.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"
import {execFileSync} from "node:child_process"
import {createHash} from "node:crypto"
import {fileURLToPath} from "node:url"
import {createCompiler} from "../web/engine.js"

process.chdir(fileURLToPath(new URL("../../",import.meta.url)))
const binary=process.env.VIZ_BIN??"target/debug/viz"
const wasm=readFileSync(process.env.VIZ_WASM??"docs/viz.wasm")
const digest=bytes=>createHash("sha256").update(bytes).digest("hex")
const report=JSON.parse(execFileSync(binary,["test","--std","--details"]))
const compiler=await createCompiler(wasm)
try{
  const {definitions}=compiler.library()
  const source=definitions.map(d=>d.source).join("\n")
  const analysis=compiler.check(source)
  assert.equal(analysis.checker,report.checker)
  assert.equal(report.format,"viz-lang:std-test@1")
  assert.equal(report.definitions,definitions.length)
  assert.deepEqual(Object.keys(report.manifest).sort(),definitions.map(d=>d.name).sort())
  let scalars=0,graphs=0,launches=0
  const compare=(name,target,stamp)=>{
    const built=compiler.compile(source,name,target)
    assert.ok(WebAssembly.validate(built.bytes),name)
    assert.equal(stamp.bytes,built.bytes.length,name)
    assert.equal(stamp.sha256,digest(built.bytes),name+" "+target)
    return built
  }
  for(const {name,id,kind,targets} of definitions){
    const row=report.manifest[name]
    assert.equal(row.id,id,name)
    assert.equal(row.kind,kind,name)
    if(kind==="chart"){
      const graph=compiler.graph(source,name)
      assert.equal(row.graph.root,id,name)
      assert.equal(graph.root,id,name)
      assert.equal(row.graph.nodes,Object.keys(graph.nodes).length,name)
      graphs++
    }else{
      const scalar=compare(name,"wasm",row.wasm)
      if(name==="linked_bin"){
        const bin=new WebAssembly.Instance(scalar.module).exports.linked_bin
        for(const [x,n,value] of [[0,4,0],[.5,16,8],[1,128,127]])assert.equal(bin(x,n),value)
      }
      scalars++
    }
    if(targets.includes("webgpu")){
      const launch=compare(name,"webgpu",row.webgpu.wasm)
      assert.equal(digest(launch.wgsl),row.webgpu.wgsl_sha256,name)
      launches++
    }else if(kind==="chart"){
      assert.equal(row.webgpu.unavailable,"E_GPU_PRECISION")
      assert.throws(()=>compiler.compile(source,name,"webgpu"),{code:row.webgpu.unavailable})
    }else assert.equal(row.webgpu,undefined)
  }
  assert.throws(()=>compiler.check(source+"\npub fn invalid_std_probe() -> f64 { linked_bin(true, 8.0) }"),{code:report.rejected})
  assert.deepEqual([scalars,graphs,launches],[report.scalar_wasm,report.charts,report.webgpu_launch])
  console.log(`Installed library agrees on ${graphs} graphs, ${scalars} scalar modules, ${launches} WGSL and WebGPU modules, bin boundaries and rejected calls.`)
}finally{compiler.destroy()}
