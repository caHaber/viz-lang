// Requires a CLI and a browser bundle from the same checker build.
import assert from "node:assert/strict"
import {spawnSync} from "node:child_process"
import {copyFileSync, mkdtempSync, readFileSync, writeFileSync} from "node:fs"
import {join, resolve} from "node:path"
import {fileURLToPath, pathToFileURL} from "node:url"
import {createRuntime} from "../web/engine.js"
import {launchChrome} from "./chrome.mjs"

const root = fileURLToPath(new URL("../../", import.meta.url))
const bundle = resolve(process.env.VIZ_COMPARISON_BUNDLE ?? join(root, "target/viz/viz-lang-Studio.html"))
const executable = resolve(process.env.VIZ_BIN ?? join(root, "target/debug/viz"))
const scratch = mkdtempSync(join(root, "target/comparison-revision-test-"))
const original = join(root, "examples/statistics/multiview.viz")
const requirementsPath = join(root, "examples/statistics/multiview-requirements.json")
const fixture = JSON.parse(readFileSync(requirementsPath, "utf8"))
const name = "station_shift"
function command(db, args, input, code) {
  const result = spawnSync(executable, ["--db", join(scratch, db), ...args], {
    input: input === undefined ? undefined : JSON.stringify(input), encoding: "utf8",
  })
  if (code) {
    assert.notEqual(result.status, 0)
    assert.equal(JSON.parse(result.stderr).code, code, result.stderr)
    return
  }
  assert.equal(result.status, 0, result.stderr)
  return JSON.parse(result.stdout)
}
const native = (args, input, code) => command("project.sqlite", args, input, code)
const readPacket = () => native(["compare-db", name])
const titleEdit = (packet, chart, value) => ({base: packet.revision, fields: {
  [chart]: [{id: "presentation/title", hash: packet.fields[chart].find(f => f.id === "presentation/title").hash, value}],
}})
native(["init", original])
native(["apply", requirementsPath])
const base = readPacket()
assert.equal(base.chart_requirements?.length, 2, "CLI packets must include ordered chart requirements")
const runtime = await createRuntime(readFileSync(join(bundle, "../viz.wasm")), {compute: "wasm"})
assert.equal(runtime.compiler.check(base.source).checker, base.checker, "Build the CLI and Wasm with identical checker sources")
runtime.destroy()

native(["apply", "-"], titleEdit(base, "afternoon", "Evening stations"))
const candidate = readPacket()
copyFileSync(join(scratch, "project.sqlite"), join(scratch, "inspected-revision.sqlite"))
assert.deepEqual(candidate.chart_requirements, base.chart_requirements)
native(["apply", "-"], titleEdit(candidate, "morning", "Peer morning edit"))
const stale = readPacket()
const sourceRows = fixture.comparison_fixtures[name].spec.left.rows
native(["apply", "-"], {
  base: stale.revision, mode: "requirements", reason: "Pin morning scale labels",
  visual_rules: {morning_axes: {chart: "morning", rows: sourceRows.map(r => [r.distance,r.temperature]),
    kind: "scatter", units: ["km", "C", ""]}},
})
const changedPolicy = readPacket()
assert.notDeepEqual(changedPolicy.chart_requirements, stale.chart_requirements)
assert.equal(changedPolicy.evidence.fixture, stale.evidence.fixture)

// A different database can reuse exactly the same comparison and chart names.
const otherSource = join(scratch, "other.viz")
writeFileSync(otherSource, readFileSync(original, "utf8").replaceAll('"km"', '"mi"'))
const otherFixture = structuredClone(fixture)
const other = otherFixture.comparison_fixtures[name]
other.units[0] = "mi"
other.keys = other.keys.map(key => key === "bay" ? "arch" : key).sort()
for (const side of [other.spec.left, other.spec.right]) {
  for (const row of side.rows) if (row[side.key] === "bay") row[side.key] = "arch"
}
const independent = (args, input) => command("different-project.sqlite", args, input)
independent(["init", otherSource])
independent(["apply", "-"], otherFixture)
const unrelatedBase = independent(["compare-db", name])
independent(["apply", "-"], titleEdit(unrelatedBase, "afternoon", "Independent peer"))
const unrelated = independent(["compare-db", name])

