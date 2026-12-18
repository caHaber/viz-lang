// Render the Reference page's generated sections. The standard library comes
// from the compiler catalog inside the published viz.wasm, the viz command
// list from the help text in src/main.rs, and the language and JavaScript
// tables from site/reference/*.json. viz/tests/api-reference.mjs checks every
// one of these against the compiler, the CLI and docs/engine.js.
import {readFileSync} from "node:fs"
import {escapeHtml} from "./shell.mjs"

const root=new URL("../../",import.meta.url)
const read=url=>readFileSync(url,"utf8")
const data=name=>JSON.parse(read(new URL("./reference/"+name,import.meta.url)))
export const language=data("language.json")
export const libraryModules=data("library.json").modules
export const javascript=data("javascript.json")
export const publishedWasm=new URL("docs/viz.wasm",root)

// The module's request protocol, run synchronously so a page build can call
// it: reserve room for the JSON request, execute, read the JSON reply.
export function wasmRequest(bytes,body){
  const api=new WebAssembly.Instance(new WebAssembly.Module(bytes),{}).exports
  const input=new TextEncoder().encode(JSON.stringify(body))
  const at=api.reserve(input.length)
  new Uint8Array(api.memory.buffer,at,input.length).set(input)
  const out=api.execute()
  const reply=JSON.parse(new TextDecoder().decode(new Uint8Array(api.memory.buffer,out,api.response_len())))
  if(reply.error)throw Object.assign(Error(reply.error.message),reply.error)
  return reply.ok
}

export const catalog=(bytes=readFileSync(publishedWasm))=>wasmRequest(bytes,{op:"catalog"})

