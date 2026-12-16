// Exercise the CPU-side device-reduction completion ABI without a GPU.
import assert from "node:assert/strict"
import {readFileSync} from "node:fs"

const wasm = process.argv[2] ?? new URL("../../target/viz/viz.wasm", import.meta.url)
const {instance} = await WebAssembly.instantiate(readFileSync(wasm), {})
const api = instance.exports
const encoder = new TextEncoder()
const decoder = new TextDecoder()

function request(payload) {
  const bytes = encoder.encode(JSON.stringify(payload))
  const input = api.reserve(bytes.length)
  new Uint8Array(api.memory.buffer, input, bytes.length).set(bytes)
  const output = api.execute()
  return JSON.parse(decoder.decode(new Uint8Array(api.memory.buffer, output, api.response_len())))
}

function finish(source, values, labels = ["field"], counts = [2]) {
  const output = api.result_words(values.length)
  new Float32Array(api.memory.buffer, output, values.length).set(values)
  return request({op:"finish",source,name:"c",labels,counts})
}

function prepare(source) {
  const response = request({
    op:"prepare",
    data:{source,name:"c",rows:[["field", 1],["field", 3]]},
    receipts:[],dispatch:false,
  })
  assert.equal(response.error, undefined)
  assert.equal(response.ok.execution.target, "Wasm")
  assert.deepEqual(response.ok.execution.groups, [2])
  return response.ok
}

const gpu = `chart c(g:String,x:f64) {
  compute gpu;
  missing drop;
  data rows |> group_by(g) |> summarize(n=count(),avg=mean(x),total=sum(x),lo=min(x),hi=max(x),s=sd(x),se=se(x));
  scatter(group_index,avg);
}`
const reference = gpu.replace("compute gpu;", "")
const quantile = reference.replace("n=count(),avg=mean(x),total=sum(x),lo=min(x),hi=max(x),s=sd(x),se=se(x)", "avg=quantile(x,0.5)")
const moments = [2, 2, 4, 1, 3, Math.SQRT2, 1].flatMap(value => [value, 0, 0, 1])

assert.equal(finish(reference, moments).error?.code, "E_SUMMARY")
assert.equal(finish(quantile, [2, 0, 0, 1]).error?.code, "E_SUMMARY")
assert.equal(finish(gpu, moments.slice(0, -1)).error?.code, "E_SUMMARY")
const failedGuard = moments.slice()
failedGuard[3] = -1
assert.equal(finish(gpu, failedGuard).error?.code, "E_SUMMARY")
const failedFinite = moments.slice()
failedFinite[4] = Infinity
assert.equal(finish(gpu, failedFinite).error?.code, "E_SUMMARY")

const result = finish(gpu, moments)
assert.equal(result.error, undefined)
assert.deepEqual(result.ok.groups, [2])
assert.deepEqual(result.ok.chart.series[0].points, [[0, 2, 0]])
assert.deepEqual(prepare(gpu).chart.series[0].points, result.ok.chart.series[0].points)
assert.deepEqual(prepare(reference).chart.series[0].points, result.ok.chart.series[0].points)
assert.deepEqual(prepare(quantile).chart.series[0].points, result.ok.chart.series[0].points)
assert.match(prepare(quantile).execution.data_helpers["std::stats::type7_interpolate"], /^[0-9a-f]{64}$/)
console.log("Device reduction completion eligibility and reference fallback passed")
