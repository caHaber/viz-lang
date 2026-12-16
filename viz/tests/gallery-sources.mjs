import assert from "node:assert/strict"
import {readdirSync, readFileSync} from "node:fs"
import {createRuntime} from "../web/engine.js"

const root = new URL("../../", import.meta.url)
const read = path => readFileSync(new URL(path, root), "utf8")
const bytes = path => readFileSync(new URL(path, root))
const bundle = name => read("target/viz/viz-lang-" + name + ".html")
const inline = value => JSON.stringify(value).replaceAll("<", "\\u003c")
const gallery = read("viz/web/examples.html")
const routes = Array.from(gallery.matchAll(/<a\b[^>]*\bhref="([^"]+)"/g), match => match[1])
const publicRoutes = new Set(routes)
const requireRoute = (route, label) => assert.ok(publicRoutes.has(route), label + " is missing the gallery link " + route)
function files(directory) {
  return readdirSync(new URL(directory + "/", root), {withFileTypes: true}).flatMap(entry => {
    const path = directory + "/" + entry.name
    return entry.isDirectory() ? files(path) : [path]
  }).sort()
}

const runtime = await createRuntime(bytes("target/viz/viz.wasm"))
const compiler = runtime.compiler
try {
  // Exercise the catalogue and sample factories shipped in the actual Studio bundle.
  // The first source lines provide module boundaries without duplicating build inputs.
  function firstLine(path) {
    return read(path).split("\n").find(line => line.trim() && !line.startsWith("import ")).replace(/^export /, "")
  }
  const studio = bundle("Studio")
  const start = studio.indexOf(firstLine("viz/web/samples.js"))
  const end = studio.indexOf(firstLine("viz/web/dense.js"), start)
  assert.ok(start >= 0 && end > start, "Cannot locate the Studio sample module in the built page")
  const flightStart = studio.indexOf(firstLine("viz/web/instruments-scene.js"))
  const flightEnd = studio.indexOf(firstLine("viz/web/timeline.js"), flightStart)
  assert.ok(flightStart >= 0 && flightEnd > flightStart, "Cannot locate the bundled flight fixture")
  const source = studio.slice(flightStart, flightEnd) + studio.slice(start, end) +
    "\nexport {samples, studioCatalogue, denseExamples, standardExamples, projectExamples, comparisonDemo, stationDemo}"
  const samplesModule = await import("data:text/javascript;base64," + Buffer.from(source).toString("base64"))
  const {samples, studioCatalogue, denseExamples, standardExamples, projectExamples, comparisonDemo, stationDemo} = samplesModule
  const stock = [...denseExamples(studioCatalogue), ...standardExamples(studioCatalogue)]
  const projects = [...samples, ...projectExamples(runtime)]
  const station = stationDemo()
  const fixture = JSON.parse(station.fixture_json)
  const stationInput = JSON.parse(read("examples/statistics/multiview-requirements.json")).comparison_fixtures.station_shift
  assert.deepEqual(fixture, stationInput, "The station demo must use the real comparison fixture")
  const checkedPair = runtime.evaluatePair(station.source, station.name, station.fixture_json)
  assert.equal(checkedPair.evidence.matched, fixture.keys.length)
  const pairs = new Map([
    ["/studio#compare", comparisonDemo()],
    ["/studio#station_shift", {source:station.source, spec:fixture.spec}],
  ])
  const studioRoutes = [...stock, ...projects].map(sample => "/studio#" + sample.name)
  // This checked editor lesson is a real native snapshot and therefore
  // loads via Studio's project importer instead of a raw sample factory.
  const stationFixture=JSON.parse(read("examples/statistics/visual_fixture.json"))
  const packet=JSON.parse(read("target/viz/gallery-data/station-snapshot.json"))
  assert.ok(studio.includes(inline(packet)),"Missing embedded visual fixture snapshot")
  assert.equal(packet.name,stationFixture.rule.chart)
  assert.equal(packet.id,compiler.check(stationFixture.source).definitions[packet.name].id)
  assert.deepEqual(JSON.parse(packet.json),["viz-lang-data-1",stationFixture.rule.rows,stationFixture.rule.categories??[]])
  const review=compiler.reviewFixtures(packet.source,packet.name,packet.json,packet.fixture_review_json)
  assert.equal(review.fixtures.find(f=>f.name===stationFixture.rule_name)?.status,"passed")
  studioRoutes.push(...pairs.keys(),"/studio#fixture_station")
  assert.equal(new Set(studioRoutes).size, studioRoutes.length, "Each Studio sample needs a distinct hash")
  assert.deepEqual(routes.filter(route => route.startsWith("/studio#")).sort(), studioRoutes.sort(),
    "The gallery and bundled Studio must offer the same charts and comparison")

  const definitions = source => compiler.check(source).definitions
  const isChart = ([, definition]) => definition.kind === "chart"
  const chartDefs = source => Object.entries(definitions(source)).filter(isChart)
  function verifyDefinition(actualSource, name, id, context) {
    assert.equal(definitions(actualSource)[name]?.id, id, context + " uses a different checked definition")
  }

  // Read the std declarations separately. Comparing only the Studio list to
  // the gallery would let a new std chart disappear from both.
  const library = compiler.library().definitions
  const stdCharts = files("compiler/std").filter(path => path.endsWith(".viz")).flatMap(path => {
    const module = path.split("/").at(-1).slice(0, -4)
    return chartDefs(read(path)).map(([name, definition]) => ({module, name, id: definition.id}))
  })
  const identities = items => items.map(item => [item.module, item.name, item.id].join("::")).sort()
  assert.deepEqual(identities(library.filter(item => item.kind === "chart")), identities(stdCharts),
    "The built std catalogue differs from the chart declarations on disk")
  assert.deepEqual(identities(stock.map(sample => sample.definition)), identities(stdCharts),
    "Each std chart needs an example with its original semantic ID")
  for (const sample of stock) {
    const {name, module, id} = sample.definition
    const definition = library.find(item => item.name === name && item.module === module)
    assert.equal(sample.source, definition.linked_source, sample.name + " must open the compiler's resolved std source")
    verifyDefinition(sample.source, name, id, sample.name)
  }

  // Each row is a documented audience for a source file that opens outside
  // the ordinary Studio sample list. Unlisted new non-chart examples fail too.
  const otherExamples = new Map([
    ["examples/direct/volume.viz", {tool: "direct", definition: "pure_volume",
      reason: "Non-chart proof and Rust parity example with a Gallery library probe."}],
    ["examples/migration/pricing.viz", {tool: "migration", definition: "discount",
      reason: "Non-chart Rust migration example with a Gallery library probe."}],
    ["viz/examples/gauges.viz", {route:"/gauges",page:"Gauges",charts:["jetty","lagoon"],
      reason:"Independent gauge series share a declared clock and an explicitly checked interval."}],
    ["viz/examples/buoys.viz", {route:"/buoys",page:"Buoys",charts:["buoy_watch"],
      reason:"Four public buoy snapshots exercise exact station keys across independent materialized charts."}],
    ["viz/examples/flow.viz", {route: "/flow", page: "Flow", charts: [],
      reason: "Vector velocity kernels drive the two standalone Flow studies."}],
    ["viz/examples/signal/study.viz", {route: "/signal", charts:["signal_lag_curve","signal_aligned_trace"],
      reason:"One signed delay selects the overlap and both aligned traces."}],
    ["examples/statistics/multiview.viz", {route: "/studio#station_shift", charts: ["morning", "afternoon"],
      reason: "Both reference scatter charts share a checked station key and unit fixture."}],
    ["viz/examples/paired.viz", {route: "/studio#compare", charts: ["sepals", "petals"],
      reason: "Both charts are open together in the linked Iris comparison."}],
    ["viz/examples/stream-lab.viz", {route: "/stream", page: "Stream", charts: ["streamed_ridge", "ridge_reference"],
      reason: "Stream uses its resident GPU chart, with a separate checked reference for numerical verification."}],
  ])
  const demoDefinitions = projects.map(sample => ({
    sample, definitions: chartDefs(sample.source),
  }))
  const accountedFor = new Map()
  const projectSources = [...files("examples"), ...files("viz/examples")].filter(path => path.endsWith(".viz"))
  const catalogueHost = read("viz/web/catalogue.js")
  const fixtureDeclarations = new Map([
    ["viz/examples/terrain.viz::summit", "The summit law is checked with the terrain source and has no independent plot."],
  ])
  let projectChartCount = 0
  for (const path of projectSources) {
    const original = read(path)
    const checked = definitions(original)
    const declared = Object.entries(checked).filter(isChart)
    projectChartCount += declared.length
    const special = otherExamples.get(path)
    if (special) {
      assert.ok(special.reason.trim(), path + " needs a reason for its separate presentation")
      if (special.tool) {
        // /examples is the current page, so the library probes intentionally
        // have no link to that route inside the body.
        assert.equal(declared.length, 0, path + " has a chart that needs a gallery entry")
        assert.ok(definitions(original)[special.definition], path + " is missing the probed definition")
        assert.ok(catalogueHost.includes(JSON.stringify(special.tool) + "," + JSON.stringify(special.definition)),
          path + " is missing its Gallery library probe")
      } else {
        requireRoute(special.route, path)
        assert.deepEqual(declared.map(([name]) => name).sort(), special.charts.slice().sort(),
          path + " has a chart that is not covered by the standalone scene")
        if (special.page) assert.ok(bundle(special.page).includes(inline(original)), path + " is not embedded in the scene")
        else if(special.route==="/signal"){
          const data=JSON.parse(read("viz/examples/signal/delayed.json"))
          const request=JSON.parse(read("viz/examples/signal/request.json"))
          assert.ok(bundle("Signal").includes(inline(data))&&bundle("Signal").includes(inline(request)))
          const study=runtime.signalLag(data,request)
          assert.equal(study.source,original)
          for(const item of [study.curve,study.trace])verifyDefinition(original,item.name,item.definition,special.route)
        }else {
          const compare=pairs.get(special.route)
          assert.equal(compare.source, original)
          const compared = [compare.spec.left.chart, compare.spec.right.chart]
          assert.deepEqual(compared.sort(), special.charts.slice().sort())
          for (const [name, def] of declared) verifyDefinition(compare.source, name, def.id, special.route)
        }
      }
      otherExamples.delete(path)
      continue
    }
    assert.ok(declared.length, path + " has no charts. Describe its presentation or fixture role in this test.")
    const covered = new Set()
    for (const [name, definition] of declared) {
      const closure = compiler.closure(original, name).source
      const matching = demoDefinitions.filter(({sample, definitions}) => definitions.some(
        ([actual, def]) => actual === name && def.id === definition.id,
      ) && (sample.source === original || sample.source === closure))
      assert.equal(matching.length, 1, path + "::" + name + " needs exactly one Studio demo using its real source")
      const sample = matching[0].sample
      const key = sample.name + "::" + name
      assert.ok(!accountedFor.has(key),
        path + "::" + name + " shares a demo with " + accountedFor.get(key) + "; declare whether they are distinct studies")
      accountedFor.set(key, path)
      requireRoute("/studio#" + sample.name, path + "::" + name)
      for (const member of Object.keys(definitions(closure))) covered.add(member)
    }
    for (const name of Object.keys(checked).filter(name => !covered.has(name))) {
      const key = path + "::" + name
      assert.ok(fixtureDeclarations.get(key), key + " is outside every plotted closure. Explain its role or expose it.")
      fixtureDeclarations.delete(key)
    }
  }
  assert.equal(fixtureDeclarations.size, 0, "Remove stale fixture declarations")
  assert.equal(otherExamples.size, 0, "Remove stale source exceptions: " + Array.from(otherExamples.keys()).join(", "))

  // Catalogued fields and distinct datasets need direct entry points. These
  // controls are fetched from source, so new options cannot quietly miss the gallery.
  function options(page, id) {
    const html = read("viz/web/" + page + ".html")
    const select = html.match(new RegExp('<select\\b[^>]*\\bid="' + id + '"[^>]*>([\\s\\S]*?)<\\/select>'))?.[1]
    assert.ok(select, page + " is missing the dataset selector " + id)
    return Array.from(select.matchAll(/<option\b([^>]*?)\bvalue="([^"]+)"([^>]*)>/g), match => ({
      name: match[2], local: /\bhidden\b/.test(match[1] + match[3]),
    })).filter(item => !item.local).map(item => item.name)
  }
  function scenarios(page, id, route, initial) {
    const variants = options(page, id)
    assert.ok(variants.includes(initial), page + " is missing its default scenario")
    for (const variant of variants) requireRoute(variant === initial ? route : route + "#" + variant, page + "::" + variant)
    return variants
  }
  const flow = scenarios("flow", "flowField", "/flow", "gyre")
  const kernels = definitions(read("viz/examples/flow.viz"))
  assert.deepEqual(Object.keys(kernels).filter(name => /_[uv]$/.test(name)).sort(),
    flow.flatMap(name => [name + "_u", name + "_v"]).sort(), "Every checked flow pair should have a scene")
  const volumes = scenarios("volume", "volumeDataset", "/volume", "plume")
  for(const volume of volumes)requireRoute("/volume#"+volume+"-surface","checked surface of "+volume)
  assert.ok(library.some(definition => definition.name === "thermal_plume" && definition.module === "geometry"))
  assert.ok(bundle("Volume").includes(inline("use std::geometry::thermal_plume;")))
  const flights = scenarios("instruments", "flightScenario", "/instruments", "coastal")
  function verifyData(directory, page, expected, compiled = {}) {
    const data = files(directory).filter(path => path.endsWith(".json"))
    assert.deepEqual(data.map(path => path.split("/").at(-1).slice(0, -5)).sort(), expected.sort(),
      directory + " contains a dataset without a gallery scene")
    const html = bundle(page)
    for (const path of data) {
      const sample = JSON.parse(read(path))
      if (Object.hasOwn(compiled, path)) assert.deepEqual(compiled[path], sample)
      else if(directory==="viz/examples/aircraft")assert.ok(html.includes(inline(read(path))), path+" must preserve the original JSON bytes in "+page)
      else assert.ok(html.includes(inline(sample)), path + " is not embedded in " + page)
    }
  }
  const plume = runtime.thermalVolume()
  verifyData("viz/examples/volume", "Volume", volumes, {"viz/examples/volume/plume.json": plume.metadata})
  assert.equal(plume.field_id, library.find(entry => entry.name === "thermal_plume").id)
  plume.destroy()
  verifyData("viz/examples/aircraft", "Instruments", flights)
  verifyData("viz/examples/aircraft", "Studio", flights)
  const coastal = JSON.parse(read("viz/examples/aircraft/coastal.json"))
  const basin = JSON.parse(read("viz/examples/aircraft/basin.json"))
  assert.ok(bundle("Motion").includes(inline(read("viz/examples/flight-notes.viz"))))
  assert.ok(bundle("Motion").includes(inline(read("viz/examples/aircraft/coastal.json"))))
  const gauges=JSON.parse(read("viz/examples/gauges.json"))
  const gaugesSource=read("viz/examples/gauges.viz")
  assert.ok(bundle("Gauges").includes(inline(gauges)),"Gauges must embed the exact alignment request")
  const aligned=runtime.alignTime(gaugesSource,gauges)
  assert.deepEqual(aligned.interval,[20,60])
  assert.deepEqual([aligned.left.chart,aligned.right.chart],["jetty","lagoon"])
  for(const side of [aligned.left,aligned.right])verifyDefinition(gaugesSource,side.chart,side.definition_id,"/gauges")
  const buoys=JSON.parse(read("viz/examples/buoys.json"))
  assert.ok(bundle("Buoys").includes(inline(buoys)),"Buoy Watch must embed the exact public replay")
  const models=buoys.snapshots.map(({rows})=>runtime.bind(read("viz/examples/buoys.viz"),"buoy_watch",rows))
  assert.deepEqual(models.map(chart=>chart.selection_keys.values.indexOf("N-04")),[1,4,4,-1])
  assert.deepEqual(models.map(chart=>chart.selection_keys.values.length),[6,6,6,5])
  assert.equal(models[2].series[0].points[models[2].selection_keys.values.indexOf("H-06")],null)
  assert.deepEqual(projects.find(sample => sample.name === "coastal_height").rows,
    coastal.rows.map(row => [row.t, row.position[2]]))
  assert.deepEqual(projects.find(sample => sample.name === "coastal_airspeed").rows,
    coastal.rows.map(row => [row.t, row.airspeed]))
  assert.deepEqual(projects.find(sample => sample.name === "coastal_speed").rows,
    coastal.rows.map(row => [row.t, row.airspeed, row.wind_speed]))
  assert.deepEqual(projects.find(sample => sample.name === "basin_path").rows,
    basin.rows.map(({position: [north, east, down]}) => [east, north, -down]))
  const atlas = read("viz/web/atlas.html")
  for (const match of atlas.matchAll(/data-body="([^"]+)"/g)) {
    requireRoute(match[1] === "earth" ? "/atlas" : "/atlas#" + match[1], "Atlas " + match[1])
  }
  requireRoute("/atlas#placement", "Placed aircraft")
  const atlasPage = bundle("Atlas")
  for (const path of ["viz/examples/atlas/orbits.viz", ...files("viz/examples/atlas/data")]) {
    const original = path.endsWith(".viz") ? read(path) : JSON.parse(read(path))
    assert.ok(atlasPage.includes(inline(original)), path + " is not embedded in the Atlas")
  }
  const aircraft = inline(bytes("viz/examples/aircraft/research_aircraft.glb").toString("base64"))
  assert.ok(atlasPage.includes(aircraft) && bundle("Instruments").includes(aircraft), "Both flight scenes must use the authored GLB")
  const stream = inline(bytes("arrow/fixtures/normalized.arrows").toString("base64"))
  assert.ok(bundle("Stream").includes(stream), "The Stream lab must use the original Arrow fixture")

  const standalone = new Map([
    ["architecture","/architecture"], ["atlas", "/atlas"], ["flow", "/flow"], ["instruments", "/instruments"], ["plan", "/plan"],
    ["motion", "/motion"], ["buoys", "/buoys"], ["gauges", "/gauges"], ["stream-lab", "/stream"], ["studio", "/studio"], ["volume", "/volume"], ["signal","/signal"],
  ])
  for (const page of files("viz/web").filter(path => path.endsWith(".html") && read(path).includes("/*BUNDLE*/"))) {
    const name = page.split("/").at(-1).slice(0, -5)
    if (name === "export") continue // generic standalone template; the generated latency example is checked below
    assert.ok(standalone.has(name), page + " has no gallery route in the standalone inventory")
    requireRoute(standalone.get(name), page)
    standalone.delete(name)
  }
  assert.equal(standalone.size, 0, "Remove stale standalone entries")
  requireRoute("/proof", "Guarded latency export")
  const proof = read("docs/viz-lang-Proved-GPU.html")
  const encoded = proof.match(/const packet=JSON\.parse\(new TextDecoder\(\)\.decode\(decode64\("([A-Za-z0-9+/=]+)"\)\)\)/)?.[1]
  assert.ok(encoded, "Guarded latency is missing its native export packet")
  const {name, source: proofSource, id, ipc, receipt} = JSON.parse(Buffer.from(encoded, "base64").toString())
  const checkedLatency = definitions(read("examples/statistics/latency.viz")).latency
  assert.equal(name, "latency")
  assert.equal(id, checkedLatency.id, "Rebuild the guarded export after a latency definition change")
  verifyDefinition(proofSource, name, checkedLatency.id, "Guarded latency export")
  assert.equal(ipc, bytes("arrow/fixtures/latency.arrows").toString("base64"))
  assert.ok(receipt, "Guarded latency is missing its native receipt")
  console.log(`Gallery source coverage passed for ${stdCharts.length} std charts, ${projectChartCount} project charts, one native visual fixture and all standalone studies`)
} finally {
  runtime.destroy()
}
