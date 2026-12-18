// One header, footer and stylesheet for the language pages and the gallery.
// Links are relative so the same files work on GitHub Pages below the
// repository subpath, on the loopback server and opened beside each other.
import {readFileSync} from "node:fs"

const read=name=>readFileSync(new URL(name,import.meta.url),"utf8")
export const shellCss=read("./shell.css")
export const pageCss=read("./page.css")
export const repository="https://github.com/caHaber/viz-lang"

// The navigation, footer, generated files and loopback routes all follow this
// list. A page with a title is rendered from site/pages/<file>; the examples
// page is the gallery source wrapped in the same shell. The brand links to the
// overview, so the header lists the other sections; a page with a section is
// part of that section and marks it as current.
export const pages=[
  {id:"overview",file:"index.html",label:"Overview",nav:false,title:"viz-lang · A typed visualization language",
    description:"viz-lang is a small, checked language for charts. Write functions, kernels and charts, check them, and compile them to WebAssembly and WebGPU."},
  {id:"learn",file:"learn.html",label:"Learn",title:"Learn viz-lang · viz-lang",
    description:"An introduction to viz-lang for newcomers: what it is, a first chart, the core ideas, and each concept with a program you can run."},
  {id:"tutorial",file:"tutorial.html",label:"Tutorial",section:"learn",title:"Tutorial · viz-lang",
    description:"Learn viz-lang in eight steps, from a first function to grouped statistics and the standard library."},
  {id:"reference",file:"reference.html",label:"Reference",title:"Reference · viz-lang",
    description:"The viz-lang reference: syntax, chart clauses, marks, the standard library, the viz command and the JavaScript and WebAssembly interfaces, checked against the compiler."},
  {id:"playground",file:"playground.html",label:"Playground",title:"Playground · viz-lang",
    description:"Check, run and compile viz-lang programs in your browser with the compiler running as WebAssembly."},
  {id:"examples",file:"examples.html",label:"Examples"},
  {id:"architecture",file:"architecture.html",label:"Architecture",title:"Architecture · viz-lang",
    description:"How the viz-lang compiler parses, checks, plans and emits WebAssembly, WebGPU and Rust."},
  {id:"performance",file:"performance.html",label:"Performance",title:"Performance · viz-lang",
    description:"How long viz-lang takes to check and preview programs, how much a page downloads, and how its charts compare with other chart libraries."},
]
export const navPages=pages.filter(page=>page.nav!==false&&!page.section)

const mark='<svg viewBox="0 0 40 40" aria-hidden="true"><path fill="#202d85" d="M1 13 20 2l19 11-19 11z"/><path fill="#de4500" d="M1 18v7l19 11v-7z"/><path fill="#d99e73" d="M39 18v7L20 36v-7z"/></svg>'
export const favicon='<link rel="icon" href="data:image/svg+xml,%3Csvg%20xmlns=%22http%3A//www.w3.org/2000/svg%22%20viewBox=%220%200%2040%2040%22%3E%3Cpath%20fill=%22%23202d85%22%20d=%22M1%2013%2020%202l19%2011-19%2011z%22/%3E%3Cpath%20fill=%22%23de4500%22%20d=%22M1%2018v7l19%2011v-7z%22/%3E%3Cpath%20fill=%22%23d99e73%22%20d=%22M39%2018v7L20%2036v-7z%22/%3E%3C/svg%3E">'

export function escapeHtml(text){
  return String(text).replaceAll("&","&amp;").replaceAll("<","&lt;").replaceAll(">","&gt;").replaceAll('"',"&quot;")
}

export function siteHeader(current,skipLabel="Skip to content"){
  const page=pages.find(page=>page.id===current)
  if(!page)throw Error("Unknown site page "+current)
  const section=page.section??page.id
  const links=navPages.map(({id,file,label})=>
    `<a href="./${file}"${id===section?' aria-current="page"':""}>${label}</a>`).join("")
  const home=current==="overview"?' aria-current="page"':""
  return `<a class="skip" href="#main">${skipLabel}</a>
<header class="site-header"><a class="brand" href="./index.html" aria-label="viz-lang overview"${home}>${mark}viz-lang</a>
<nav class="site-nav" aria-label="Site">${links}<a class="external" href="${repository}">GitHub</a></nav></header>`
}

export function siteFooter(){
  return `<footer class="site-footer"><span>viz-lang · a typed, agent-first visualization language</span>
<nav aria-label="More">${pages.map(({file,label})=>`<a href="./${file}">${label}</a>`).join("")}<a href="./viz-lang-Studio.html">Plot Studio</a><a href="${repository}/blob/main/ROADMAP.md">Roadmap</a></nav></footer>`
}

// Pages are authored with three slots. Fail on a missing slot so an edited
// template cannot silently drop the navigation.
export function renderPage(template,{current,title,description}){
  const head=`<meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
${favicon}
<title>${escapeHtml(title)}</title>
<meta name="description" content="${escapeHtml(description)}">
<style>${shellCss}${pageCss}</style>`
  return fill(template,{"<!--SITE_HEAD-->":head,"<!--SITE_HEADER-->":siteHeader(current),"<!--SITE_FOOTER-->":siteFooter()})
}

export function withShell(html,current,skipLabel){
  return fill(html,{"/*SITE_SHELL_CSS*/":shellCss,"<!--SITE_HEADER-->":siteHeader(current,skipLabel),"<!--SITE_FOOTER-->":siteFooter()})
}

function fill(html,slots){
  for(const [slot,value] of Object.entries(slots)){
    if(html.split(slot).length!==2)throw Error("Expected one "+slot)
    html=html.replace(slot,()=>value)
  }
  return html
}
