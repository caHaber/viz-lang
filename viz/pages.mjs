import {writeSitePages} from "./site-pages.mjs"
import {copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {resolve} from "node:path"

const root = fileURLToPath(new URL("../", import.meta.url))
const docs = resolve(root, "docs")
const target = resolve(root, "target/viz")
const copy = (from, to) => {
  mkdirSync(resolve(docs, to, ".."), {recursive: true})
  // The CLI embeds this image. Preserve its mtime on host-only edits so
  // publishing an unchanged runtime does not trigger an unnecessary relink.
  if(to==="viz.wasm"&&existsSync(resolve(docs,to))&&
    readFileSync(resolve(root,from)).equals(readFileSync(resolve(docs,to))))return
  copyFileSync(resolve(root, from), resolve(docs, to))
}

mkdirSync(docs, {recursive: true})
writeFileSync(resolve(docs, ".nojekyll"), "")

// Copy current standalone pages from the last viz build. This intentionally
// does not build the main application or overwrite the committed proof demo.
for (const page of ["Atlas", "Studio", "Instruments", "Plan", "Volume", "Stream", "Flow", "Signal", "Architecture", "Motion", "Buoys", "Gauges"]) {
  let html = readFileSync(resolve(target, `viz-lang-${page}.html`), "utf8")
  html = html.replaceAll(' href="/examples"', ' href="./examples.html"')
  html = html.replaceAll(' href="/studio"', ' href="./viz-lang-Studio.html"')
  html = html.replaceAll(' href="/atlas#placement"', ' href="./viz-lang-Atlas.html#placement"')
  html = html.replaceAll(' href="/atlas"', ' href="./viz-lang-Atlas.html"')
  html = html.replaceAll(' href="/instruments"', ' href="./viz-lang-Instruments.html"')
  html = html.replaceAll(' href="/plan"', ' href="./viz-lang-Plan.html"')
  writeFileSync(resolve(docs, `viz-lang-${page}.html`), html)
}

copy("viz/web/catalogue.js","catalogue.js")
for(const name of ["gallery-inspect","gallery-dense","gallery-dense-worker","dense"])copy("viz/web/"+name+".js",name+".js")
copy("target/viz/gallery.json","gallery.json")
const index=JSON.parse(readFileSync(resolve(target,"gallery.json"),"utf8"))
// The Reference page reads the library catalog from the published compiler,
// so the runtime is copied before the pages are written.
for (const file of ["engine.js", "stream.js", "compact.js", "viz.wasm"]) copy(`target/viz/${file}`, file)
// A full build publishes every card, so a card without an index entry fails.
writeSitePages({index,strict:true})
for(const path of new Set(index.examples.flatMap(e=>e.assets.map(a=>a.href)))){
  if(!/^\.\/gallery-data\/[a-z0-9_-]+\.(?:json|geojson|arrows|glb|viz)$/.test(path))throw Error("Unexpected gallery asset path")
  copy("target/viz/"+path,path)
}

copy("viz/examples/normalize.viz", "data/normalize.viz")
copy("examples/migration/pricing.viz","data/pricing.viz")
copy("examples/direct/volume.viz","data/volume.viz")
copy("examples/statistics/latency.viz","data/latency.viz")
copy("viz/examples/atlas/orbits.viz","data/orbits.viz")
copy("arrow/fixtures/normalized.arrows", "data/normalized.arrows")

console.log(`Published viz gallery assets to ${docs}`)
