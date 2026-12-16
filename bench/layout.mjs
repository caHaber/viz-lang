// Paired end-to-end Wasm layout timing. No browser, GPU or Cargo build.
import assert from "node:assert/strict"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import {cpus, release} from "node:os"
import {createRuntime} from "../viz/web/engine.js"

const baselinePath = process.env.VIZ_LAYOUT_BASELINE || "target/bench/layout-before.wasm"
const argumentsList = process.argv.slice(2)
const retainedMode = argumentsList[0] === "--retained"
const candidatePaths = retainedMode ? argumentsList.slice(1) : argumentsList
if (!candidatePaths.length || retainedMode && candidatePaths.length !== 1) {
  console.error("Usage: node bench/layout.mjs CANDIDATE.wasm [OTHER_CANDIDATE.wasm ...]")
  console.error("   or: node bench/layout.mjs --retained BUILD.wasm")
  process.exit(2)
}
const samples = Number(process.env.VIZ_LAYOUT_SAMPLES || 31)
assert.ok(Number.isSafeInteger(samples) && samples >= 5 && samples <= 201,
  "VIZ_LAYOUT_SAMPLES must be an integer from 5 to 201")
const warmups = 6
const encoder = new TextEncoder()
const decoder = new TextDecoder()
const geometryKeys = ["triangles", "lines", "dots"]
const hash = value => createHash("sha256").update(value).digest("hex")
const viewBytes = value => new Uint8Array(value.buffer, value.byteOffset, value.byteLength)
const histogramBins = 32

function histogramInput() {
  const epsilon = 2 ** -20
  const values = [-2, 2]
  for (let edge = 1; edge < histogramBins; edge++) {
    const boundary = -2 + edge / 8
    values.push(boundary - epsilon, boundary, boundary + epsilon)
  }
  for (let i = values.length; i < 4096; i++) {
    const slot = (i * 53 + (i >> 5) ** 2) % histogramBins
    values.push(-2 + slot / 8 + (i % 4 + 1) / 64)
  }
  return Float32Array.from(values)
}

function spatialInput(rows) {
  const positions = new Float32Array(3 * rows)
  for (let i = 0; i < rows; i++) {
    positions[3 * i] = (i - 750) / 128
    positions[3 * i + 1] = (i % 257 - 128) / 32
    positions[3 * i + 2] = (i * 41 % 353 - 176) / 128
  }
  return positions
}

function spatialWorkload(mark, rows) {
  return {
    name: mark + "_probe", columns: ["x", "y", "z"], axes: ["East", "North", "Up"],
    values: spatialInput(rows), width: 960, height: 560, spatial: true,
    source: `pub chart ${mark}_probe(x: f64, y: f64, z: f64) {
      axes "East", "North", "Up";
      missing reject;
      rows |> ${mark}(x, y, z) as "Positions";
    }`,
  }
}
const workloads = [{
  name: "histogram_probe", columns: ["value"], axes: ["Value", "Count"],
  values: histogramInput(), width: 800, height: 480, spatial: false,
  source: `pub chart histogram_probe(value: f64) {
    axes "Value", "Count";
    missing reject;
    bins ${histogramBins};
    rows |> histogram(value);
  }`,
}, spatialWorkload("line3d", 1024), spatialWorkload("scatter3d", 768)]

async function artifact(path) {
  const bytes = readFileSync(path)
  return {path, bytes: bytes.length, sha256: hash(bytes), module: await WebAssembly.compile(bytes)}
}
function artifactInfo({path, bytes, sha256}) {
  return {path, bytes, sha256}
}

async function prepare(runtime, workload) {
  const {columns, values, source, name} = workload
  const table = runtime.table(columns, values)
  try {
    const {execution, ...chart} = await runtime.prepareTable(source, name, table, {resident: false})
    assert.equal(execution.target, "Wasm")
    assert.equal(execution.input.format, "Typed buffer")
    assert.equal(execution.input.rows, values.length / columns.length)
    assert.equal(execution.input.bytes, values.byteLength)
    assert.equal(execution.input.precision, "f32")
    const request = {op: "layout", chart, width: workload.width, height: workload.height}
    const run = () => runtime.layout(chart, workload.width, workload.height)
    return {chart, id: execution.id, request, run, memoryBytes: runtime.memoryBytes()}
  } finally {
    table.destroy()
  }
}

