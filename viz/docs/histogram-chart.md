# A checked chart from a resident histogram

Open the [ridge](../../docs/viz-lang-Stream.html?fraction=8), [braid](../../docs/viz-lang-Studio.html?fraction=36#braid) or [spiral](../../docs/viz-lang-Studio.html?fraction=32#spiral). On a WebGPU device each link starts with the left half of the projection brushed and the full histogram slice. Each dot shows the selected fraction within one occupied bin. A dot on zero means the bin contains points and none are selected. An empty bin has no dot.

**Selected fraction** attaches the same [standard chart](../../compiler/std/charts.viz) to the existing histogram. Tap a bin or move the slider with the arrow keys. **Slice this bin** keeps the rectangular brush and limits the histogram to that bin. **Clear slice** preserves the rectangle. The controls find the two Float32 boundaries for the equal-width bin, including the rightmost endpoint. The displayed axis describes the current population, which can change on compaction.

The [fixed reference chart](../../docs/viz-lang-Studio.html#std_brush_fraction) has 28 rows derived from all 2,401 synthetic ridge samples. It includes the 25 western and central columns, or 1,225 points. The frame is local ENU, with horizontal distances in kilometres and elevations converted from centimetres to metres. The selected fraction and normalized bin centre are dimensionless. The public replay checks that bin 8 contains 142 selected out of 246 points. Its source rows are computed as a checked reference, and Studio uses WebGPU to draw them.

## Browser API

Use the exact object returned by `runtime.prepare` with residency requested, `runtime.prepareArrowStream`, or a successful compacted `workspace.select`. The renderer and the child chart use the same runtime and GPU device. The chart needs a separate unconfigured canvas at least 128 pixels wide and high.

```js
const child = await runtime.attachHistogramChart(chart, {canvas})
view.redraw()
await view.ready()
const {revision} = child.state()
const point = await child.inspect({bin: 8, counts: true, expected: revision})
child.destroy()
```

To plan an authored chart, call `runtime.compiler.histogramChart(source, name, rows, {counted, source: consumerSource, name: consumerName})`. The result contains both kernel IDs, the producer shape, consumer definition, shader identities, dispatch counts and storage. Pass `{canvas, source: consumerSource, name: consumerName, expectedId: plan.id}` to attach that exact recipe. Use the full producer row capacity for `rows`. Counted mode uses the compacted prefix. See the [typed port and guard contract](../../docs/histogram-chart.md).

The revision identifies a live producer, its range, histogram generation and current attachment. It is local to the running host. Reading an older expected revision fails. An inspection overtaken by a new generation or destruction resolves to null. A guard failure suppresses marks. No automatic buffer copies or maps are needed. The parent histogram stays raw even when its presentation switches to a cumulative view.

For N bins the extra packed rows, marks and guard use `32 × N + 32` bytes. Settings use 176 bytes. The additional canvas costs four logical bytes per physical pixel. A brush or range update adds three compute passes and one draw to the producer submission. A camera-only update reuses the presented image. A resize or palette change redraws the existing marks. **Inspect bin** maps 32 bytes, comprising two guard words, one four-component mark and two counts. Omitting `counts` maps 24 bytes for a single bin or `8 + 16 × N` for all bins. The downloaded report separates explicit reads from automatic transfers.
