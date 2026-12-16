// Rebuild the self-contained apps, a proof-bearing export and the static
// gallery. All rendering is local. Publishing is a separate Git operation.
import {execFileSync} from "node:child_process"
import {existsSync,readFileSync} from "node:fs"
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
script("pages")
script("tests/gallery")
script("tests/pages")