function numbersEqual(actual, expected, location) {
  assert.equal(actual.length, expected.length, location + " length differs")
  for (let i = 0; i < actual.length; i++) {
    if (!Object.is(actual[i], expected[i])) {
      assert.fail(`${location}[${i}] differs: baseline ${expected[i]}, candidate ${actual[i]}`)
    }
  }
}

function assertComparable(other, before, location) {
  assert.equal(other.spatial, before.spatial, location + " spatial flag differs")
  assert.deepEqual(other.ranges, before.ranges, location + " axis ranges differ")
  assert.equal(other.labels.length, before.labels.length, location + " label count differs")
  for (const [index, label] of other.labels.entries()) {
    assert.deepEqual(label, before.labels[index], `${location} label ${index} differs`)
  }
  assert.equal(other.hits.length, before.hits.length, location + " hit count differs")
  for (const [index, hit] of other.hits.entries()) {
    assert.deepEqual(hit, before.hits[index], `${location} hit ${index} differs`)
  }
  for (const key of geometryKeys) numbersEqual(other[key], before[key], `${location} ${key}`)
}

function checkFixture(workload, scene) {
  assert.equal(scene.spatial, workload.spatial)
  assert.ok(scene.ranges.flat().every(Number.isFinite), workload.name + " requires finite ranges")
  for (const key of geometryKeys) assert.ok(scene[key].every(Number.isFinite), workload.name + " requires finite " + key)
  for (const axis of workload.axes) {
    assert.ok(scene.labels.some(label => label.strong && label.text === axis), workload.name + " is missing axis " + axis)
  }
  if (workload.spatial) {
    assert.equal(scene.hits.length, workload.values.length / workload.columns.length)
    assert.ok(scene.lines.length > 0, "spatial axes or path must produce line geometry")
    if (workload.name.startsWith("scatter")) assert.equal(scene.dots.length / 5, scene.hits.length)
  } else {
    assert.deepEqual(scene.ranges[0], [-2, 2])
    const counts = Array(histogramBins).fill(0)
    for (const value of workload.values) counts[Math.min(histogramBins - 1, Math.floor((value + 2) * 8))]++
    assert.deepEqual(scene.hits.map(hit => hit.value[1]), counts, "histogram boundary placement differs from the fixture oracle")
    assert.equal(scene.triangles.length / 12, 2 * histogramBins)
  }
}

function geometrySummary(scene) {
  const {spatial, ranges, hits, labels} = scene
  const digest = createHash("sha256").update(JSON.stringify({spatial, ranges, hits, labels}))
  for (const key of geometryKeys) {
    digest.update(key)
    digest.update(viewBytes(scene[key]))
  }
  return {
    sha256: digest.digest("hex"), ranges, hits: hits.length, labels: labels.length,
    triangles: scene.triangles.length / 12, lineSegments: scene.lines.length / 8, dots: scene.dots.length / 5,
    geometryBytes: geometryBytes(scene),
  }
}

function measure(raw) {
  const sorted = raw.slice().sort((a, b) => a - b)
  const quantile = p => +sorted[Math.ceil(p * sorted.length) - 1].toFixed(4)
  return {p50: quantile(.5), p95: quantile(.95), raw: raw.map(n => +n.toFixed(4))}
}

function timed(call) {
  const started = performance.now()
  const result = call()
  const elapsed = performance.now() - started
  assert.notEqual(result, undefined, "benchmark operation must return prepared output")
  return elapsed
}

