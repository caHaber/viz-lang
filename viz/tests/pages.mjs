import assert from "node:assert/strict"
import {createServer} from "node:http"
import {readFileSync, statSync} from "node:fs"
import {resolve, extname, sep} from "node:path"
import {fileURLToPath} from "node:url"
import {launchChrome} from "./chrome.mjs"

const root = fileURLToPath(new URL("../../", import.meta.url))
const docs = resolve(root, "docs")
const base = "/viz-lang/"
const mime = {".html":"text/html", ".js":"text/javascript", ".wasm":"application/wasm", ".png":"image/png", ".webp":"image/webp", ".viz":"text/plain", ".arrows":"application/octet-stream"}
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

const browser = await launchChrome()
try {
  const page = await browser.newPage({acceptDownloads:true})
  const errors = []
  page.on("pageerror",e=>errors.push(e.message))
  page.on("console",message=>{if(message.type()==="error")errors.push(message.location().url+" "+message.text())})
  const failed = []
  page.on("requestfailed", request => failed.push([request.url(), request.failure()?.errorText]))
  // When the tab commits a new document, Playwright reports every request the previous document still had in
  // flight as failed with net::ERR_ABORTED. docs/index.html's head script forwards #compiler and old gallery
  // links while the index is still arriving, so the index request and its hero image sometimes end that way.
  // Such a request is not a failure. Any other failed request is, including one that a page still being shown
  // aborts. Playwright does not mark the failures it reports this way, so a second DevTools session follows the
  // same requests and notes those a commit left behind.
  const devtools = await page.context().newCDPSession(page)
  const mainFrame = (await devtools.send("Page.getFrameTree")).frameTree.frame.id
  const inFlight = new Map(), committed = new Set(), leftBehind = []
  devtools.on("Network.requestWillBeSent", ({requestId, loaderId, frameId, request}) => {
    if (frameId === mainFrame) inFlight.set(requestId, {loaderId, url: request.url})
  })
  devtools.on("Network.loadingFinished", ({requestId}) => inFlight.delete(requestId))
  devtools.on("Network.loadingFailed", ({requestId}) => inFlight.delete(requestId))
  devtools.on("Page.frameNavigated", ({frame}) => {
    if (frame.id !== mainFrame) return
    for (const [requestId, {loaderId, url}] of inFlight) if (committed.has(loaderId)) {
      leftBehind.push(url)
      inFlight.delete(requestId)
    }
    committed.add(frame.loaderId)
  })
  await devtools.send("Network.enable")
  await devtools.send("Page.enable")
  const compilerFiles=[]
  page.on("request",r=>{if(/\/(?:viz\.wasm|engine\.js|catalogue\.js|normalize\.viz)$/.test(new URL(r.url()).pathname))compilerFiles.push(r.url())})
  await page.goto(address)
  await page.getByRole("navigation",{name:"Site"}).getByRole("link",{name:"Examples",exact:true}).click()
  await page.waitForURL(new URL("examples.html",address).href)
  assert.deepEqual(compilerFiles,[],"the overview and gallery browsing must not fetch the compiler")
  await page.evaluate(()=>{for(const image of document.images)image.loading="eager"})
  await page.waitForFunction(()=>[...document.images].every(image=>image.complete))
  assert.equal(await page.evaluate(() => [...document.images].every(image => image.complete && image.naturalWidth > 0)), true)
  const paths = await page.locator("a[href]").evaluateAll(links => links.map(link => link.getAttribute("href")))
  assert.ok(paths.includes("./viz-lang-Studio.html#braid"))
  assert.ok(paths.includes("./viz-lang-Atlas.html"))
  assert.ok(paths.includes("./viz-lang-Instruments.html"))
  assert.ok(paths.includes("./viz-lang-Architecture.html"))
  assert.ok(paths.includes("./viz-lang-Signal.html"))
  assert.ok(paths.includes("./viz-lang-Buoys.html"))
  assert.ok(paths.includes("./viz-lang-Gauges.html"))
  assert.ok(paths.includes("./viz-lang-Proved-GPU.html"))
  assert.ok(paths.includes("https://github.com/caHaber/viz-lang/blob/main/docs/design.md"))
  assert.ok(paths.every(path => !path.startsWith("/")), "gallery links must work below a repository subpath")
  assert.ok(paths.includes("./viz-lang-Atlas.html#orbit")&&paths.includes("./viz-lang-Atlas.html#launch"))
  const shown=()=>page.locator(".example-card:not([hidden]) a[data-example]").evaluateAll(links=>links.map(link=>link.dataset.example))
  const everyCard=await shown()
  assert.equal(everyCard.length,await page.locator(".hero, .tile, .chart-list li").count())
  const reached=new Set()
  for(const topic of await page.locator("#topic option").evaluateAll(options=>options.map(option=>option.value).filter(Boolean))){
    await page.selectOption("#topic",topic)
    for(const id of await shown())reached.add(id)
  }
  assert.deepEqual(everyCard.filter(id=>!reached.has(id)),[],"published cards hidden under every topic")
  await page.selectOption("#topic","cargo")
  assert.ok(await page.locator('a[data-example="proof"]').isVisible(),"Cargo projects shows the Guarded latency card")
  await page.selectOption("#topic","")
  await page.goto(new URL("?def=migration%3A%3Adiscount#library",address).href)
  await page.waitForFunction(()=>document.getElementById("definition-result").textContent.includes("interpreter and Wasm agree"))
  assert.equal(await page.inputValue("#definition"),"migration::discount")
  await page.goto(new URL("#compiler",address).href)
  await page.waitForURL(new URL("playground.html?program=normalize",address).href)
  await page.waitForFunction(()=>document.getElementById("status").textContent.startsWith("Checked"),null,{timeout:30000})
  await page.click("#run")
  assert.equal(await page.textContent("#result"),"Interpreter  0.375\nWebAssembly  0.375")
  await page.click("#compile")
  await page.waitForFunction(()=>!document.getElementById("save").disabled)
  const routes = ["index.html", "learn.html", "tutorial.html", "reference.html", "playground.html", "playground.js", "examples.html", "architecture.html", "viz-lang-Architecture.html", "viz-lang-Studio.html#scatter", "viz-lang-Stream.html", "preview/stream.webp", "preview/basin.webp", "viz-lang-Flow.html", "preview/gyre.webp", "preview/cell.webp", "viz-lang-Atlas.html", "viz-lang-Instruments.html", "viz-lang-Plan.html", "viz-lang-Proved-GPU.html", "preview/linked.webp", "preview/pacific.webp", "preview/paired.webp", "preview/placement.webp", "viz-lang-Buoys.html", "preview/buoys.webp", "gallery-data/buoys.json", "gallery-data/buoy-watch-0600.json", "viz-lang-Gauges.html", "preview/gauges.webp", "gallery-data/gauges.viz", "gallery-data/gauges.json",
    "data/pricing.viz", "data/volume.viz", "data/latency.viz", "data/orbits.viz", "engine.js", "stream.js", "compact.js", "catalogue.js", "viz.wasm", "data/normalize.viz", "data/normalized.arrows"]
  for (const path of routes) assert.equal((await page.request.get(new URL(path, address).href)).status(), 200, path)
  const [download] = await Promise.all([page.waitForEvent("download"), page.click("#save")])
  assert.equal(download.suggestedFilename(), "normalize.wasm")
  const file = await download.path()
  assert.deepEqual([...readFileSync(file).subarray(0, 4)], [0, 97, 115, 109])
  for (const [route,ready] of [
    ["viz-lang-Studio.html#summary",()=>document.querySelector("#statusText")?.textContent.startsWith("Checked summary")],
    ["viz-lang-Architecture.html#dependencies",()=>document.querySelector("#architectureStudy")?.dataset.study==="architecture-dependencies"],
    ["viz-lang-Motion.html",()=>document.querySelector("#motionStudy")?.dataset.ready==="true"],
    ["viz-lang-Gauges.html",()=>document.querySelector("#gaugesStudy")?.dataset.ready==="true"],
    ["viz-lang-Buoys.html",()=>document.querySelector("#buoyStudy")?.dataset.ready==="true"],
    ["viz-lang-Signal.html",()=>document.querySelector("#signalStudy")?.dataset.ready==="true"],
    ["viz-lang-Atlas.html#orbit",()=>window.vizAtlas?.state.body==="orbit"],
    ["viz-lang-Atlas.html#launch",()=>window.vizAtlas?.sample?.craft?.altitude>0],
    ["viz-lang-Atlas.html#placement",()=>window.vizAtlas?.placement?.drawn>0],
    ["viz-lang-Studio.html#station_shift",()=>document.querySelector("#compareCounts")?.textContent.includes("24 matched keys")],
    ["viz-lang-Studio.html?feature=apollo-11#apollo_sites",()=>document.querySelector("#lunarFeature")?.value==="apollo-11"],
    ["viz-lang-Studio.html#compare",()=>document.querySelector("#compareCounts")?.textContent.includes("150 matched keys")],
    ["viz-lang-Flow.html#cell",()=>document.querySelector("#flowField")?.value==="cell"&&document.querySelector("#flowStage")?.dataset.ready==="true"],
    ["viz-lang-Stream.html",()=>document.querySelector("#stream-status")?.dataset.ready==="true"],
    ["viz-lang-Volume.html#strata",()=>document.querySelector("#volumeStage")?.dataset.ready==="true"],
    ["viz-lang-Proved-GPU.html",()=>document.querySelector('#renderer[data-renderer="WebGPU"]')&&
      document.querySelector("#summary").textContent==="WebGPU · guarded i32"],
    ["viz-lang-Instruments.html#basin",()=>document.querySelector(".workspace")?.dataset.scene==="basin"&&document.querySelector(".workspace")?.dataset.ready==="true"],
    ["viz-lang-Instruments.html",()=>document.getElementById("renderer")?.textContent!=="INITIALIZING"]
  ]){
    await page.goto(new URL(route,address).href)
    await page.waitForFunction(ready,null,{timeout:process.env.VIZ_ALLOW_SOFTWARE_GPU==="1"?90_000:30_000})
    if(route==="viz-lang-Proved-GPU.html")assert.equal(await page.getByRole("link",{name:"Gallery",exact:true}).getAttribute("href"),"./examples.html")
    assert.ok((await page.locator('link[rel="icon"]').getAttribute("href")).startsWith("data:image/"))
    if(route==="viz-lang-Gauges.html"){
      assert.equal(await page.locator("#gaugesGallery").getAttribute("href"),"./examples.html")
      for(const sample of ["tide_window","tide_watch"]){
        const expected=new URL("viz-lang-Studio.html#"+sample,address).href
        await page.waitForFunction(expected=>[...document.links].some(link=>link.href===expected),expected)
      }
    }
    if(route==="viz-lang-Buoys.html")assert.equal(await page.locator("#buoyGallery").getAttribute("href"),"./examples.html")
    if(route.startsWith("viz-lang-Atlas"))assert.equal(await page.locator("#gallery").getAttribute("href"),"./examples.html")
    if(route.startsWith("viz-lang-Studio"))assert.equal(await page.getByRole("link",{name:"Examples"}).getAttribute("href"),"./examples.html")
  }
  // The two sessions deliver their events in no fixed order relative to each other, so they are matched only here.
  let cancelled = 0
  for (const url of leftBehind) {
    const index = failed.findIndex(([failure, error]) => failure === url && error === "net::ERR_ABORTED")
    if (index >= 0) { failed.splice(index, 1); cancelled++ }
  }
  errors.push(...failed.map(([url, error]) => `${url} ${error}`))
  assert.deepEqual(errors, [])
  console.log(`GitHub Pages subpath checks passed at ${address}; ${cancelled} requests ended because the tab left their page`)
} finally {
  await browser.close()
  if (server) await new Promise(ok => server.close(ok))
}