const browser = await launchChrome()
const cases = []
const packetFile = value => ({name: "comparison.json", mimeType: "application/json", buffer: Buffer.from(JSON.stringify(value))})
const title = page => page.locator('#compareFields [data-chart="morning"] [data-field="presentation/title"]')
const find = (page, item) => page.locator("#compare" + item)
const openFile = (page, packet) => find(page, "File").setInputFiles(packetFile(packet))
const ready = (page, revision) => page.waitForFunction(revision =>
  document.querySelector("#compareTitle").textContent.endsWith("revision " + revision), revision)
async function open(mobile) {
  const page = await browser.newPage({
    viewport:{width:mobile?390:1280,height:875}, hasTouch:mobile, isMobile:mobile,
  })
  page.setDefaultTimeout(15_000)
  page.on("pageerror", error => cases.push(error.message))
  await page.addInitScript(() => Object.defineProperty(navigator, "gpu", {value: undefined}))
  await page.goto(pathToFileURL(bundle).href + "#compare")
  await find(page, "File").waitFor()
  await page.waitForFunction(() => document.querySelector("#compareDialog").getAttribute("aria-busy") === "false")
  return page
}
async function propose(page, value) {
  await find(page,"EditSummary").press("Enter")
  await title(page).fill(value)
  await find(page,"Preview").press("Enter")
  assert.equal(await find(page,"SavePatch").isEnabled(), true)
}
async function review(page, packet) {
  await openFile(page, packet)
  await find(page,"RevisionReview").waitFor()
  assert.equal(await find(page,"SavePatch").isDisabled(), true)
  assert.equal(await find(page,"Preview").isDisabled(), true)
  assert.equal(await find(page,"RevisionTitle").evaluate(el => el === document.activeElement), true)
}
async function closeReview(page, mobile = false) {
  const keep = find(page,"KeepRevision")
  if (mobile) await keep.tap()
  else await keep.press("Enter")
  assert.equal(await find(page,"RevisionReview").isVisible(), false)
  assert.equal(await find(page,"SavePatch").isDisabled(), true)
}

