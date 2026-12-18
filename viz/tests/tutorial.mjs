// The tutorial promises that every program and command it shows runs as
// printed. Check each program with the compiler published beside the site and,
// with VIZ_BIN set, run each command with that executable in a scratch folder.
import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {existsSync,mkdtempSync,readFileSync,readdirSync,rmSync,writeFileSync} from "node:fs"
import {tmpdir} from "node:os"
import {join,resolve} from "node:path"
import {commandLine,manifest,tutorialFile} from "../site/render.mjs"

const site=new URL("../site/",import.meta.url)
const docs=new URL("../../docs/",import.meta.url)
const {createRuntime}=await import(new URL("engine.js",docs))
const wasm=readFileSync(new URL("viz.wasm",docs))
const runtime=await createRuntime(wasm,{compute:"wasm"})
const compiler=runtime.compiler
const files=readdirSync(new URL("tutorial/",site)).filter(name=>/\.(viz|json)$/.test(name)&&name!=="tutorial.json")

// Every placeholder on a page names a manifest entry, and every entry is shown.
const used=new Set()
for(const page of ["index","tutorial"]){
  const template=readFileSync(new URL(`pages/${page}.html`,site),"utf8")
  for(const [,name] of template.matchAll(/<!--FILE ([a-z0-9_.-]+)-->/g)){
    assert.ok(files.includes(name),page+" shows a missing file "+name)
    used.add(name)
  }
  for(const [,id] of template.matchAll(/<!--RUN ([a-z0-9-]+)-->/g)){
    assert.ok(manifest.commands[id],page+" shows a missing command "+id)
    used.add("run:"+id)
  }
}
for(const id of Object.keys(manifest.commands))assert.ok(used.has("run:"+id),"command "+id+" is not shown")
for(const name of files)assert.ok(used.has(name)||Object.values(manifest.commands).some(c=>c.args.includes(name)),name+" is unused")
assert.equal(new Set(manifest.playground.map(p=>p.id)).size,manifest.playground.length,"playground ids are unique")

// The bundled compiler accepts every program and reproduces each scalar result.
// Each expected result is worked out from the program's source and arguments.
const playgroundResults={first:"2.5",halves:"8",gauge:"2.5",library:"0.5",normalize:"0.375"}
let checks=0
for(const program of manifest.playground){
  const source=tutorialFile(program.file)
  const report=compiler.check(source)
  assert.ok(report.definitions[program.select],program.file+" defines "+program.select)
  if(program.args)assert.equal(compiler.evaluate(source,program.select,program.args).result,
    playgroundResults[program.id],program.id)
  checks++
}
for(const [id,command] of Object.entries(manifest.commands)){
  const [verb,file,name,argument]=command.args
  const source=tutorialFile(file)
  const expected=command.stdout??command.contains?.join("\n")
  if(verb==="check"){
    // A cached check lists nothing as checked, while the command in a fresh
    // folder checks every definition, so each check starts a new compiler.
    const report=(await createRuntime(wasm,{compute:"wasm"})).compiler.check(source)
    assert.equal(report.cache_hit,false,id)
    assert.ok(expected.includes('"checked":'+JSON.stringify(report.checked)),id+" lists "+report.checked)
    for(const [law,{cases}] of Object.entries(report.laws??{}))
      assert.ok(expected.includes(`"${law}":{"cases":${cases}`),id+" law "+law)
  }else if(verb==="run"&&command.exit){
    assert.throws(()=>compiler.evaluate(source,name,argument),error=>
      command.stderr.some(text=>text.includes('"code":"'+error.code+'"')&&text.includes(error.message)),id)
  }else if(verb==="run"){
    assert.equal(compiler.evaluate(source,name,argument).result,command.stdout,id)
  }else if(verb==="wasm"){
    const {bytes}=compiler.compile(source,name,"wasm")
    assert.ok(expected.includes('"bytes":'+bytes.length),id+" reports "+bytes.length+" bytes")
  }else if(verb==="wgsl"){
    assert.ok(compiler.compile(source,name,"webgpu").wgsl.startsWith(command.contains[0]),id)
  }else continue
  checks++
}
for(const [file,{chart,data,series}] of Object.entries(manifest.charts)){
  const prepared=await runtime.prepare(tutorialFile(file),chart,JSON.parse(tutorialFile(data)))
  // A null point is a break in the series, as viz plot counts it omitted.
  assert.deepEqual(Object.fromEntries(prepared.series.map(s=>[s.name,s.points.filter(Boolean).length])),series,file)
  checks++
}

let commands=0
if(process.env.VIZ_BIN){
  // Commands run inside the scratch folder, so a relative executable path
  // must be resolved against the caller's folder first.
  const executable=resolve(process.env.VIZ_BIN)
  const scratch=mkdtempSync(join(tmpdir(),"viz-tutorial-"))
  try{
    for(const name of files)writeFileSync(join(scratch,name),tutorialFile(name))
    for(const [id,command] of Object.entries(manifest.commands)){
      const result=spawnSync(executable,command.args,{cwd:scratch,encoding:"utf8"})
      const detail=commandLine(command)+"\n"+result.stdout+result.stderr
      assert.equal(result.status,command.exit??0,detail)
      if(command.stdout!==undefined)assert.equal(result.stdout.trim(),command.stdout,detail)
      for(const part of command.contains??[])assert.ok(result.stdout.includes(part),detail)
      for(const part of command.stderr??[])assert.ok(result.stderr.includes(part),detail)
      if(command.writes)assert.ok(existsSync(join(scratch,command.writes)),id+" writes "+command.writes)
      commands++
    }
  }finally{rmSync(scratch,{recursive:true,force:true})}
}
console.log(`Tutorial checks passed: ${checks} with the bundled compiler`+
  (process.env.VIZ_BIN?`, ${commands} commands with ${process.env.VIZ_BIN}`:"; set VIZ_BIN to run each command"))
