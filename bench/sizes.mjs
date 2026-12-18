// Weigh what a page downloads before it can draw a chart: viz-lang's engine
// and compiler, and the script-tag build of each compared library.
// Run after node viz/build.mjs and npm --prefix bench/browser ci.
// node bench/sizes.mjs [--bundle=target/viz] [--out=target/bench/sizes.json]
import {createHash} from "node:crypto"
import {mkdirSync,readFileSync,writeFileSync} from "node:fs"
import {dirname,resolve} from "node:path"
import {fileURLToPath} from "node:url"
import {parseArgs} from "node:util"
import {gzipSync} from "node:zlib"
import {libraries} from "./browser/libraries.mjs"
import {hostDescription} from "./machine.mjs"

process.chdir(fileURLToPath(new URL("../",import.meta.url)))
const options=parseArgs({options:{
  bundle:{type:"string",default:"target/viz"},
  out:{type:"string",default:"target/bench/sizes.json"},
}}).values

const sha256=bytes=>createHash("sha256").update(bytes).digest("hex")
// Level 9 matches the bundle sizes the browser comparison records.
function weigh(path,label){
  const bytes=readFileSync(path)
  return {file:label,bytes:bytes.length,gzipBytes:gzipSync(bytes,{level:9}).length,sha256:sha256(bytes)}
}
function system(id,name,version,files){
  return {id,name,version,files,
    bytes:files.reduce((sum,file)=>sum+file.bytes,0),
    gzipBytes:files.reduce((sum,file)=>sum+file.gzipBytes,0)}
}

const packageVersion=path=>JSON.parse(readFileSync(path,"utf8")).version
const workspaceVersion=readFileSync("Cargo.toml","utf8").match(/\[workspace\.package\][^[]*?\nversion\s*=\s*"([^"]+)"/)[1]
const systems=[system("viz","viz-lang",workspaceVersion,
  ["engine.js","viz.wasm"].map(file=>weigh(resolve(options.bundle,file),file)))]
for(const [id,library] of Object.entries(libraries)){
  const folder=resolve("bench/browser/node_modules",library.package)
  systems.push(system(id,library.name,packageVersion(resolve(folder,"package.json")),
    [weigh(resolve(folder,library.file),library.package+"/"+library.file)]))
}
const report={
  schemaVersion:1,generatedAt:new Date().toISOString(),
  compression:"gzip level 9, Node zlib "+process.versions.zlib,
  environment:hostDescription(),
  systems,
}
mkdirSync(dirname(resolve(options.out)),{recursive:true})
writeFileSync(options.out,JSON.stringify(report,null,2)+"\n")
console.log(JSON.stringify(report.systems.map(({name,version,bytes,gzipBytes})=>({name,version,bytes,gzipBytes})),null,2))
