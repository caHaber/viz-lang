import {copyFileSync, mkdirSync, readFileSync, writeFileSync} from "node:fs"
import {fileURLToPath} from "node:url"
import {resolve} from "node:path"

const root = fileURLToPath(new URL("../", import.meta.url))
const docs = resolve(root, "docs")
const target = resolve(root, "target/viz")
const copy = (from, to) => {
  mkdirSync(resolve(docs, to, ".."), {recursive: true})
  copyFileSync(resolve(root, from), resolve(docs, to))
}

mkdirSync(docs, {recursive: true})
writeFileSync(resolve(docs, ".nojekyll"), "")

// Copy current standalone pages from the last viz build. This intentionally
// does not build the main application or overwrite the committed proof demo.
for (const page of ["Atlas", "Studio", "Instruments", "Plan"]) {
  let html = readFileSync(resolve(target, `viz-lang-${page}.html`), "utf8")
  html = html.replaceAll(' href="/examples"', ' href="./index.html"')
  html = html.replaceAll(' href="/studio"', ' href="./viz-lang-Studio.html"')
  html = html.replaceAll(' href="/atlas"', ' href="./viz-lang-Atlas.html"')
  html = html.replaceAll(' href="/instruments"', ' href="./viz-lang-Instruments.html"')
  html = html.replaceAll(' href="/plan"', ' href="./viz-lang-Plan.html"')
  writeFileSync(resolve(docs, `viz-lang-${page}.html`), html)
}

let gallery = readFileSync(resolve(root, "viz/web/examples.html"), "utf8")
for (const [from, to] of [
  ["/studio", "./viz-lang-Studio.html"], ["/atlas", "./viz-lang-Atlas.html"],
  ["/instruments", "./viz-lang-Instruments.html"], ["/plan", "./viz-lang-Plan.html"],
  ["/proof", "./viz-lang-Proved-GPU.html"],
]) gallery = gallery.replace(new RegExp(`href="${from}(?=["#])`, "g"), `href="${to}`)
gallery = gallery.replaceAll('href="/guide"', 'href="https://github.com/caHaber/viz-lang/blob/main/docs/design.md"')
gallery = gallery.replaceAll('src="/preview/', 'src="./preview/')
gallery = gallery.replaceAll('href="/data/', 'href="./data/')
gallery = gallery.replaceAll('from "/engine.js"', 'from "./engine.js"')
gallery = gallery.replaceAll('fetch("/data/', 'fetch("./data/')
writeFileSync(resolve(docs, "index.html"), gallery)

for (const file of ["engine.js", "viz.wasm"]) copy(`target/viz/${file}`, file)
copy("viz/examples/normalize.viz", "data/normalize.viz")
copy("arrow/fixtures/normalized.arrows", "data/normalized.arrows")

console.log(`Published viz gallery assets to ${docs}`)
