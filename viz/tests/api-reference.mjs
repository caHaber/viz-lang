// The site's Learn and Reference pages are the project's documentation of
// record, so a change to the language, its library, the viz command or the
// JavaScript interface must update them in the same change. This check fails
// when the published pages and the code disagree:
//   - every published site page equals a fresh render of its sources;
//   - the library section lists exactly the catalog of the published viz.wasm;
//   - every closed list on the Reference page equals what the compiler
//     enumerates or names in a diagnostic (marks, missing policies,
//     statistics, types, easings, guide axes, callout anchors) or what its
//     source lists (built-ins, reserved words, chart and performance clauses);
//   - every example checks, every expression and built-in evaluates to the
//     value shown, and every diagnostic and limit example fails as shown;
//   - the JavaScript and WebAssembly tables name exactly the exports, runtime
//     methods and request operations of docs/engine.js and viz.wasm;
//   - the command tables come from the help text in src/main.rs and, with
//     VIZ_BIN set, that text is what the viz executable prints.
import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {renderExamples,renderSite} from "../site/render.mjs"
import {catalog,helpText,javascript,language,libraryModules,parseHelp,publishedWasm,wasmRequest} from "../site/reference.mjs"

const docs=new URL("../../docs/",import.meta.url)
const wasm=readFileSync(publishedWasm)
const engine=await import(new URL("engine.js",docs))
const runtime=await engine.createRuntime(wasm,{compute:"wasm"})
const compiler=runtime.compiler
const sorted=list=>[...new Set(list)].sort()
const same=(actual,expected,what)=>assert.deepEqual(sorted(actual),sorted(expected),what)
const failure=(run,what)=>{
  try{run()}catch(error){return error}
  assert.fail(what+" was accepted")
}
let checks=0
const count=(n=1)=>{checks+=n}

// Published pages are what their sources render today.
const index=JSON.parse(readFileSync(new URL("gallery.json",docs),"utf8"))
const pages={...renderSite(index),"examples.html":renderExamples(index,{pages:true}).html}
for(const [name,html] of Object.entries(pages)){
  assert.equal(readFileSync(new URL(name,docs),"utf8"),html,
    "docs/"+name+" is stale; run node viz/site-pages.mjs")
  count()
}
const reference=pages["reference.html"]

// Standard library: one entry per catalog definition, under a described module.
const {definitions}=catalog(wasm)
same(Object.keys(libraryModules),definitions.map(d=>d.module),"library.json describes each catalog module")
for(const d of definitions){
  const id=`std-${d.module}-${d.name}`.replaceAll("_","-")
  assert.ok(reference.includes(`id="${id}"`),"the reference lists "+d.import)
  assert.ok(reference.includes(d.import),"the reference shows "+d.import)
  count()
}
assert.equal(definitions.length,compiler.library().definitions.length,"the catalog from the raw protocol matches the runtime")
for(const fact of language.scales.facts)for(const [name] of fact.matchAll(/std::[a-z]+::[a-z0-9_]+/g)){
  const [,module,definition]=name.split("::")
  assert.ok(definitions.some(d=>d.module===module&&d.name===definition),"scales cite "+name)
  count()
}

// Closed lists match what the compiler enumerates.
// The kind field lists every mark of the same coordinate count.
const kinds=[
  "pub chart c(a: f64) { missing reject; histogram(a); }",
  "pub chart c(a: f64, b: f64) { missing reject; line(a, b); }",
  "pub chart c(a: f64, b: f64, z: f64) { missing reject; heatmap(a, b, z); }",
].flatMap(source=>compiler.fields(source,"c").find(f=>f.id==="presentation/kind").choices)
same(language.marks.map(m=>m.name),kinds,"marks")
for(const mark of language.marks){
  const columns=mark.channels.map((_,i)=>`c${i}: f64`).join(", ")
  const call=`${mark.name}(${mark.channels.map((_,i)=>"c"+i).join(", ")})`
  compiler.check(`pub chart c(${columns}) {\n    missing reject;\n    ${call} as "a";\n}`)
  // A second series is refused exactly for single-series marks.
  const two=`pub chart c(${columns}) {\n    missing reject;\n    ${call} as "a";\n    ${call} as "b";\n}`
  if(mark.single)assert.match(failure(()=>compiler.check(two),mark.name+" with two series").message,/too many series/)
  else compiler.check(two)
  // One channel fewer or more is refused.
  for(const n of [mark.channels.length-1,mark.channels.length+1]){
    const cols=Array.from({length:Math.max(n,1)},(_,i)=>`c${i}: f64`).join(", ")
    failure(()=>compiler.check(`pub chart c(${cols}) {\n    missing reject;\n    ${mark.name}(${Array.from({length:n},(_,i)=>"c"+i).join(", ")});\n}`),`${mark.name} with ${n} channels`)
  }
  for(const alias of mark.aliases??[]){
    const report=compiler.check(`pub chart c(${columns}) {\n    missing reject;\n    ${alias}(${mark.channels.map((_,i)=>"c"+i).join(", ")});\n}`)
    assert.match(report.canonical,new RegExp(`\\b${mark.name}\\(`),alias+" is "+mark.name)
  }
  count()
}
const listed=(source,pattern)=>{
  const message=failure(()=>compiler.check(source),source).message
  const match=message.match(pattern)
  assert.ok(match,"the diagnostic lists the choices: "+message)
  // A comma inside Result<T, E> or mark(series, index) does not separate choices.
  return match[1].split(/, (?![^<(]*[>)])| or /).map(word=>word.trim())
}
const chart=body=>`pub chart c(x: f64, y: f64) {\n    missing reject;\n${body}\n    line(x, y);\n}`
same(language.missing.map(m=>m.name),
  listed("pub chart c(x: f64, y: f64) { missing maybe; line(x, y); }",/choose (.*)$/).map(w=>w.replace(/^missing /,"")),"missing policies")
