import assert from "node:assert/strict"
import {spawn} from "node:child_process"
import {once} from "node:events"
import {readFile} from "node:fs/promises"
import {fileURLToPath} from "node:url"
import {launchChrome} from "./chrome.mjs"

const server = spawn(process.execPath, [fileURLToPath(new URL("../serve.mjs", import.meta.url))], {
  env: {...process.env, PORT: "0"},
  stdio: ["ignore", "pipe", "inherit"],
})
let browser
try {
  const origin = await new Promise((resolve, reject) => {
    const timeout = setTimeout(() => reject(Error("Gallery server did not start")), 10_000)
    server.once("error", error => { clearTimeout(timeout); reject(error) })
    server.once("exit", code => { clearTimeout(timeout); reject(Error("Gallery server exited " + code)) })
    let output = ""
    server.stdout.on("data", chunk => {
      output += chunk
      const match = output.match(/http:\/\/127\.0\.0\.1:\d+/)
      if (match) {
        clearTimeout(timeout)
        resolve(match[0])
      }
    })
  })

  browser = await launchChrome()
  const page = await browser.newPage({viewport: {width: 390, height: 844}, acceptDownloads: true})
  const errors = []
  page.on("pageerror", error => errors.push(error.message))
  const requests=[]
  page.on("request",request=>requests.push(new URL(request.url()).pathname))
  await page.goto(origin + "/examples")
  await page.keyboard.press("Tab")
  assert.equal(await page.evaluate(() => document.activeElement?.textContent), "Skip to examples")
  await page.keyboard.press("Enter")
  assert.equal(await page.evaluate(() => document.activeElement?.id), "main")
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=document.documentElement.clientWidth),"horizontal overflow at 390px")

  await page.getByRole("navigation", {name: "Gallery"}).getByRole("link", {name: "Chart examples"}).click()
  assert.equal(new URL(page.url()).hash, "#charts")
  assert.equal(await page.getByRole("link", {name: /petal length distribution/i}).count(), 1)

  const search = page.getByRole("searchbox", {name: "Find an example"})
  const matches = page.locator("#matches")
  const all = await page.locator(".hero, .tile, .chart-list li").count()
  assert.equal(await matches.textContent(), all + " of " + all)
  await page.keyboard.press("/")
  assert.equal(await page.evaluate(()=>document.activeElement.id),"find")
  const topic=page.locator("#topic")
  const shown=()=>page.locator(".example-card:not([hidden]) a[data-example]").evaluateAll(links=>links.map(link=>link.dataset.example))
  const everyCard=await shown()
  assert.equal(everyCard.length,all)
  const reached=new Set()
  for(const choice of await topic.locator("option").evaluateAll(options=>options.map(o=>o.value).filter(Boolean))){
    await topic.selectOption(choice)
    assert.match(await matches.textContent(),/^[1-9]\d* of /,choice)
    assert.notEqual(await matches.textContent(),all+" of "+all)
    assert.equal(new URL(page.url()).searchParams.get("topic"),choice)
    for(const id of await shown())reached.add(id)
  }
  // A card that no topic family lists disappears under every topic choice,
  // as Overlapping peaks (studio-area_plot) did.
  assert.deepEqual(everyCard.filter(id=>!reached.has(id)),[],"cards hidden under every topic")
  await topic.selectOption("linked")
  await search.fill("stations")
  assert.equal(await matches.textContent(),"1 of "+all)
  assert.ok(await page.locator('a[href="/studio#station_shift"]').isVisible())
  await search.fill("buoy dissolved oxygen")
  assert.equal(await matches.textContent(),"1 of "+all)
  assert.ok(await page.locator('a[href="/buoys"]').isVisible())
  await search.fill("tide clock alignment")
  assert.equal(await matches.textContent(),"1 of "+all)
  assert.ok(await page.locator('a[href="/gauges"]').isVisible())
  await search.fill("ellipse")
  assert.ok(await page.locator('a[href="/stream"]').isVisible())
  await topic.selectOption("maps")
  await search.fill("lunar")
  assert.ok(await page.locator('a[href="/atlas#moon"]').isVisible())
  assert.ok(await page.locator('a[href="/studio#lunar_range"]').isVisible())
  await page.reload()
  assert.equal(await topic.inputValue(),"maps")
  assert.equal(await search.inputValue(),"lunar")
  await page.getByRole("navigation",{name:"Gallery"}).getByRole("link",{name:"Projects"}).click()
  assert.equal(new URL(page.url()).hash,"#projects")
  assert.equal(new URL(page.url()).search,"")
  assert.equal(await matches.textContent(),all+" of "+all)
  await topic.selectOption("cargo")
  await search.fill("iris")
  assert.ok(await page.locator('a[href="/studio#iris_row"]').isVisible())
  assert.ok(await page.locator('a[href="/studio#petals"]').isHidden())
  await search.press("Escape")
  assert.equal(await topic.inputValue(),"")
  await search.fill("SPIRAL  disk")
  assert.equal(await matches.textContent(), "1 of " + all)
  assert.ok(await page.getByRole("link", {name: /spiral arms/i}).isVisible())
  assert.ok(await page.locator("#charts").isHidden())
  await page.reload()
  assert.equal(await search.inputValue(), "SPIRAL  disk")
  await search.fill("missing-example")
  assert.match(await matches.textContent(), /No matches/)
  await page.getByRole("button", {name:"Clear", exact:true}).click()
  assert.equal(await page.evaluate(() => document.activeElement.id), "find")
  assert.equal(new URL(page.url()).search, "")
  await search.fill("iris 3D")
  assert.ok(await page.getByRole("link", {name: /Iris measurements in 3D/}).isVisible())
  await search.press("Escape")
  assert.equal(await matches.textContent(), all + " of " + all)
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=document.documentElement.clientWidth),"horizontal overflow at 390px")

  assert.deepEqual(requests.filter(path=>/\.(?:js|viz|wasm)$/.test(path)),[],"search and filters should not fetch the compiler")
  const links = await page.locator("main a[href], footer a[href]").evaluateAll(
    elements => elements.map(element => element.getAttribute("href")),
  )
  const studio = links.filter(href => href.startsWith("/studio#")).map(href => href.split("#")[1]).sort()
  assert.equal(new Set(studio).size, studio.length)
  const atlas = links.filter(href => href.startsWith("/atlas")).sort()
  assert.deepEqual(atlas, ["/atlas", "/atlas#launch", "/atlas#local", "/atlas#match", "/atlas#moon", "/atlas#orbit", "/atlas#placement"])
  for (const destination of ["/atlas", "/volume", "/stream", "/flow", "/motion", "/buoys", "/gauges", "/signal", "/studio", "/instruments", "/proof", "/plan", "/data/normalized.arrows"]) {
    assert.ok(links.some(href => href.split("#")[0] === destination), destination)
    assert.ok((await page.request.head(origin + destination)).ok(), destination)
  }

  const images = page.locator("main img")
  assert.equal(await images.first().getAttribute("fetchpriority"), "high")
  for (const preview of (await images.all()).slice(1)) {
    assert.equal(await preview.getAttribute("loading"), "lazy")
    assert.ok(Number(await preview.getAttribute("width")) > 0)
    assert.ok(Number(await preview.getAttribute("height")) > 0)
    await preview.scrollIntoViewIfNeeded()
    await preview.evaluate(image => image.decode())
  }

  await page.getByRole("navigation",{name:"Gallery"}).getByRole("link",{name:"Library", exact:true}).click()
  await page.waitForFunction(()=>!document.getElementById("definition").disabled)
  assert.equal(await page.inputValue("#definition"),"charts::spiral")
  assert.equal(requests.filter(p=>p==="/viz.wasm").length,1,"the catalogue loads the compiler once")
  const charts = await page.locator('#definition optgroup[label="std::charts"] option').evaluateAll(
    options=>options.map(option=>option.value))
  assert.ok(charts.length>=16)
  for(const chart of charts){
    await page.selectOption("#definition",chart)
    const route=await page.getAttribute("#definition-open","href")
    assert.ok(route&&studio.includes(route.split("#")[1]),chart)
    assert.match(await page.textContent("#definition-identity"),/^[0-9a-f]{64}$/)
    assert.ok(await page.textContent("#definition-fields"))
  }
  const functions=await page.locator('#definition optgroup:not([label="std::charts"]) option').evaluateAll(options=>options.map(o=>o.value))
  assert.ok(functions.length>=25)
  const probe=page.locator("#definition-result")
  for(const name of functions){
    await page.selectOption("#definition",name)
    await page.waitForFunction(selected=>!document.querySelector("#definition-body").hidden&&document.querySelector("#definition").value===selected,name)
    assert.match(await probe.textContent(),/interpreter and Wasm agree/,name+": "+await probe.textContent())
    if(!/^(direct|migration|statistics|atlas)::/.test(name))
      assert.ok(await page.locator("#definition-routes a").count()>0,"No study for "+name)
  }
  const scenes=()=>page.locator("#definition-routes a").evaluateAll(links=>links.map(a=>a.getAttribute("href")))
  for(const [fn,route] of [["gyre_u","/flow"],["cell_v","/flow#cell"]]){
    await page.selectOption("#definition","flow::"+fn)
    assert.deepEqual(new Set(await scenes()),new Set(fn==="gyre_u"?[route,"/studio#flow_speed"]:[route]))
    assert.ok(await page.locator("#definition-scenes").isVisible())
  }
  await page.selectOption("#definition","flow::flow_advance_axis")
  assert.deepEqual(new Set(await scenes()),new Set(["/flow","/flow#cell","/studio#flow_speed"]))
  await page.selectOption("#definition","stats::pearson_from_centered")
  assert.deepEqual(await scenes(),["/signal"])
  for(const helper of ["isoline_fraction","isoline_determinant"]){
    await page.selectOption("#definition","geometry::"+helper)
    assert.deepEqual(new Set(await scenes()),new Set(["/volume","/volume#strata"]))
  }
  for(const helper of ["level_crossing","surface_lighting"]){
    await page.selectOption("#definition","geometry::"+helper)
    assert.deepEqual(new Set(await scenes()),new Set(["/volume#plume-surface","/volume#strata-surface"]))
  }
  for(const [operation,answer,route] of [["cartesian",22,"/studio#faceted_bands"],["spatial",21,"/studio#basin_path"]]){
    await page.selectOption("#definition","viz::"+operation+"_domain_endpoint")
    assert.ok((await scenes()).includes(route))
    assert.ok((await probe.textContent()).startsWith(answer+" · interpreter and Wasm agree"))
  }
  for(const [fn,route] of [["sd","summary"],["se","mean_error"]]){
    await page.selectOption("#definition","stats::sample_"+fn+"_from_norm")
    assert.ok((await scenes()).includes("/studio#"+route))
    assert.match(await probe.textContent(),/interpreter and Wasm agree/)
    await page.locator('#argument-list [name=n]').fill("1")
    await page.getByRole("button",{name:"Run both"}).click()
    assert.match(await probe.textContent(),/E_REQUIRES/)
  }
  await page.selectOption("#definition","stats::type7_interpolate")
  assert.deepEqual(await scenes(),["/studio#percentiles","/studio#quartiles"])
  assert.match(await probe.textContent(),/^0 · interpreter and Wasm agree/)
  await page.locator('#argument-list [name=opposite_sign]').selectOption("false")
  await page.getByRole("button",{name:"Run both"}).click()
  assert.match(await probe.textContent(),/E_REQUIRES/)
  await page.selectOption("#definition","stats::clamp_i64")
  assert.ok((await scenes()).includes("/studio#latency_classes"))
  await page.locator('#argument-list [name=x]').fill("9223372036854775807")
  await page.locator('#argument-list [name=high]').fill("9223372036854775807")
  await page.getByRole("button",{name:"Run both"}).click()
  assert.match(await probe.textContent(),/^9223372036854775807 /)
  await page.locator('#argument-list [name=low]').fill("9223372036854775808")
  await page.getByRole("button",{name:"Run both"}).click()
  assert.match(await probe.textContent(),/64-bit range/)
  await page.locator('#argument-list [name=low]').fill("1")
  await page.locator('#argument-list [name=high]').fill("0")
  await page.getByRole("button",{name:"Run both"}).click()
  assert.match(await probe.textContent(),/E_REQUIRES/)
  assert.ok(await page.evaluate(()=>document.body.scrollWidth<=innerWidth))
  await page.selectOption("#definition","charts::braid")
  await page.locator("#definition-calls").getByRole("button",{name:"linked_bin",exact:true}).click()
  assert.equal(await page.inputValue("#definition"),"links::linked_bin")
  assert.ok(await page.locator("#definition-open").isHidden())
  assert.deepEqual(await scenes(),["/studio#braid","/architecture#trace","/studio#spiral","/stream"])
  assert.ok(await page.locator("#definition-uses").getByRole("button",{name:"braid",exact:true}).isVisible())
  const [linkedBin]=await Promise.all([page.waitForEvent("download"),page.click("#definition-save")])
  assert.equal(linkedBin.suggestedFilename(),"linked_bin.viz")
  assert.match(await readFile(await linkedBin.path(),"utf8"),/kernel linked_bin/)
  await page.reload()
  await page.waitForFunction(()=>document.getElementById("definition").value==="links::linked_bin")
  await page.getByRole("link", {name: /flower measurements/i}).click()
  await page.waitForFunction(() => document.querySelector("#statusText")?.textContent.startsWith("Checked summary"))
  assert.equal(new URL(page.url()).hash, "#summary")
  const samples = await page.locator("#nav [data-sample]").evaluateAll(buttons => buttons.map(button => button.dataset.sample).sort())
  await page.goto(origin + "/atlas#moon")
  await page.waitForFunction(() => window.vizAtlas?.state.body === "moon")
  const bodies = await page.locator("[data-body]").evaluateAll(buttons => buttons.map(button => button.dataset.body))
  assert.deepEqual(atlas, [...bodies.map(body => body === "earth" ? "/atlas" : "/atlas#" + body),"/atlas#placement"].sort())
  assert.equal(await page.getByRole("button", {name: "Moon", exact: true}).getAttribute("aria-pressed"), "true")

  // Compiler links from the gallery open the same program in the playground.
  await page.goto(origin + "/examples#compiler")
  await page.waitForURL(origin + "/playground.html?program=normalize")
  const source = page.getByRole("textbox", {name: "normalize.viz"})
  const status = page.getByRole("status")
  const save = page.locator("#save")
  await page.waitForFunction(() => document.querySelector("#status").textContent.startsWith("Checked"))
  const original = await source.inputValue()
  await page.getByRole("button", {name: "Compile", exact: true}).click()
  assert.ok(await save.isEnabled())
  await source.fill("chart invalid(){missing reject;}")
  await source.press("Control+Enter")
  assert.match(await status.textContent(), /E_/)
  assert.ok(await save.isDisabled())
  await source.fill(original)
  await source.press("Control+Enter")
  await page.getByRole("button", {name: "Run", exact: true}).click()
  assert.match(await status.textContent(), /0\.375/)
  await page.getByRole("button", {name: "Compile", exact: true}).click()
  assert.match(await page.locator("#shader").textContent(), /@compute/)
  const [download] = await Promise.all([page.waitForEvent("download"), save.click()])
  assert.equal(download.suggestedFilename(), "normalize.wasm")
  assert.deepEqual([...((await readFile(await download.path())).subarray(0, 4))], [0, 97, 115, 109])
  assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=document.documentElement.clientWidth),"horizontal overflow at 390px")
  assert.deepEqual(errors, [])
  assert.deepEqual(studio, [...samples,"compare","station_shift"].sort(), "gallery should link once to every Studio sample and comparison")
  console.log("Gallery navigation, Studio routes, preview loading, playground compiler, downloads and mobile layout passed")
} finally {
  if (browser) await browser.close()
  if (server.exitCode === null && server.signalCode === null) {
    server.kill()
    await once(server, "exit")
  }
}
