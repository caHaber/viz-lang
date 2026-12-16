import assert from "node:assert/strict"
import {spawn} from "node:child_process"
import {once} from "node:events"
import {readFileSync} from "node:fs"
import {resolve} from "node:path"
import {fileURLToPath, pathToFileURL} from "node:url"
import {launchChrome} from "./chrome.mjs"

const root = process.env.VIZ_FLIGHT_ROOT ?
  pathToFileURL(resolve(process.env.VIZ_FLIGHT_ROOT) + "/") : new URL("../../", import.meta.url)
const server = spawn(process.execPath, ["viz/serve.mjs"], {
  cwd: fileURLToPath(root), env: {...process.env, PORT: "0"}, stdio: ["ignore", "pipe", "inherit"]
})
let browser
const origin = await new Promise((done, fail) => {
  let text = ""
  server.stdout.on("data", chunk => {
    text += chunk
    const address = text.match(/http:\/\/127\.0\.0\.1:\d+/)?.[0]
    if (address) done(address)
  })
  server.once("error", fail)
  server.once("exit", code => fail(Error("Flight test server exited with status " + code)))
})
const bundled = name => new URL("target/viz/viz-lang-" + name + ".html", root)
const checkFit = async page => assert.ok(await page.evaluate(() =>
  document.documentElement.scrollWidth <= innerWidth), "flight controls overflow the viewport")
const asUrl = address => new URL(address)
async function instruments(page, which, fraction) {
  await page.locator(`.workspace[data-ready="true"][data-scene="${which}"]`).waitFor()
  if (fraction !== undefined) {
    assert.equal(await page.locator("#timeline").inputValue(), String(Math.round(fraction * 1000)))
    assert.equal(Number(asUrl(await page.locator("#flightStudy").evaluate(a => a.href)).searchParams.get("t")), fraction)
  }
  await checkFit(page)
}
async function studio(page, name, marks) {
  await page.waitForFunction(name => document.getElementById("statusText").textContent.startsWith("Checked " + name + " · "), name)
  await page.waitForFunction(marks => document.getElementById("counts").textContent.startsWith(marks + " marks"), marks)
  await page.locator("#instrumentLinks").waitFor()
  await checkFit(page)
}
async function linkFraction(page, selector) {
  return Number(asUrl(await page.locator(selector).evaluate(a => a.href)).searchParams.get("t"))
}
async function open(mobile = false) {
  const page = await browser.newPage({
    viewport: mobile ? {width: 390, height: 844} : {width: 1366, height: 900},
    hasTouch: mobile,
    isMobile: mobile,
  })
  page.setDefaultTimeout(15_000)
  await page.addInitScript(() => Object.defineProperty(navigator, "gpu", {value: undefined}))
  return page
}

