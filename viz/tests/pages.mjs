import assert from "node:assert/strict"
import {createServer} from "node:http"
import {readFileSync, statSync} from "node:fs"
import {resolve, extname, sep} from "node:path"
import {fileURLToPath} from "node:url"
import {chromium} from "playwright-core"

const root = fileURLToPath(new URL("../../", import.meta.url))
const docs = resolve(root, "docs")
const base = "/viz-lang/"
const mime = {".html":"text/html", ".js":"text/javascript", ".wasm":"application/wasm", ".png":"image/png", ".viz":"text/plain", ".arrows":"application/octet-stream"}
let server, address = process.env.VIZ_PAGES_URL
if (!address) {
  server = createServer((req, res) => {
    const pathname = new URL(req.url, "http://localhost").pathname
    if (!pathname.startsWith(base)) { res.writeHead(404).end(); return }
    const relative = decodeURIComponent(pathname.slice(base.length) || "index.html")
    const file = resolve(docs, relative)
    if (file !== docs && !file.startsWith(docs + sep)) { res.writeHead(403).end(); return }
    try {
      if (!statSync(file).isFile()) throw new Error("not a file")
      res.writeHead(200, {"content-type": mime[extname(file)] || "application/octet-stream"})
      res.end(readFileSync(file))
    } catch { res.writeHead(404).end() }
  })
  await new Promise(ok => server.listen(0, "127.0.0.1", ok))
  address = `http://127.0.0.1:${server.address().port}${base}`
}

const browser = await chromium.launch({channel:"chrome", headless:true})
try {
  const page = await browser.newPage({acceptDownloads:true})
  const errors = []
  page.on("requestfailed", request => errors.push(`${request.url()} ${request.failure()?.errorText}`))
  await page.goto(address)
  await page.waitForFunction(() => document.querySelector("#status")?.textContent.includes("0.375"), null, {timeout:30000})
  assert.equal(await page.evaluate(() => [...document.images].every(image => image.complete && image.naturalWidth > 0)), true)
  const paths = await page.locator("a[href]").evaluateAll(links => links.map(link => link.getAttribute("href")))
  assert.ok(paths.includes("./viz-lang-Studio.html#braid"))
  assert.ok(paths.includes("./viz-lang-Atlas.html"))
  assert.ok(paths.includes("./viz-lang-Instruments.html"))
  assert.ok(paths.includes("./viz-lang-Proved-GPU.html"))
  assert.ok(paths.includes("https://github.com/caHaber/viz-lang/blob/main/docs/design.md"))
  assert.ok(paths.every(path => !path.startsWith("/")), "gallery links must work below a repository subpath")
  const routes = ["viz-lang-Studio.html#scatter", "viz-lang-Atlas.html", "viz-lang-Instruments.html", "viz-lang-Plan.html", "viz-lang-Proved-GPU.html", "preview/linked.png", "engine.js", "viz.wasm", "data/normalize.viz", "data/normalized.arrows"]
  for (const path of routes) assert.equal((await page.request.get(new URL(path, address).href)).status(), 200, path)
  const [download] = await Promise.all([page.waitForEvent("download"), page.click("#save")])
  assert.equal(download.suggestedFilename(), "normalize.wasm")
  const file = await download.path()
  assert.deepEqual([...readFileSync(file).subarray(0, 4)], [0, 97, 115, 109])
  assert.deepEqual(errors, [])
  console.log(`GitHub Pages subpath checks passed at ${address}`)
} finally {
  await browser.close()
  if (server) await new Promise(ok => server.close(ok))
}
