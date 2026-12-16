// Query the same checked definitions through the Wasm and native compiler.
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {readFileSync} from "node:fs"
import {createCompiler} from "../web/engine.js"

const compiler = await createCompiler(await WebAssembly.compile(
  readFileSync(process.argv[3] ?? new URL("../../target/viz/viz.wasm", import.meta.url))
))
const native = process.argv[2]
const source = `
fn leaf(x:f64)->f64 { x+1.0 }
fn lift(x:f64)->f64 { leaf(x) }
chart c(x:f64,y:f64) { compute gpu; missing reject; scatter(x,lift(y)); }`
const query = text => {
  const graph = compiler.graph(text, "c")
  if (native) {
    const expected = JSON.parse(execFileSync(native, ["graph", "-", "c"], {input: text, encoding: "utf8"}))
    assert.equal(graph.root, expected.root)
    assert.deepEqual(graph.dependency_groups, expected.dependency_groups)
  }
  return graph.dependency_groups
}

try {
  const original = query(source)
  const title = compiler.fields(source, "c").find(field => field.id === "presentation/title")
  const edited = compiler.preview(source, "c", [{id:title.id,hash:title.hash,value:"New title"}])
  const titled = query(edited.source)
  assert.deepEqual(original.data, titled.data)
  assert.deepEqual(original.layout, titled.layout)
  assert.deepEqual(original.eligible_device, titled.eligible_device)
  assert.notEqual(original.presentation.key, titled.presentation.key)
  assert.throws(
    () => compiler.preview(edited.source, "c", [{id:title.id,hash:title.hash,value:"Stale title"}]),
    error => error.code === "E_EDIT"
  )

  const changed = query(source.replace("x+1.0", "x+2.0"))
  assert.notEqual(original.data.key, changed.data.key)
  assert.notEqual(original.data.definitions.leaf, changed.data.definitions.leaf)
  assert.notEqual(original.eligible_device.key, changed.eligible_device.key)
  assert.deepEqual(original.layout, changed.layout)
  assert.deepEqual(original.presentation, changed.presentation)

  const histogram = "chart c(x:f64) { missing drop; bins 24; histogram(x); }"
  const originalBins = query(histogram)
  const newBins = query(histogram.replace("bins 24", "bins 31"))
  assert.deepEqual(originalBins.data, newBins.data)
  assert.deepEqual(originalBins.presentation, newBins.presentation)
  assert.deepEqual(originalBins.eligible_device, newBins.eligible_device)
  assert.equal(newBins.eligible_device.eligible, false)
  assert.notEqual(originalBins.layout.key, newBins.layout.key)
  assert.match(newBins.layout.definitions["std::stats::histogram_slot"], /^[a-f0-9]{64}$/)
  assert.match(newBins.layout.definitions["std::viz::cartesian_domain_endpoint"], /^[a-f0-9]{64}$/)
  const spatial = query("chart c(x:f64,y:f64,z:f64) { missing reject; scatter3d(x,y,z); }")
  assert.match(spatial.layout.definitions["std::viz::spatial_domain_endpoint"], /^[a-f0-9]{64}$/)
  assert.equal(spatial.layout.definitions["std::viz::cartesian_domain_endpoint"], undefined)
} finally {
  compiler.destroy()
}
console.log(native ? "Native/Wasm graph dependency groups agree" : "Wasm graph dependency groups passed")