function serializationControl(request, output) {
  const stringifyRequest = () => encoder.encode(JSON.stringify(request, (_, value) => {
    if (typeof value === "number" && !Number.isFinite(value)) throw Error("Fixture contains a non-finite value")
    return value
  }))
  const {triangles, lines, dots, ...scene} = output
  // The pointer values below stand in for the Wasm buffer offsets. The
  // control models a JSON-only hit response, even for typed-hit builds.
  const response = encoder.encode(JSON.stringify({
    ok: {scene, triangles: [1048576, triangles.length], lines: [2097152, lines.length], dots: [3145728, dots.length]},
  }))
  const parseResponse = () => JSON.parse(decoder.decode(response))
  const copyGeometry = () => geometryKeys.map(key => output[key].slice())
  const cases = {requestEncodeMs: stringifyRequest, responseDecodeMs: parseResponse, geometryCopyMs: copyGeometry}
  const timings = Object.fromEntries(Object.keys(cases).map(key => [key, []]))
  for (let i = -warmups; i < samples; i++) {
    for (const [key, call] of Object.entries(cases)) {
      const ms = timed(call)
      if (i >= 0) timings[key].push(ms)
    }
  }
  return {requestBytes: stringifyRequest().length, approximateResponseJsonBytes: response.length,
    ...Object.fromEntries(Object.entries(timings).map(([key, raw]) => [key, measure(raw)]))}
}

async function compare(baseline, candidate, compareIndex) {
  const builds = [baseline, candidate]
  const runtimes = await Promise.all(builds.map(build => createRuntime(build.module, {compute: "wasm"})))
  try {
    const preflight = []
    // Require comparable results on every workload before collecting timings.
    for (const fixture of workloads) {
      const lanes = await Promise.all(runtimes.map(runtime => prepare(runtime, fixture)))
      const reference = lanes[0].run()
      checkFixture(fixture, reference)
      const location = candidate.path + " / " + fixture.name
      assert.equal(lanes[1].id, lanes[0].id, location + " compiled a different chart")
      assert.equal(hash(JSON.stringify(lanes[1].chart)), hash(JSON.stringify(lanes[0].chart)),
        location + " materialized different chart input")
      assertComparable(lanes[1].run(), reference, location)
      preflight.push({fixture, lanes, reference})
    }
    const reports = []
    for (const [workloadIndex, {fixture, lanes, reference}] of preflight.entries()) {
      const raw = [[], []]
      const memory = lanes.map(lane => lane.memoryBytes)
      for (let i = -warmups; i < samples; i++) {
        const first = (i + warmups + compareIndex + workloadIndex) % 2
        for (const index of [first, 1 - first]) {
          const ms = timed(lanes[index].run)
          memory[index] = Math.max(memory[index], runtimes[index].memoryBytes())
          if (i >= 0) raw[index].push(ms)
        }
      }
      const layout = lanes.map((lane, index) => {
        assertComparable(lane.run(), reference, `${builds[index].path} / ${fixture.name} after timing`)
        return {layoutMs: measure(raw[index]), memoryAfterPrepareBytes: lane.memoryBytes,
          memoryHighWaterBytes: Math.max(memory[index], runtimes[index].memoryBytes())}
      })
      reports.push({
        workload: fixture.name, viewport: [fixture.width, fixture.height], columns: fixture.columns,
        rows: fixture.values.length / fixture.columns.length, bins: fixture.spatial ? null : histogramBins,
        typedBytes: fixture.values.byteLength, typedSha256: hash(viewBytes(fixture.values)),
        chartId: lanes[0].id, chartSourceSha256: hash(fixture.source), result: geometrySummary(reference),
        baseline: layout[0], candidate: layout[1],
        pairedCandidateOverBaseline: measure(raw[1].map((ms, i) => ms / raw[0][i])),
        serializationControl: serializationControl(lanes[0].request, reference),
      })
    }
    return {baseline: artifactInfo(baseline), candidate: artifactInfo(candidate), workloads: reports}
  } finally {
    for (const runtime of runtimes) runtime.destroy()
  }
}

const repeatCounters = ["resize_request_bytes", "resizes", "geometry_copy_bytes", "hit_copy_bytes", "reply_json_bytes"]
const reportDelta = (after, before) => Object.fromEntries(repeatCounters.map(key => [key, (after[key] ?? 0) - (before[key] ?? 0)]))
const geometryBytes = scene => geometryKeys.reduce((total, key) => total + scene[key].byteLength, 0)

