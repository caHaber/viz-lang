// Time a tool invocation separately from a persistent, DOM-free Wasm compiler.
// Run after cargo build --release --bin viz and node viz/build.mjs.
// node bench/headless.mjs [samples] [--out=PATH]
import {createCompiler} from "../viz/web/engine.js"
import {finishMachine,hostDescription,requireQuiet,sampleMachine} from "./machine.mjs"
import {execFileSync} from "node:child_process"
import {createHash} from "node:crypto"
import {mkdirSync,mkdtempSync,readFileSync,writeFileSync,rmSync} from "node:fs"
import {dirname,resolve} from "node:path"
import {fileURLToPath} from "node:url"
import {parseArgs} from "node:util"
import assert from "node:assert/strict"
process.chdir(fileURLToPath(new URL("../",import.meta.url)))
const {values:options,positionals}=parseArgs({allowPositionals:true,options:{
  out:{type:"string",default:"target/bench/headless.json"},
}})
const target=resolve(process.env.CARGO_TARGET_DIR||"target")
const viz=resolve(target,"release/viz")
const n=Number(positionals[0]||31)
if(!Number.isInteger(n)||n<1||n>2000)throw Error("Choose 1 through 2000 samples")
const machine=await requireQuiet("Headless benchmark")
mkdirSync("target/bench",{recursive:true})
const dir=mkdtempSync("target/bench/headless-")
const db=dir+"/library.sqlite"
const cli=(...args)=>execFileSync(viz,["--db",db,...args],{encoding:"utf8"})
const metrics={}
// The CLI proves library laws with Z3 when VIZ_Z3 or z3 on PATH names one.
function solverVersion(){
  try{return execFileSync(process.env.VIZ_Z3||"z3",["--version"],{encoding:"utf8"}).trim()}catch{return null}
}
function measure(name,count,fn){
  sampleMachine(machine)
  for(let i=0;i<3;i++)fn(-1-i)
  const samples=[]
  for(let i=0;i<count;i++){
    const start=performance.now()
    fn(i)
    samples.push(performance.now()-start)
  }
  const sorted=samples.toSorted((a,b)=>a-b)
  const pct=p=>+sorted[Math.ceil(count*p)-1].toFixed(4)
  metrics[name]={raw_ms:samples,median_ms:pct(.5),p95_ms:pct(.95),n:count}
}
try{
 const init=JSON.parse(cli("init","--std"))
 const source=cli("export")
 const chart="use std::charts::braid;"
 const item=JSON.parse(cli("show","scatter"))
 const edit=item.fields.find(f=>f.id==="marks/0/y")
 const fields=[{id:edit.id,hash:edit.hash,value:"y * 1.25"}]
 const patch=dir+"/one-field.json"
 writeFileSync(patch,JSON.stringify({base:1,fields:{scatter:fields}}))
 writeFileSync(dir+"/library.viz",source)
 writeFileSync(dir+"/braid.viz",chart)
 measure("cli.check.terrain",n,()=>cli("check","viz/examples/terrain.viz"))
 measure("cli.check.braid",n,()=>cli("check",dir+"/braid.viz"))
 measure("cli.check.library_with_solver",n,()=>cli("check",dir+"/library.viz"))
 measure("cli.sqlite.preview_field",n,()=>cli("preview",patch))
 const compiler=await createCompiler(readFileSync("target/viz/viz.wasm"))
 const lib=compiler.check(source)
 assert.equal(Object.keys(lib.definitions).length,init.edited.length)
 const itemBraid=JSON.parse(cli("show","braid"))
 const terrain=readFileSync("viz/examples/terrain.viz","utf8")
 const repeat=n*10
 measure("wasm.warm.terrain",repeat,()=>compiler.check(terrain))
 measure("wasm.warm.library",repeat,()=>compiler.check(source))
 measure("wasm.warm.braid",repeat,()=>compiler.check(chart))
 const braidTitle=/title\s+"([^"]*)"/
 assert.match(itemBraid.linked_source,braidTitle,"braid fixture must include a title")
 const originalTitle=itemBraid.linked_source.match(braidTitle)[1]
 measure("wasm.edited.braid",n,i=>{
   const edited=itemBraid.linked_source.replace(braidTitle,`title "${originalTitle} ${i}"`)
   assert.notEqual(edited,itemBraid.linked_source,"title-edit sample must change source")
   assert.match(edited,/chart\s+braid\s*\(/,"edited sample must retain braid program")
   compiler.check(edited)
 })
 measure("wasm.warm.preview_field",repeat,()=>compiler.preview(item.source,"scatter",fields))
 assert.equal(compiler.preview(item.source,"scatter",fields).affected[0],"scatter")
 compiler.destroy()
 const sha256=path=>createHash("sha256").update(readFileSync(path)).digest("hex")
 const report={
   node:process.version,defs:init.edited.length,proofs:Object.keys(init.proofs.proved),metrics,
   schemaVersion:2,generatedAt:new Date().toISOString(),
   environment:{...hostDescription(),solver:solverVersion(),
     cliSha256:sha256(viz),wasmSha256:sha256("target/viz/viz.wasm"),
     allowBusy:process.env.VIZ_BENCH_ALLOW_BUSY==="1"},
   machine:finishMachine(machine),
 }
 mkdirSync(dirname(resolve(options.out)),{recursive:true})
 writeFileSync(options.out,JSON.stringify(report,null,2)+"\n")
 console.log(JSON.stringify(report,null,2))
}finally{rmSync(dir,{recursive:true,force:true})}
