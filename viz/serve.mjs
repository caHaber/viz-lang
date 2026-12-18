// Serve only the published chart pages and the small, public example assets.
// Loopback is a secure context for the browser WebGPU API.
import {renderExamples,renderSite} from "./site/render.mjs"
import {pages as sitePages} from "./site/shell.mjs"
import {createServer} from "node:http"
import {readFile,stat} from "node:fs/promises"
import {fileURLToPath} from "node:url"
import {existsSync} from "node:fs"
import {extname} from "node:path"
const root=new URL("../",import.meta.url)
const port=Number(process.env.PORT||4173)
const routes={
  "/studio":"docs/viz-lang-Studio.html",
  "/plan":"docs/viz-lang-Plan.html","/proof":"docs/viz-lang-Proved-GPU.html",
  "/lab":"docs/viz-lang-Studio.html","/atlas":"docs/viz-lang-Atlas.html",
  "/volume":"docs/viz-lang-Volume.html","/stream":"docs/viz-lang-Stream.html","/flow":"docs/viz-lang-Flow.html",
  "/architecture":"docs/viz-lang-Architecture.html",
  "/motion":"docs/viz-lang-Motion.html",
  "/buoys":"docs/viz-lang-Buoys.html",
  "/gauges":"docs/viz-lang-Gauges.html",
  "/signal":"docs/viz-lang-Signal.html",
  "/instruments":"docs/viz-lang-Instruments.html","/playground.js":"viz/site/playground.js",
  "/performance.js":"viz/site/performance.js",
  "/gallery-inspect.js":"viz/web/gallery-inspect.js","/dense.js":"viz/web/dense.js",
  "/gallery-dense.js":"viz/web/gallery-dense.js","/gallery-dense-worker.js":"viz/web/gallery-dense-worker.js",
  "/catalogue.js":"viz/web/catalogue.js","/guide":"docs/design.md", "/health":"health"
}
// The language pages and the examples are rendered from source on each request.
// A page also answers without .html unless an app already owns that path, as
// the interactive tour owns /architecture.
const pages={"/":"index.html"}
for(const {file} of sitePages){
  pages["/"+file]=file
  const short="/"+file.replace(/\.html$/,"")
  if(short!=="/index"&&!Object.hasOwn(routes,short))pages[short]=file
}
const types={".html":"text/html; charset=utf-8",".js":"text/javascript; charset=utf-8",
  ".css":"text/css; charset=utf-8",".wasm":"application/wasm",".json":"application/json",
  ".geojson":"application/geo+json",".glb":"model/gltf-binary",
  ".arrows":"application/vnd.apache.arrow.stream",".arrow":"application/vnd.apache.arrow.file",
  ".md":"text/plain; charset=utf-8",".viz":"text/plain; charset=utf-8",".png":"image/png",".webp":"image/webp"}
const server=createServer(async(req,res)=>{
  try{
    let path=new URL(req.url,"http://127.0.0.1").pathname.replace(/\/+$/,"")||"/"
    if(!["GET","HEAD"].includes(req.method)){res.writeHead(405).end();return}
    if(path==="/favicon.ico"){res.writeHead(204).end();return}
    if(path==="/health"){
      res.writeHead(200,{"Content-Type":"application/json"}).end(JSON.stringify({ok:true,app:"viz-lang"}))
      return
    }
    let file=Object.hasOwn(routes,path)?routes[path]:null
    if(Object.hasOwn(pages,path))file="site:"+pages[path]
    // Pages link to the published bundles by file name, as on GitHub Pages.
    if(/^\/viz-lang-[A-Za-z-]+\.html$/.test(path))file="docs"+path
    // Prefer freshly rebuilt bundles. A source-only clone can still serve the
    // prebuilt gallery, compiler and all examples without a Rust installation.
    if(file?.startsWith("docs/viz-lang-")&&existsSync(new URL(file.replace("docs/","target/viz/"),root)))
      file=file.replace("docs/","target/viz/")
    if(/^\/(engine\.js|stream\.js|compact\.js|view\.js|interaction\.js|dot-motion\.js|palettes\.js|viz\.wasm)$/.test(path))file="target/viz"+path
    if((path==="/engine.js"||path==="/stream.js"||path==="/compact.js"||path==="/viz.wasm")&&!existsSync(new URL(file,root)))file="docs"+path
    if(path==="/gallery.json"||/^\/gallery-data\/[a-z0-9_-]+\.(?:json|geojson|arrows|glb|viz)$/.test(path)){
      const generated=existsSync(new URL("target/viz/gallery.json",root))
      file=(generated?"target/viz":"docs")+path
    }
    if(/^\/preview\/[a-z0-9_-]+\.(png|webp)$/.test(path))file="docs"+path
    if(/^\/data\/[a-z0-9_-]+\.arrows?$/.test(path))file="arrow/fixtures/"+path.slice(6)
    if(/^\/data\/[a-z0-9_-]+\.(viz|json)$/.test(path))file="viz/examples/"+path.slice(6)
    const sources={"/data/pricing.viz":"examples/migration/pricing.viz","/data/volume.viz":"examples/direct/volume.viz",
      "/data/latency.viz":"examples/statistics/latency.viz","/data/orbits.viz":"viz/examples/atlas/orbits.viz"}
    if(Object.hasOwn(sources,path))file=sources[path]
    if(!file){res.writeHead(404).end("Page unavailable");return}
    const url=new URL(file,root)
    let bytes
    if(file.startsWith("site:")){
      const manifest=existsSync(new URL("target/viz/gallery.json",root))?"target/viz/gallery.json":"docs/gallery.json"
      const index=JSON.parse(await readFile(new URL(manifest,root),"utf8"))
      const name=file.slice(5)
      bytes=Buffer.from(name==="examples.html"?renderExamples(index).html:renderSite(index)[name])
      file=name
    }else if(req.method!=="HEAD")bytes=await readFile(url)
    const size=bytes?.length??(await stat(url)).size
    res.writeHead(200,{"Content-Type":types[extname(file)]||"application/octet-stream",
      "Content-Length":size,"Cache-Control":"no-store","X-Content-Type-Options":"nosniff"})
    res.end(bytes)
  }catch{res.writeHead(404).end("Page unavailable")}
})
server.on("error",e=>{console.error(e.message);process.exitCode=1})
server.listen(port,"127.0.0.1",()=>{
  console.log("viz-lang site at http://127.0.0.1:"+server.address().port+"/")
  console.log(fileURLToPath(root))
})