try {
  const desktop = await open(false)
  await openFile(desktop, base)
  await ready(desktop, base.revision)
  await propose(desktop, "Private morning draft")
  await review(desktop, candidate)
  assert.equal(await find(desktop,"AcceptRevision").isEnabled(), true)
  assert.equal(await find(desktop,"LeftTitle").textContent(),"Morning stations")
  const audit = await find(desktop,"RevisionDetails").textContent()
  assert.ok(audit.includes(base.evidence.definitions[1]))
  assert.ok(audit.includes(candidate.evidence.definitions[1]))
  assert.ok(audit.includes(base.fields.morning.find(f => f.id === "presentation/title").hash))
  assert.ok(audit.includes(base.chart_requirements[0]))
  assert.ok(audit.includes("Evening stations"))
  await find(desktop,"AcceptRevision").press("Enter")
  await ready(desktop, candidate.revision)
  assert.equal(await title(desktop).inputValue(), "Private morning draft")
  assert.equal(await find(desktop,"SavePatch").isDisabled(), true)
  assert.equal(await find(desktop,"Preview").evaluate(el => el === document.activeElement), true)
  await find(desktop,"Preview").press("Enter")
  assert.equal(await find(desktop,"RightTitle").textContent(), "Evening stations")
  assert.equal(await find(desktop,"LeftTitle").textContent(), "Private morning draft")
  const [download] = await Promise.all([desktop.waitForEvent("download"),find(desktop,"SavePatch").press("Enter")])
  const patch = JSON.parse(readFileSync(await download.path()))
  assert.equal(patch.base, candidate.revision)
  assert.deepEqual(patch.comparison.before,candidate.evidence.definitions)
  assert.deepEqual(patch.comparison.chart_requirements,candidate.chart_requirements)
  const preview = command("inspected-revision.sqlite",["preview","-"],patch)
  assert.deepEqual(preview.comparison_transition.checked_after,patch.comparison.after)
  assert.equal(command("inspected-revision.sqlite",["history"]).length,candidate.revision)
  // A later head changed the edited chart and requirements.
  native(["preview","-"],patch,"E_STALE")
  assert.equal(native(["history"]).length, changedPolicy.revision, "Studio has no publication authority")
  await find(desktop,"Study").selectOption("local-1")
  await ready(desktop, base.revision)
  await find(desktop,"EditSummary").press("Enter")
  assert.equal(await title(desktop).inputValue(),"Private morning draft")
  assert.equal(await find(desktop,"SavePatch").isDisabled(),true)
  await desktop.close()

  const phone = await open(true)
  await openFile(phone, base)
  await ready(phone, base.revision)
  await propose(phone, "Phone morning draft")
  await review(phone, stale)
  assert.equal(await find(phone,"AcceptRevision").isDisabled(),true)
  assert.match(await find(phone,"RevisionConflicts").textContent(), /presentation\/title is stale/)
  await closeReview(phone, true)
  assert.equal(await title(phone).inputValue(),"Phone morning draft")
  const yField = find(phone,"Fields").locator('[data-chart="morning"] [data-field="marks/0/y"]')
  await title(phone).fill("Morning stations")
  await yField.fill("temperature + 0.25")
  await review(phone, stale)
  assert.match(await find(phone,"RevisionConflicts").textContent(),/edited definition changed/)
  assert.doesNotMatch(await find(phone,"RevisionConflicts").textContent(),/marks\/0\/y is stale/)
  await closeReview(phone,true)
  await yField.fill("temperature")
  await title(phone).fill("Phone morning draft")
  await review(phone, unrelated)
  const difference = await find(phone,"RevisionConflicts").textContent()
  assert.match(difference,/Unit tokens changed/)
  assert.match(difference,/set of pinned keys changed/)
  assert.match(difference,/Left dataset changed/)
  assert.match(await find(phone,"RevisionDetails").textContent(),/Keys only in each revision.*bay.*arch/)
  assert.equal(await find(phone,"AcceptRevision").isDisabled(),true)
  await find(phone,"OpenSeparate").tap()
  await ready(phone, unrelated.revision)
  await find(phone,"EditSummary").tap()
  assert.equal(await title(phone).inputValue(),"Morning stations")
  assert.equal(await find(phone,"SavePatch").isDisabled(),true)
  if(await find(phone,"Setup").getAttribute("open")===null)await find(phone,"SetupSummary").press("Enter")
  await find(phone,"Study").selectOption("local-1")
  await ready(phone, base.revision)
  await find(phone,"EditSummary").tap()
  assert.equal(await title(phone).inputValue(),"Phone morning draft")
  await review(phone, {...candidate,chart_requirements:undefined})
  assert.match(await find(phone,"RevisionConflicts").textContent(),/Both packets must include native chart requirements/)
  await closeReview(phone,true)
  await review(phone,{...candidate,revision:base.revision})
  assert.match(await find(phone,"RevisionConflicts").textContent(),/candidate revision must be newer/)
  await closeReview(phone,true)
  await review(phone,changedPolicy)
  assert.match(await find(phone,"RevisionConflicts").textContent(),/Left chart requirements changed/)
  assert.ok(await find(phone,"Dialog").evaluate(el=>el.scrollWidth<=el.clientWidth))
  await closeReview(phone,true)
  await review(phone,candidate)
  await find(phone,"AcceptRevision").tap()
  await ready(phone,candidate.revision)
  assert.equal(await title(phone).inputValue(),"Phone morning draft")
  assert.equal(await find(phone,"SavePatch").isDisabled(),true)
  await find(phone,"Preview").tap()
  assert.equal(await find(phone,"SavePatch").isEnabled(),true)
  assert.deepEqual(cases,[])
  console.log("Comparison revision review, exact export and conflict retention passed on desktop and touch")
} finally {
  await browser.close()
}