try {
  browser = await launchChrome()
  const desktop = await open()
  const fraction = 0.426789
  await desktop.goto(origin + "/instruments?t=" + fraction)
  await instruments(desktop, "coastal", fraction)
  await desktop.locator("#flightStudy").press("Enter")
  await studio(desktop, "coastal_speed", 68)
  assert.match(await desktop.textContent("#flightRecordDetails"), /197\.18 s \(interpolated\).*m\/s airspeed.*m\/s wind.*m above origin/)
  assert.equal(await linkFraction(desktop, "#toInstruments"), fraction)
  await desktop.locator("#plot canvas[role=img]").press("ArrowRight")
  assert.equal(await linkFraction(desktop, "#toInstruments"), 210 / 462)
  await desktop.locator("#flightRecord").press("End")
  assert.match(await desktop.textContent("#flightRecordDetails"), /^462 s .*64\.04 m\/s airspeed.*697\.67 m above origin/)
  await desktop.locator("#toInstruments").press("Enter")
  await instruments(desktop, "coastal", 1)

  await desktop.goto(origin + "/studio#coastal_speed")
  await studio(desktop, "coastal_speed", 68)
  const source = await desktop.locator("#editor").inputValue()
  await desktop.locator("#editor").fill(source + "\n// private draft")
  assert.equal(await desktop.locator("#instrumentLinks").isVisible(), false)
  assert.equal(await desktop.locator("#toInstruments").getAttribute("href"), null)
  await desktop.locator("#reset").press("Enter")
  await studio(desktop, "coastal_speed", 68)

  for (const query of ["?t=-0.1", "?t=.2&t=.7"]) {
    await desktop.goto(origin + "/instruments" + query + "#basin")
    await instruments(desktop, "basin", .43)
    assert.equal(asUrl(desktop.url()).search, "")
    await desktop.goto(origin + "/studio" + query + "#basin_path")
    await studio(desktop, "basin_path", 13)
    assert.equal(asUrl(desktop.url()).search, "")
    assert.equal(await linkFraction(desktop, "#toInstruments"), 0)
  }
  await desktop.close()

  const phone = await open(true)
  const start = 17.5 / 420
  await phone.goto(origin + "/instruments?t=" + start + "#basin")
  await instruments(phone, "basin", start)
  await phone.locator("#timeline").press("End")
  await phone.locator("#reset").tap()
  await instruments(phone, "basin", start)
  assert.match(await phone.textContent("#trackPosition"), /^-1,975 m E · -3,550 m N$/)
  await phone.locator("#flightStudy").tap()
  await studio(phone, "basin_path", 13)
  assert.equal(await linkFraction(phone, "#toInstruments"), start)
  assert.match(await phone.textContent("#flightRecordDetails"), /^17\.5 s \(interpolated\) · -1,975 m E · -3,550 m N · 880 m above origin$/)
  const slider = phone.locator("#flightRecord")
  await slider.scrollIntoViewIfNeeded()
  const rect = await slider.boundingBox()
  await phone.touchscreen.tap(rect.x + rect.width * .75, rect.y + rect.height / 2)
  const selected = await linkFraction(phone, "#toInstruments")
  assert.ok(selected > .5 && selected < 1, "touch picks a new authored instant")
  await phone.locator("#toInstruments").tap()
  await instruments(phone, "basin", selected)
  const local = JSON.parse(readFileSync(new URL("viz/examples/aircraft/basin.json",root)))
  local.title = "Private flight marker"
  await phone.locator("#flightFile").setInputFiles({
    name: "private-flight.json", mimeType: "application/json", buffer: Buffer.from(JSON.stringify(local)),
  })
  await instruments(phone, "local")
  assert.equal(asUrl(phone.url()).search, "")
  assert.equal(await phone.locator("#flightStudy").getAttribute("href"), null)
  assert.match(await phone.textContent("#flightTitle"), /Private flight marker/)
  await phone.locator("#flightScenario").selectOption("basin")
  await instruments(phone, "basin", .43)

  const hosted = "https://flight.test/project/"
  await phone.route(hosted + "viz-lang-*.html*", route => {
    const name = new URL(route.request().url()).pathname.split("/").at(-1)
    return route.fulfill({path: fileURLToPath(new URL(name, bundled("Instruments"))), contentType: "text/html"})
  })
  await phone.goto(hosted + "viz-lang-Instruments.html?t=.5#basin")
  await instruments(phone, "basin", .5)
  await phone.locator("#flightStudy").tap()
  await studio(phone, "basin_path", 13)
  assert.equal(phone.url(), hosted + "viz-lang-Studio.html?t=0.5#basin_path")
  await phone.locator("#toInstruments").tap()
  await instruments(phone, "basin", .5)
  assert.equal(phone.url(), hosted + "viz-lang-Instruments.html?t=0.5#basin")

  await phone.goto(bundled("Instruments").href + "?t=.5#basin")
  await instruments(phone, "basin", .5)
  await phone.locator("#flightStudy").tap()
  await studio(phone, "basin_path", 13)
  assert.equal(asUrl(phone.url()).protocol, "file:")
  assert.equal(await linkFraction(phone, "#toInstruments"), .5)
  await phone.locator("#toInstruments").tap()
  await instruments(phone, "basin", .5)
  assert.equal(asUrl(phone.url()).protocol, "file:")
  console.log("Flight chart links passed on desktop, touch, Pages subpath and adjacent standalone files")
} finally {
  await browser?.close()
  const exited = once(server, "exit")
  server.kill()
  await exited
}