async function retainedWorkload(runtime, fixture, workloadIndex) {
  const lane = await prepare(runtime, fixture)
  const initial = [fixture.width, fixture.height]
  const alternate = [fixture.width - 113, fixture.height + 41]
  const regular = (width, height) => runtime.layout(lane.chart, width, height)
  const regularSetupBytes = encoder.encode(JSON.stringify(lane.request)).length
  const retainedSetupBytes = encoder.encode(JSON.stringify({...lane.request, retain: true})).length
  const dimensionBytes = ([width, height]) => String(width).length + String(height).length
  const setupMs = [0, 0]
  let held, ordinaryInitial
  try {
    const setup = [
      () => ordinaryInitial = regular(...initial),
      () => held = runtime.retainLayout(lane.chart, ...initial),
    ]
    const first = workloadIndex % 2
    for (const index of [first, 1 - first]) setupMs[index] = timed(setup[index])
    const retainedInitial = held.scene
    const setupReport = {...held.report()}
    assert.equal(setupReport.closed, false)
    assert.equal(setupReport.resizes, 0)
    assert.equal(setupReport.resize_request_bytes, 0)
    assert.equal(setupReport.setup_request_bytes, retainedSetupBytes,
      "retained setup must account for the full registration request")
    assert.equal(setupReport.geometry_copy_bytes, geometryBytes(retainedInitial))
    assert.ok(setupReport.reply_json_bytes > 0, "retained setup must report reply metadata")
    checkFixture(fixture, ordinaryInitial)
    assertComparable(retainedInitial, ordinaryInitial, fixture.name + " retained setup")
    const originalResult = geometrySummary(ordinaryInitial)

    const ordinaryAlternate = regular(...alternate)
    const retainedAlternate = held.layout(...alternate)
    assertComparable(retainedAlternate, ordinaryAlternate, fixture.name + " alternate viewport")
    assert.notEqual(retainedAlternate, retainedInitial, "retained resize must produce an independent scene")
    for (const key of geometryKeys) {
      if (retainedInitial[key].length && retainedAlternate[key].length) {
        assert.notEqual(retainedAlternate[key].buffer, retainedInitial[key].buffer)
      }
    }
    const alternateResult = geometrySummary(ordinaryAlternate)
    if (!fixture.spatial) assert.notEqual(alternateResult.sha256, originalResult.sha256,
      "the histogram must change geometry at the alternate viewport")
    assert.equal(geometrySummary(retainedInitial).sha256, originalResult.sha256)
    assert.equal(geometrySummary(ordinaryInitial).sha256, originalResult.sha256)
    const preflightReport = {...held.report()}
    assert.equal(preflightReport.resizes, 1)
    assert.ok(preflightReport.resize_request_bytes > 0 &&
      preflightReport.resize_request_bytes < regularSetupBytes)
    assert.equal(preflightReport.geometry_copy_bytes - setupReport.geometry_copy_bytes, geometryBytes(retainedAlternate))
    assert.ok(preflightReport.reply_json_bytes > setupReport.reply_json_bytes)
    assert.throws(() => held.layout(279, 239), /dimensions|layout|width/i)
    assert.deepEqual(held.report(), preflightReport, "a rejected resize must not change the receipt")
    assertComparable(held.scene, retainedAlternate, fixture.name + " after rejected resize")

    const calls = [regular, (width, height) => held.layout(width, height)]
    const raw = [[], []]
    const viewports = []
    let timedStart, regularRepeatBytes = 0, retainedRepeatBytes = 0, timedGeometryBytes = 0
    let memoryHighWaterBytes = runtime.memoryBytes()
    for (let i = 0; i < warmups + samples; i++) {
      if (i === warmups) timedStart = {...held.report()}
      const base = i % 2 ? alternate : initial
      // Alternate larger and smaller widths without reusing a size, including
      // the two preflight requests. This measures layout rather than a cached scene.
      const viewport = [base[0] + Math.floor(i / 2) + 1, base[1]]
      const outputs = []
      const first = (i + workloadIndex) % 2
      for (const index of [first, 1 - first]) {
        const ms = timed(() => outputs[index] = calls[index](...viewport))
        if (i >= warmups) raw[index].push(ms)
      }
      assertComparable(outputs[1], outputs[0], fixture.name + " at " + viewport.join(" × "))
      if (i >= warmups) {
        viewports.push(viewport)
        // The same JSON envelope surrounds the two decimal dimensions on every call.
        regularRepeatBytes += regularSetupBytes + dimensionBytes(viewport) - dimensionBytes(initial)
        retainedRepeatBytes += preflightReport.resize_request_bytes + dimensionBytes(viewport) - dimensionBytes(alternate)
        timedGeometryBytes += geometryBytes(outputs[1])
      }
      memoryHighWaterBytes = Math.max(memoryHighWaterBytes, runtime.memoryBytes())
    }
    assert.equal(geometrySummary(retainedInitial).sha256, originalResult.sha256, "later requests must preserve the held setup result")
    assert.equal(geometrySummary(retainedAlternate).sha256, alternateResult.sha256, "later requests must preserve the alternate result")
    const finalReport = {...held.report()}
    assert.equal(finalReport.resizes, 1 + warmups + samples)
    assert.equal(finalReport.setup_request_bytes, setupReport.setup_request_bytes)
    const repeat = reportDelta(finalReport, timedStart)
    assert.equal(repeat.resizes, samples)
    assert.equal(repeat.geometry_copy_bytes, timedGeometryBytes)
    assert.equal(repeat.resize_request_bytes, retainedRepeatBytes, "every timed resize request must be counted")
    assert.ok(repeat.resize_request_bytes < regularRepeatBytes)
    assert.ok(repeat.reply_json_bytes > 0)
    held.destroy()
    assert.deepEqual(held.report(), {...finalReport, closed: true}, "closing should preserve successful-call counters")
    return {
      workload: fixture.name, chartId: lane.id, chartSourceSha256: hash(fixture.source),
      columns: fixture.columns, rows: fixture.values.length / fixture.columns.length,
      typedBytes: fixture.values.byteLength, typedSha256: hash(viewBytes(fixture.values)),
      initialViewport: initial, alternateViewport: alternate, measuredViewports: viewports,
      initialResult: originalResult, alternateResult,
      setup: {regularMs: setupMs[0], retainedMs: setupMs[1],
        regularRequestBytes: regularSetupBytes, retained: setupReport},
      regular: {layoutMs: measure(raw[0]), repeatRequestBytes: regularRepeatBytes},
      retained: {layoutMs: measure(raw[1]), repeat, lifetime: {...held.report()}},
      pairedRetainedOverRegular: measure(raw[1].map((ms, i) => ms / raw[0][i])),
      memoryAfterPrepareBytes: lane.memoryBytes, memoryHighWaterBytes,
    }
  } finally {
    if (held && !held.report().closed) held.destroy()
  }
}

async function compareRetained(build) {
  const runtime = await createRuntime(build.module, {compute: "wasm"})
  try {
    assert.equal(typeof runtime.retainLayout, "function", "The Wasm host does not expose retainLayout yet")
    const reports = []
    for (const [index, fixture] of workloads.entries()) reports.push(await retainedWorkload(runtime, fixture, index))
    return {build: artifactInfo(build), workloads: reports}
  } finally {
    runtime.destroy()
  }
}

const context = {
  node: process.version, platform: process.platform, architecture: process.arch,
  osRelease: release(), cpu: cpus()[0]?.model, samples, warmups,
}
if (retainedMode) {
  const retained = await compareRetained(await artifact(candidatePaths[0]))
  console.log(JSON.stringify({...context, retained}, null, 2))
} else {
  const baseline = await artifact(baselinePath)
  const comparisons = []
  for (const [i, path] of candidatePaths.entries()) {
    comparisons.push(await compare(baseline, await artifact(path), i))
  }
  console.log(JSON.stringify({...context, comparisons}, null, 2))
}
