// Write the language pages and the examples page into docs/.
// This needs no Rust build: it reads the gallery index from the last viz build
// or, when that is absent, the index already published in docs/.
import {copyFileSync,existsSync,mkdirSync,readFileSync,writeFileSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {resolve} from "node:path"
import {renderExamples,renderSite} from "./site/render.mjs"

const root=fileURLToPath(new URL("../",import.meta.url))
const docs=resolve(root,"docs")

export function writeSitePages({index,strict=false}={}){
  if(!index){
    const built=resolve(root,"target/viz/gallery.json")
    index=JSON.parse(readFileSync(existsSync(built)?built:resolve(docs,"gallery.json"),"utf8"))
  }
  mkdirSync(docs,{recursive:true})
  const examples=renderExamples(index,{pages:true,strict})
  writeFileSync(resolve(docs,"examples.html"),examples.html)
  for(const [name,html] of Object.entries(renderSite(index)))writeFileSync(resolve(docs,name),html)
  for(const script of ["playground.js","performance.js"])copyFileSync(resolve(root,"viz/site",script),resolve(docs,script))
  return examples
}

if(process.argv[1]===fileURLToPath(import.meta.url)){
  const {omitted,count}=writeSitePages()
  if(omitted.length)console.log("Left out examples missing from the gallery index:",omitted.join(", "))
  console.log(`Wrote the site pages and ${count} examples to ${docs}`)
}
