import {execFileSync} from "node:child_process"
import {readFileSync,writeFileSync,mkdirSync,existsSync,copyFileSync,readdirSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {resolve} from "node:path"
import {homedir} from "node:os"
const root=fileURLToPath(new URL("../",import.meta.url))
process.chdir(root)
const target="wasm32-unknown-unknown"
// Public Wasm can carry panic locations even when debug info is stripped.
// Avoid publishing the developer's home directory in those strings.
const flags=process.env.CARGO_ENCODED_RUSTFLAGS?.split("\x1f")||process.env.RUSTFLAGS?.split(/\s+/).filter(Boolean)||[]
const cargoHome=process.env.CARGO_HOME||resolve(homedir(),".cargo")
const remap=[homedir()+"=/home/builder",resolve(root)+"=.",resolve(cargoHome)+"=/cargo"]
const env={...process.env,CARGO_ENCODED_RUSTFLAGS:[...flags,...remap.map(p=>"--remap-path-prefix="+p)].join("\x1f")}
execFileSync("cargo",["build","-p","viz-runtime","--target",target,"--profile","web","--locked"],{stdio:"inherit",env})
const wasm=readFileSync(resolve(process.env.CARGO_TARGET_DIR||"target",target,"web/viz_runtime.wasm"))
const get=file=>readFileSync("viz/web/"+file,"utf8")
const mark=`<svg viewBox="0 0 40 40" fill="none" aria-hidden="true"><path fill="var(--primary)" d="M1 13 20 2l19 11-19 11z"/><path fill="var(--accent)" d="M1 18v7l19 11v-7z"/><path fill="var(--middle)" d="M39 18v7L20 36v-7z"/></svg>`
const out="target/viz"
mkdirSync(out,{recursive:true})
writeFileSync(out+"/viz.wasm",wasm)
for(const script of ["engine","view","palettes"])copyFileSync("viz/web/"+script+".js",out+"/"+script+".js")
// Escape embedded data so a title or record containing </script> cannot
// prematurely close the offline document's module.
const inline=value=>JSON.stringify(value).replaceAll("<","\\u003c")
function exampleSource(){
  const files = readdirSync("viz/examples").filter(name=>name.endsWith(".viz")).sort()
  const programs = Object.fromEntries(files.map(file=>[
    file.slice(0,-4),readFileSync("viz/examples/"+file,"utf8")
  ]))
  const rows=JSON.parse(readFileSync("viz/examples/iris.json","utf8"))
  return get("samples.js")
    .replace("/*IRIS*/[]",()=>inline(rows))
    .replace("/*EXAMPLES*/{}",()=>inline(programs))
}
for(const page of ["plan","studio","atlas","instruments"]){
  if(!existsSync("viz/web/"+page+".html") || !existsSync("viz/web/"+page+".js"))continue
  const modules=["engine","palettes","view"]
  if(page==="studio")modules.push("samples","dense","edit")
  if(page==="atlas")modules.push("navigation","planets","space")
  modules.push(page)
  const sources=modules.map(file=>{
    let source=file==="samples"?exampleSource():get(file+".js")
    if(file==="atlas"){
      source=source.replace('/*ORBIT_SOURCE*/""',()=>inline(readFileSync("viz/examples/atlas/orbits.viz","utf8")))
      const jpg=file=>"data:image/jpeg;base64,"+readFileSync("viz/examples/atlas/maps/"+file+".jpg").toString("base64")
      source=source.replace("/*PLANET_MAPS*/{}",()=>inline({earth:jpg("earth"),moon:jpg("moon")}))
      const data=file=>JSON.parse(readFileSync("viz/examples/atlas/data/"+file,"utf8"))
      source=source.replace("/*ATLAS_DATA*/{}",()=>inline({
        earth:data("earth-land-110m.geojson"),moon:data("moon-features.json"),sites:data("apollo-sites.json")
      }))
    }
    if(file==="instruments"){
      const glb=readFileSync("viz/examples/aircraft/research_aircraft.glb")
      source=source.replace('/*GLB*/""',()=>inline(glb.toString("base64")))
    }
    return source.replace(/^import .*$/gm,"").replace(/^export /gm,"")
  })
  const bundle=`function wasmBytes(){return Uint8Array.from(atob("${wasm.toString('base64')}"),c=>c.charCodeAt(0))}\n`+sources.join("\n")
  const html=get(page+".html").replace("/*BASE*/",()=>get("base.css")).replace("/*CSS*/",()=>get(page+".css")).replace("/*EDITOR_CSS*/",()=>get("edit.css")).replace("<!--MARK-->",()=>mark).replace("/*BUNDLE*/",()=>bundle)
  const name="viz-lang-"+page[0].toUpperCase()+page.slice(1)+".html"
  writeFileSync(out+"/"+name,html)
  console.log(resolve(out,name))
}
