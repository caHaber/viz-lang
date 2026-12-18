// Render the language pages and the examples page from their sources.
// Both the Pages build and the loopback server call these functions, so the
// published site and a local preview show the same text and navigation.
import {readdirSync,readFileSync} from "node:fs"
import {decorateGallery} from "../gallery-index.mjs"
import {renderPerformance} from "./performance.mjs"
import {renderReference} from "./reference.mjs"
import {escapeHtml,pages,renderPage,withShell} from "./shell.mjs"

const root=new URL("../../",import.meta.url)
const here=name=>new URL(name,import.meta.url)
const text=url=>readFileSync(url,"utf8")
// The tutorial and the Learn page each keep their programs, commands and
// playground entries beside a manifest. File names and command ids are unique
// across both, so a page can show a file or command from either folder.
export const manifest=JSON.parse(text(here("./tutorial/tutorial.json")))
export const learn=JSON.parse(text(here("./learn/learn.json")))
export const manifests={tutorial:manifest,learn}
const folders=Object.keys(manifests)
const playground=folders.flatMap(folder=>manifests[folder].playground.map(entry=>({...entry,folder})))
const commands=Object.assign({},...folders.map(folder=>manifests[folder].commands))

export function folderFiles(folder){
  return readdirSync(here("./"+folder+"/")).filter(name=>/\.(viz|json)$/.test(name)&&name!==folder+".json")
}

export function tutorialFile(name){
  const program=playground.find(entry=>entry.file===name)
  if(program?.path)return text(new URL(program.path,root))
  const folder=folders.find(folder=>folderFiles(folder).includes(name))
  if(!folder)throw Error("No tutorial or Learn file named "+name)
  return text(here("./"+folder+"/"+name))
}

// Quote an argument the way a POSIX shell user would type it.
const shellWord=word=>/^[A-Za-z0-9._/-]+$/.test(word)?word:"'"+word.replaceAll("'","'\\''")+"'"
export const commandLine=command=>["viz",...command.args].map(shellWord).join(" ")

function filePanel(name){
  const program=playground.find(entry=>entry.file===name)
  const link=program?`<a href="./playground.html?program=${program.id}">Open in the playground →</a>`:""
  return `<div class="code"><div class="label"><span>${escapeHtml(name)}</span>${link}</div><pre><code>${escapeHtml(tutorialFile(name).trimEnd())}</code></pre></div>`
}

function runPanel(id){
  const command=commands[id]
  if(!command)throw Error("Unknown tutorial command "+id)
  const output=command.stdout??(command.contains??command.stderr).map(part=>"…"+part+"…").join("\n")
  const excerpt=command.stdout===undefined
  const label=command.exit?"Terminal · exits with status "+command.exit:excerpt?"Terminal · excerpt of the output":"Terminal"
  return `<div class="code shell" data-command="${id}"><div class="label">${label}</div><pre><span class="prompt">$ </span>${escapeHtml(commandLine(command))}
<span class="out">${escapeHtml(output)}</span></pre></div>`
}

function fill(html,extra){
  html=html.replace(/<!--FILE ([a-z0-9_.-]+)-->/g,(_,name)=>filePanel(name))
  html=html.replace(/<!--RUN ([a-z0-9-]+)-->/g,(_,id)=>runPanel(id))
  for(const [slot,value] of Object.entries(extra)){
    if(!html.includes(slot))continue
    html=html.replaceAll(slot,()=>value)
  }
  return html
}

function playgroundPrograms(){
  const programs=playground.map(({path,folder,...entry})=>({
    ...entry,source:tutorialFile(entry.file),data:entry.data?tutorialFile(entry.data).trim():undefined}))
  // JSON inside a script element must not be able to close it.
  return `<script type="application/json" id="programs">${JSON.stringify(programs).replaceAll("<","\\u003c")}</script>`
}

// Cards for examples that the gallery index does not list have no page or
// preview in this build, so they are left out instead of linking nowhere.
export function publishedGallery(html,index){
  const listed=new Set(index.examples.map(example=>example.id))
  const omitted=[]
  html=html.replace(/^.*data-example="([^"]+)".*\n/gm,(line,id)=>{
    if(listed.has(id))return line
    omitted.push(id)
    return ""
  })
  return {html,omitted}
}

const pagesLinks=[
  ["/studio","./viz-lang-Studio.html"],["/atlas","./viz-lang-Atlas.html"],
  ["/instruments","./viz-lang-Instruments.html"],["/plan","./viz-lang-Plan.html"],
  ["/motion","./viz-lang-Motion.html"],["/buoys","./viz-lang-Buoys.html"],["/gauges","./viz-lang-Gauges.html"],
  ["/signal","./viz-lang-Signal.html"],["/architecture","./viz-lang-Architecture.html"],
  ["/flow","./viz-lang-Flow.html"],["/stream","./viz-lang-Stream.html"],["/volume","./viz-lang-Volume.html"],
  ["/proof","./viz-lang-Proved-GPU.html"],
]

// pages: rewrite the loopback server's routes to the files published beside it.
export function renderExamples(index,{pages=false,strict=false}={}){
  let html=withShell(text(new URL("viz/web/examples.html",root)),"examples","Skip to examples")
  const published=publishedGallery(html,index)
  if(strict&&published.omitted.length)throw Error("Gallery cards without an index entry: "+published.omitted.join(", "))
  html=published.html
  if(pages){
    for(const [from,to] of pagesLinks)html=html.replace(new RegExp(`href="${from}(?=["#])`,"g"),`href="${to}`)
    html=html.replaceAll('href="/guide"','href="https://github.com/caHaber/viz-lang/blob/main/docs/design.md"')
    html=html.replaceAll('src="/preview/','src="./preview/')
    html=html.replaceAll('href="/data/','href="./data/')
  }
  return {html:decorateGallery(html,index),omitted:published.omitted,count:countExamples(html)}
}

const countExamples=html=>(html.match(/data-example="/g)??[]).length

// performance replaces the committed benchmark reports, for a check that
// draws a report the repository does not hold yet.
export function renderSite(index,{performance}={}){
  const count=countExamples(publishedGallery(text(new URL("viz/web/examples.html",root)),index).html)
  const rendered={}
  for(const page of pages.filter(page=>page.title)){
    const template=text(here("./pages/"+page.file))
    rendered[page.file]=fill(renderPage(template,{current:page.id,title:page.title,description:page.description}),{
      "<!--EXAMPLE_COUNT-->":String(count),
      "<!--PLAYGROUND_PROGRAMS-->":playgroundPrograms(),
      // Only the performance page reads the benchmark reports, and it fails
      // the build when one of them must not be published.
      ...page.id==="performance"&&renderPerformance(performance),
      // The reference reads the library catalog from the published viz.wasm.
      ...page.id==="reference"&&renderReference(),
    })
  }
  return rendered
}
