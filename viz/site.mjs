// Rebuild the self-contained apps, a proof-bearing export and the static
// gallery. All rendering is local. Publishing is a separate Git operation.
import {attachStudyLinks} from "./study-links.mjs"
import {execFileSync} from "node:child_process"
import {existsSync,readFileSync,writeFileSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {resolve} from "node:path"
const root=fileURLToPath(new URL("../",import.meta.url))
const env={...process.env,VIZ_WASM:resolve(root,"target/viz/viz.wasm")}
if(!env.VIZ_Z3&&existsSync(resolve(root,"target/solver/bin/z3")))env.VIZ_Z3=resolve(root,"target/solver/bin/z3")
const run=(command,...args)=>execFileSync(command,args,{cwd:root,stdio:"inherit",env})
const script=file=>run(process.execPath,"viz/"+file+".mjs")
script("build")
const wasm=readFileSync(env.VIZ_WASM)
if(["/Users/","/home/"].some(txt=>wasm.includes(txt)&&!wasm.toString().split(txt).slice(1).every(p=>p.startsWith("builder/"))))
  throw Error("Wasm contains a local home path. Check build path remapping before publishing.")
run("cargo","run","--locked","-q","--bin","viz","--","web","examples/statistics/latency.viz",
    "latency","arrow/fixtures/latency.arrows","docs/viz-lang-Proved-GPU.html")
// Only this demo has a neighbouring gallery. User-generated exports
// remain self-contained and have no external or site-specific navigation.
const proof=resolve(root,"docs/viz-lang-Proved-GPU.html")
const portable=readFileSync(proof,"utf8")
if(!portable.includes("<!--GALLERY_NAV-->"))throw Error("Missing gallery navigation slot")
const gallery=JSON.parse(readFileSync(resolve(root,"target/viz/gallery.json"),"utf8"))
const nav='<a href="./examples.html" style="color:inherit;text-decoration:underline">Gallery</a><button data-related-studies type="button" aria-haspopup="dialog">Related studies</button>'
writeFileSync(proof,attachStudyLinks(portable.replace("<!--GALLERY_NAV-->",nav),gallery,"proof"))
script("pages")
script("tests/gallery-sources")
script("tests/tutorial")
script("tests/api-reference")
if(process.argv[2]!=="--stage"){
  script("tests/gallery-charts")
  script("tests/gallery")
  script("tests/pages")
  script("tests/site")
}