// viz --help prints this constant unchanged.
export function helpText(){
  const source=read(new URL("src/main.rs",root))
  const match=source.match(/const HELP: &str = r#"([\s\S]*?)"#;/)
  if(!match)throw Error("src/main.rs has no HELP text")
  return match[1]
}

// Entries start two spaces in. A continuation line further in that begins
// with [ or -- adds options to the usage; any other one adds to the
// description. A blank line ends the single-file commands; the store
// commands follow, then unindented notes.
export function parseHelp(text=helpText()){
  const lines=text.split("\n")
  const groups=[[]],notes=[]
  let title=lines[0],usage=""
  for(const line of lines.slice(1)){
    if(!line.trim()){if(groups.at(-1).length)groups.push([]);continue}
    if(line.startsWith("Usage: ")){usage=line.slice(7);continue}
    if(!line.startsWith(" ")){notes.push(line);continue}
    // Usage and description are usually two spaces apart; where only one
    // space separates them, the description starts with a capitalized word,
    // while usage words are lowercase commands, CAPITAL placeholders or flags.
    const entry=line.match(/^  (\S.*?) {2,}(\S.*)$/)??line.match(/^  (\S.*?) ([A-Z][a-z].*)$/)??line.match(/^  (\S.*)$/)
    if(entry&&!line.startsWith("   ")){groups.at(-1).push({usage:entry[1],description:entry[2]??""});continue}
    const last=groups.at(-1).at(-1)
    if(!last)throw Error("Help continuation without a command: "+line)
    const part=line.trim()
    if(/^(\[|--)/.test(part))last.usage+=" "+part
    else last.description+=(!last.description?"":/[.:]$/.test(last.description)?" ":". ")+part
  }
  return {title,usage,groups:groups.filter(group=>group.length),notes}
}

// The comment lines directly above each definition in compiler/std. A
// module's first comment block describes the module when library.json says so.
export function sourceComments(module){
  const lines=read(new URL(`compiler/std/${module}.viz`,root)).split("\n")
  const notes={}
  let block=[],blocks=0
  for(const line of lines){
    if(line.startsWith("//")){if(!block.length)blocks++;block.push(line.replace(/^\/\/ ?/,""));continue}
    const name=line.match(/^(?:pub )?(?:spec )?(?:fn|kernel|chart) ([a-z_][a-z0-9_]*)/)
    if(name&&block.length&&!(blocks===1&&libraryModules[module]?.moduleHeader))notes[name[1]]=block.join(" ")
    block=[]
  }
  return notes
}

const code=text=>`<code>${escapeHtml(text)}</code>`
const pre=text=>`<pre class="ref-code"><code>${escapeHtml(text)}</code></pre>`
function table(head,rows,{label}={}){
  return `<div class="table-scroll"${label?` role="region" aria-label="${escapeHtml(label)}" tabindex="0"`:""}><table class="facts ref">
<thead><tr>${head.map(cell=>`<th scope="col">${cell}</th>`).join("")}</tr></thead>
<tbody>
${rows.map(row=>`<tr>${row.map((cell,i)=>i?`<td>${cell}</td>`:`<th scope="row">${cell}</th>`).join("")}</tr>`).join("\n")}
</tbody></table></div>`
}
const anchor=(...parts)=>parts.join("-").replace(/[^a-z0-9]+/gi,"-").toLowerCase()

function renderLanguage(){
  const L=language
  return {
    "<!--REF_DECLARATIONS-->":L.declarations.map(d=>`<h3 id="${anchor("decl",d.name)}">${code(d.name)}</h3>
<p class="ref-syntax">${code(d.syntax)}</p>
<p>${escapeHtml(d.meaning)}</p>
${pre(d.example)}`).join("\n"),
    "<!--REF_TYPES-->":table(["Type","Values"],L.types.map(t=>[code(t.name),escapeHtml(t.meaning)])),
    "<!--REF_RESERVED-->":`<p>${L.reserved.map(code).join(" ")}</p>`,
    "<!--REF_OPERATORS-->":table(["Binding, tightest first","Operators","Meaning"],
      L.operators.map(o=>[escapeHtml(o.binding),code(o.operators),escapeHtml(o.meaning)]),{label:"Operators"})+
      table(["Expression","Value","Shows"],L.expressions.map(x=>[code(x.expression),code(x.result),escapeHtml(x.shows)]),{label:"Evaluated expressions"}),
    "<!--REF_BUILTINS-->":table(["Function","Takes","Meaning","Example"],
      L.builtins.map(b=>[code(b.name),code(b.inputs),escapeHtml(b.meaning),code(`${b.call} == ${b.result}`)]),{label:"Built-in functions"}),
    "<!--REF_CLAUSES-->":L.chartClauses.map(c=>`<h3 id="${anchor("clause",c.clause)}">${code(c.clause)}</h3>
<p class="ref-syntax">${code(c.syntax)}</p>
<p>${escapeHtml(c.meaning)}</p>
${pre(c.example)}`).join("\n"),
    "<!--REF_MARKS-->":table(["Mark","Channels","Most series","Meaning"],
      L.marks.map(m=>[code(m.name)+(m.aliases?" "+m.aliases.map(a=>`<span class="muted">or</span> ${code(a)}`).join(" "):""),
        code(m.name+"("+m.channels.join(", ")+")"),m.single?"1":"4",escapeHtml(m.meaning)]),{label:"Marks"}),
    "<!--REF_MISSING-->":table(["Policy","Effect"],L.missing.map(m=>[code("missing "+m.name),escapeHtml(m.meaning)])),
    "<!--REF_STATISTICS-->":table(["Statistic","Call","Meaning"],L.statistics.map(s=>[code(s.name),code(s.syntax),escapeHtml(s.meaning)]),{label:"Statistics"}),
    "<!--REF_INTERACTIONS-->":L.interactions.map(c=>`<h3 id="${anchor(c.keyword)}">${code(c.keyword)}</h3>
<p class="ref-syntax">${code(c.syntax)}</p>
<p>${escapeHtml(c.meaning)}</p>
${pre(c.example)}`).join("\n")+
      `<p>Easing curves: ${L.easings.map(e=>`${code(e.name)} is ${code(e.definition)}`).join(", ")}. Guides sit on axis ${L.guideAxes.map(code).join(" or ")}. A callout is anchored at ${L.calloutAnchors.map(code).join(" or ")}.</p>`,
    "<!--REF_PERFORMANCE-->":table(["Clause","Requires"],L.performance.map(p=>[code(p.clause),escapeHtml(p.meaning)])),
    "<!--REF_SCALES-->":`<p class="status">Not built yet. ${escapeHtml(L.scales.status)}</p>
<ul>${L.scales.facts.map(f=>`<li>${escapeHtml(f).replace(/std::[a-z]+::[a-z0-9_]+/g,name=>`<a href="#${anchor(...name.split("::"))}">${code(name)}</a>`)}</li>`).join("")}</ul>`,
    "<!--REF_LIMITS-->":table(["Resource","Current maximum"],L.limits.map(l=>[escapeHtml(l.resource),escapeHtml(l.limit)])),
    "<!--REF_DIAGNOSTICS-->":table(["Code","Raised when","Example"],
      L.diagnostics.map(d=>[code(d.code),escapeHtml(d.when),`<code class="block">${escapeHtml(d.source)}</code>`+(d.call?` <span class="muted">called as</span> ${code(`viz run FILE ${d.call} '${d.arguments}'`)}`:"")]),{label:"Diagnostics"}),
  }
}

function renderLibrary(bytes){
  const {definitions,wasm,webgpu}=catalog(bytes)
  const modules=Object.keys(libraryModules)
  const kinds={chart:"Charts",kernel:"Kernels",fn:"Functions"}
  const sections=modules.map(module=>{
    const notes=sourceComments(module)
    const own=definitions.filter(d=>d.module===module)
    const groups=Object.keys(kinds).map(kind=>[kind,own.filter(d=>d.kind===kind).sort((a,b)=>a.name.localeCompare(b.name))]).filter(([,list])=>list.length)
    return `<section class="ref-module" id="${anchor("std",module)}" aria-labelledby="${anchor("std",module)}-title">
<h3 id="${anchor("std",module)}-title">${code("std::"+module)}</h3>
<p>${escapeHtml(libraryModules[module].summary)} ${own.length} definitions.</p>
${groups.map(([kind,list])=>`<h4>${kinds[kind]}</h4>
<dl class="ref-defs">
${list.map(d=>`<div id="${anchor("std",module,d.name)}"><dt>${code(d.name+d.signature)}</dt>
<dd>${notes[d.name]?`<p>${escapeHtml(notes[d.name])}</p>`:""}<p class="muted">${code(d.import)}${d.targets?.length?" · runs on "+d.targets.map(escapeHtml).join(", "):""}${d.requires||d.ensures?` · ${d.requires} requires, ${d.ensures} ensures`:""}</p>
<details><summary>Source</summary>${pre(d.source)}</details></dd></div>`).join("\n")}
</dl>`).join("\n")}
</section>`
  })
  return {
    "<!--REF_LIBRARY_COUNT-->":String(definitions.length),
    "<!--REF_LIBRARY_TARGETS-->":`Scalar Wasm functions take ${wasm.scalar.map(code).join(", ")}, encode ${code("bool")} as ${escapeHtml(wasm.bool_encoding)} and ${escapeHtml(wasm.failure)} on failure. WebGPU kernels use the ${code(webgpu.abi)} interface with workgroups of ${webgpu.workgroup}.`,
    "<!--REF_LIBRARY_TOC-->":modules.map(module=>`<li><a href="#${anchor("std",module)}">std::${module}</a></li>`).join(""),
    "<!--REF_LIBRARY-->":sections.join("\n"),
  }
}

function renderCli(){
  const help=parseHelp()
  const names=["Commands on a file","Commands on a checked store"]
  return {"<!--REF_CLI-->":`<p class="ref-syntax">${code("viz "+help.usage.replace(/^viz /,""))}</p>
${help.groups.map((group,i)=>`<h3 id="${anchor("cli",String(i))}">${escapeHtml(names[i]??"More commands")}</h3>
${table(["Command","What it does"],group.map(c=>[code("viz "+c.usage),escapeHtml(c.description)]),{label:names[i]})}`).join("\n")}
${help.notes.map(note=>`<p class="note">${escapeHtml(note)}</p>`).join("\n")}`}
}

const statusNames={core:"Supported",study:"Demo helper",internal:"Internal"}
function apiRows(entries,prefix=""){
  return Object.entries(entries).map(([name,e])=>[code(e.signature??prefix+name),
    `<span class="api-status ${e.status}">${statusNames[e.status]??escapeHtml(e.status)}</span>`,
    escapeHtml(e.summary)+(e.ops?.length?` <span class="muted">Sends ${e.ops.map(code).join(", ")}.</span>`:"")])
}
function apiTable(entries,label,prefix){
  const order={core:0,study:1,internal:2}
  const sorted=Object.fromEntries(Object.entries(entries).sort(([a,x],[b,y])=>(order[x.status]-order[y.status])||a.localeCompare(b)))
  return table(["Name","Status","What it does"],apiRows(sorted,prefix),{label})
}

function renderJavascript(){
  const J=javascript
  return {
    "<!--REF_JS_EXPORTS-->":apiTable(J.exports,"engine.js exports"),
    "<!--REF_JS_OPTIONS-->":table(["Option","Effect"],Object.entries(J.createRuntimeOptions).map(([name,text])=>[code(name),escapeHtml(text)]),{label:"createRuntime options"}),
    "<!--REF_JS_COMPILER-->":apiTable(J.compiler,"runtime.compiler methods","compiler."),
    "<!--REF_JS_STD-->":apiTable(J.std,"runtime.std helpers","std."),
    "<!--REF_JS_RUNTIME-->":apiTable(J.runtime,"runtime methods"),
    "<!--REF_WASM_EXPORTS-->":table(["Export","Status","Purpose"],Object.entries(J.wasmExports).map(([name,e])=>[code(name),
      `<span class="api-status ${e.status}">${statusNames[e.status]}</span>`,escapeHtml(e.summary)]),{label:"viz.wasm exports"}),
    "<!--REF_WASM_OPS-->":table(["Operation","What it does","Sent by"],Object.entries(J.ops).map(([name,e])=>[code(name),escapeHtml(e.summary),
      (e.sentBy??[]).map(code).join(", ")]),{label:"Request operations"}),
    "<!--REF_WASM_OP_COUNT-->":String(Object.keys(J.ops).length),
  }
}

export function renderReference({wasm}={}){
  return {...renderLanguage(),...renderLibrary(wasm),...renderCli(),...renderJavascript()}
}