same(language.statistics.map(s=>s.name),
  listed("pub chart c(g: String, v: f64) { missing drop; data rows |> summarize(a = mode(v)); bar(group_index, a); }",/expected (.*)$/),"statistics")
same(language.types.map(t=>t.name),listed("pub fn f(x: int) -> i64 { 1 }",/expected (.*)$/),"types")
same(language.easings.map(e=>e.name),listed(chart("    interact select;\n    animate selection 100 ms bounce;"),/choose (.*) easing$/),"easings")
same(language.guideAxes,listed(chart('    rule "a" at z(1.0);'),/expected guide axis (.*)$/),"guide axes")
same(language.calloutAnchors,listed(chart('    callout "a" at point;'),/expected (.*)$/),"callout anchors")
same(language.interactions.filter(i=>i.keyword.startsWith("interact ")).map(i=>i.keyword),
  listed(chart("    interact hover;"),/expected (.*)$/),"interact clauses")
same(language.interactions.filter(i=>i.keyword.startsWith("animate ")).map(i=>i.keyword.replace("animate ","")),
  listed(chart("    animate spin 3 ms linear;"),/expected animate (.*)$/),"animations")
for(const e of language.easings){
  const [,module,name]=e.definition.split("::")
  assert.ok(definitions.some(d=>d.module===module&&d.name===name),e.definition)
}
count(8)
// The compiler has no request that lists its built-ins, reserved words or
// clause keywords, so they are read from the match arms in its source.
const compilerSource=file=>readFileSync(new URL("../../compiler/src/"+file,import.meta.url),"utf8")
const lib=compilerSource("lib.rs"),syntax=compilerSource("syntax.rs")
const body=(text,signature)=>{
  const start=text.indexOf(signature)
  assert.ok(start>=0,"the compiler source defines "+signature)
  return text.slice(start,text.indexOf("\n}\n",start))
}
const quoted=text=>[...text.matchAll(/"([A-Za-z_]+)"/g)].map(m=>m[1])
// The keys of the match that opens with this line, one level inside it.
const armKeys=(text,signature,opening)=>{
  const lines=body(text,signature).split("\n")
  const at=lines.findIndex(line=>line.trim()===opening)
  assert.ok(at>=0,signature+" matches on "+opening)
  const indent=" ".repeat(lines[at].search(/\S/)+4)
  return lines.slice(at+1).filter(line=>line.startsWith(indent+'"')).flatMap(line=>quoted(line.split("=>")[0]))
}
const builtins=quoted(body(lib,"fn builtin(name: &str)"))
same(language.builtins.map(b=>b.name),builtins,"built-ins")
same(language.reserved,[...quoted(body(syntax,"pub fn valid_name(")),...quoted(body(syntax,"fn rust_ident(")),...builtins],"reserved words")
// The chart clause table describes interaction clauses together and marks in
// the mark row; the interaction table lists each of their keywords.
same([...language.chartClauses.map(c=>c.clause).filter(c=>c!=="interaction"&&c!=="mark"),
  ...language.interactions.map(i=>i.keyword.split(" ")[0])],
  armKeys(syntax,"fn chart_body(","match kw.to_string().as_str() {"),"chart clauses")
same(language.performance.map(p=>p.clause.split(" ")[0]),
  armKeys(syntax,"fn performance_body(","match field.as_str() {"),"performance clauses")
count(4)
// Reserved words and the Rust keywords the page names cannot name a function.
for(const word of [...language.reserved,...language.rustKeywords]){
  assert.equal(failure(()=>compiler.check(`pub fn ${word}(x: i64) -> i64 { x }`),word).code,"E_PARSE",word)
  count()
}

