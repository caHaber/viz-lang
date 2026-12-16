// Offline library feedback from a source checkout. No Cargo, browser or GPU.
import assert from "node:assert/strict"
import {readFileSync,readdirSync} from "node:fs"
import {createCompiler} from "../web/engine.js"
import {fileURLToPath} from "node:url"
import {resolve} from "node:path"

export function librarySource(compiler) {
  const {definitions}=compiler.library()
  const modules=new Set(definitions.map(d=>d.module))
  const root=new URL("../../compiler/std/",import.meta.url)
  const files=readdirSync(root).filter(name=>name.endsWith(".viz")).sort()
  assert.deepEqual(files,Array.from(modules,m=>m+".viz").sort(),"rebuild the compiler after changing the library module list")
  const ids=new Map(definitions.map(d=>[d.name,d.id]))
  assert.equal(ids.size,definitions.length)
  for(const file of files){
    const source=readFileSync(new URL(file,root),"utf8")
    const report=compiler.check(source)
    const module=file.slice(0,-4)
    for(const {name,id} of definitions.filter(d=>d.module===module))
      assert.equal(report.definitions[name]?.id,id,`${file}::${name} differs from the bundled compiler. Rebuild with npm --prefix viz run build`)
    for(const [name,d] of Object.entries(report.definitions))
      assert.equal(ids.get(name),d.id,`${file}::${name} is new or changed. Rebuild the compiler`)
  }
  return {definitions,modules,source:definitions.map(d=>d.source).join("\n")}
}

export function checkIDs(report,definitions) {
  assert.equal(Object.keys(report.definitions).length,definitions.length)
  for(const {name,id} of definitions)assert.equal(report.definitions[name]?.id,id,name)
}

export function exercise(compiler,source,definitions){
  let modules=0,charts=0
  for(const d of definitions){
    if(d.kind==="chart"){
      assert.equal(compiler.graph(source,d.name).root,d.id,d.name)
      charts++
    }else{
      const artifact=compiler.compile(source,d.name)
      assert.equal(artifact.id,d.id,d.name)
      assert.ok(WebAssembly.validate(artifact.bytes),d.name)
      modules++
    }
  }
  const bin=new WebAssembly.Instance(compiler.compile(source,"linked_bin").module).exports.linked_bin
  for(const [x,n,want] of [[0,4,0],[.5,16,8],[1,128,127]]){
    assert.equal(bin(x,n),want)
    assert.equal(Number(compiler.evaluate(source,"linked_bin",JSON.stringify([x,n])).result),want)
  }
  assert.throws(()=>compiler.check(source+"\npub fn invalid_probe() -> f64 { linked_bin(true, 8.0) }"),{code:"E_TYPE"})
  checkIDs(compiler.check(source),definitions)
  return {modules,charts}
}

if(process.argv[1]&&resolve(process.argv[1])===fileURLToPath(import.meta.url)){
  const start=performance.now()
  const wasm=process.argv[2]??new URL("../../docs/viz.wasm",import.meta.url)
  const compiler=await createCompiler(readFileSync(wasm))
  try{
    const {source,definitions,modules}=librarySource(compiler)
    const report=compiler.check(source)
    checkIDs(report,definitions)
    const checked=performance.now()
    const result=exercise(compiler,source,definitions)
    console.log(`Checked ${definitions.length} definitions in ${modules.size} modules and inspected ${result.charts} chart graphs. Validated ${result.modules} Wasm modules. Bin edges and rejected edit passed.`)
    console.log(`Library and source check ${(checked-start).toFixed(1)} ms · total ${(performance.now()-start).toFixed(1)} ms · solver and device execution excluded`)
  }finally{compiler.destroy()}
}
