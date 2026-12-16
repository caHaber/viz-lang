// Keep the related studies usable offline without embedding the entire index,
// source closures, or large data assets. Pages and the local server share it.
import {readFileSync} from "node:fs"

function galleryFilters(){
  const html=readFileSync(new URL("web/examples.html",import.meta.url),"utf8")
  return Object.fromEntries([["topic","topic"],["action","gallery-action"]].map(([key,id])=>{
    const select=html.match(new RegExp('<select id="'+id+'"[^>]*>([\\s\\S]*?)</select>'))?.[1]??""
    const choices=Array.from(select.matchAll(/<option value="([a-z-]+)">/g),match=>match[1])
    if(!choices.length)throw Error("Missing gallery filter options for "+id)
    return [key,choices]
  }))
}

export function studyGuide(index,page){
  if(page==="stream-lab")page="stream"
  const records=index.examples.filter(e=>e.route.split("#")[0]==="/"+page)
  if(!records.length)throw Error("No study links for "+page)
  const ids=new Set(records.flatMap(e=>e.related))
  const studies=Object.fromEntries(records.map(e=>[e.route.split("#")[1]??"",[e.title,e.related]]))
  const routes=Object.fromEntries(index.examples.filter(e=>ids.has(e.id))
    .map(({id,title,description,route,offline})=>[id,{title,description,route,offline}]))
  if(Object.keys(routes).length!==ids.size)throw Error("Unknown related study")
  return {page,studies,routes,filters:galleryFilters()}
}

const host=name=>readFileSync(new URL("web/study-links."+name,import.meta.url),"utf8")
export function attachStudyLinks(html,index,page){
  const guide=JSON.stringify(studyGuide(index,page)).replaceAll("<","\\u003c")
  if(!html.includes("data-related-studies"))throw Error("Missing study trigger for "+page)
  return html.replace("</head>",()=>"<style>"+host("css")+"</style></head>")
    .replace("</body>",()=>'<script type="module">'+host("js").replace("/*GUIDE*/null",()=>guide)+'</script></body>')
}