// Examples check, and evaluated values match the page.
const type=value=>value==="true"||value==="false"?"bool":value.includes(".")?"f64":"i64"
const evaluate=(expression,expected)=>
  compiler.evaluate(`pub fn probe() -> ${type(expected)} {\n    ${expression}\n}`,"probe","[]").result
for(const b of language.builtins){assert.equal(evaluate(b.call,b.result),b.result,b.call);count()}
for(const x of language.expressions){assert.equal(evaluate(x.expression,x.result),x.result,x.expression);count()}
for(const d of language.declarations){
  // A Rust import is checked with a caller that declares its capability.
  compiler.check(d.name==="rust fn"?d.example+"\npub fn f(x: i64) -> i64 needs [Sensors] { read_offset(x) }":d.example)
  count()
}
for(const c of [...language.chartClauses,...language.interactions]){compiler.check(c.example);count()}
for(const d of language.diagnostics){
  const error=failure(()=>{
    compiler.check(d.source)
    if(d.call)compiler.evaluate(d.source,d.call,d.arguments)
  },d.code)
  assert.equal(error.code,d.code,d.source)
  count()
}
for(const limit of language.limits)for(const x of limit.rejects??[]){
  const error=failure(()=>compiler.check(x.source),limit.resource)
  assert.equal(error.code,x.code,limit.resource)
  assert.ok(error.message.includes(x.message),limit.resource+": "+error.message)
  count()
}

// JavaScript and WebAssembly: the tables name exactly what the code exports.
same(Object.keys(javascript.exports),Object.keys(engine),"engine.js exports")
same(Object.keys(javascript.runtime),Object.keys(runtime),"runtime methods")
same(Object.keys(javascript.compiler),Object.keys(runtime.compiler),"runtime.compiler methods")
same(Object.keys(javascript.std),Object.entries(runtime.std).flatMap(([group,value])=>Object.keys(value).map(name=>group+"."+name)),"runtime.std helpers")
same(Object.keys(javascript.wasmExports),WebAssembly.Module.exports(new WebAssembly.Module(wasm)).map(e=>e.name),"viz.wasm exports")
const ops=failure(()=>wasmRequest(wasm,{op:"no_such_operation"}),"an unknown operation").message
same(Object.keys(javascript.ops),[...ops.matchAll(/`([a-z0-9_]+)`/g)].map(m=>m[1]).filter(op=>op!=="no_such_operation"),"request operations")
const options=readFileSync(new URL("engine.js",docs),"utf8").match(/export async function createRuntime[\s\S]*?\n}\n/)[0]
// createRuntime reads its own options in statements at its top level; nested
// helpers take an options argument of their own, indented further.
same(Object.keys(javascript.createRuntimeOptions),
  options.split("\n").filter(line=>/^  \S/.test(line)).flatMap(line=>[...line.matchAll(/options\.([A-Za-z]+)/g)].map(m=>m[1])),
  "createRuntime options")
for(const section of ["exports","runtime","compiler","std","wasmExports"])
  for(const [name,entry] of Object.entries(javascript[section])){
    assert.ok(["core","study","internal"].includes(entry.status),name+" has a status")
    assert.ok(entry.summary,name+" has a summary")
    for(const op of entry.ops??[])assert.ok(javascript.ops[op],name+" sends a real operation "+op)
  }
// A sender may carry a note, such as the handle method that sends the request.
for(const [op,entry] of Object.entries(javascript.ops))for(const sender of entry.sentBy??[]){
  const [,group,name]=sender.match(/\b(runtime|compiler|std)\.([A-Za-z]+(?:\.[A-Za-z]+)?)/)??[]
  assert.ok(javascript[group]?.[name],op+" is sent by "+sender)
}
count(7)

// The viz command: every help entry is on the page, and the help is what the
// executable prints.
const help=parseHelp()
const commands=help.groups.flat()
assert.ok(commands.length>40,"the help lists the commands")
for(const command of commands){
  const shown=("viz "+command.usage).replaceAll("&","&amp;").replaceAll("<","&lt;").replaceAll(">","&gt;").replaceAll('"',"&quot;")
  assert.ok(reference.includes(`<code>${shown}</code>`),"the reference shows viz "+command.usage)
  assert.ok(command.description,command.usage+" has a description")
  count()
}
if(process.env.VIZ_BIN){
  const result=spawnSync(resolve(process.env.VIZ_BIN),["--help"],{encoding:"utf8"})
  assert.equal(result.status,0)
  assert.equal(result.stdout.trimEnd(),helpText().trimEnd(),"viz --help prints the HELP text")
  count()
}
runtime.destroy()
console.log(`Reference checks passed: ${checks}`+(process.env.VIZ_BIN?` including viz --help from ${process.env.VIZ_BIN}`:"; set VIZ_BIN to compare viz --help"))
