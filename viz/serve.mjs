// Serve only the published chart pages and the small, public example assets.
// Loopback is a secure context for the browser WebGPU API.
import {createServer} from "node:http"
import {readFile,stat} from "node:fs/promises"
import {fileURLToPath} from "node:url"
import {existsSync} from "node:fs"
import {extname} from "node:path"
const root=new URL("../",import.meta.url)
const port=Number(process.env.PORT||4173)
const routes={
  "/":"docs/viz-lang-Studio.html","/studio":"docs/viz-lang-Studio.html",
  "/plan":"docs/viz-lang-Plan.html","/proof":"docs/viz-lang-Proved-GPU.html",
  "/lab":"docs/viz-lang-Studio.html","/atlas":"docs/viz-lang-Atlas.html",
  "/instruments":"docs/viz-lang-Instruments.html","/examples":"viz/web/examples.html",
  "/index.html":"viz/web/examples.html","/guide":"docs/design.md", "/health":"health"
}
const types={".html":"text/html; charset=utf-8",".js":"text/javascript; charset=utf-8",
  ".css":"text/css; charset=utf-8",".wasm":"application/wasm",".json":"application/json",
  ".arrows":"application/vnd.apache.arrow.stream",".arrow":"application/vnd.apache.arrow.file",
  ".md":"text/plain; charset=utf-8",".viz":"text/plain; charset=utf-8",".png":"image/png"}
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
    // Prefer freshly rebuilt bundles. A source-only clone can still serve the
    // prebuilt gallery, compiler and all examples without a Rust installation.
    if(file?.startsWith("docs/viz-lang-")&&existsSync(new URL(file.replace("docs/","target/viz/"),root)))
      file=file.replace("docs/","target/viz/")
    if(/^\/(engine\.js|view\.js|palettes\.js|viz\.wasm)$/.test(path))file="target/viz"+path
    if((path==="/engine.js"||path==="/viz.wasm")&&!existsSync(new URL(file,root)))file="docs"+path
    if(/^\/preview\/[a-z0-9_-]+\.png$/.test(path))file="docs"+path
    if(/^\/data\/[a-z0-9_-]+\.arrows?$/.test(path))file="arrow/fixtures/"+path.slice(6)
    if(/^\/data\/[a-z0-9_-]+\.(viz|json)$/.test(path))file="viz/examples/"+path.slice(6)
    if(!file){res.writeHead(404).end("Page unavailable");return}
    const url=new URL(file,root)
    const size=(await stat(url)).size
    const bytes=req.method==="HEAD"?undefined:await readFile(url)
    res.writeHead(200,{"Content-Type":types[extname(file)]||"application/octet-stream",
      "Content-Length":bytes?.length??size,"Cache-Control":"no-store","X-Content-Type-Options":"nosniff"})
    res.end(bytes)
  }catch{res.writeHead(404).end("Page unavailable")}
})
server.on("error",e=>{console.error(e.message);process.exitCode=1})
server.listen(port,"127.0.0.1",()=>{
  console.log("viz-lang Studio at http://127.0.0.1:"+server.address().port+"/")
  console.log(fileURLToPath(root))
})
