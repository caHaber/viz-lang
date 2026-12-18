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

## Replace a live histogram

[Compare selected and unselected shares](../../docs/viz-lang-Stream.html?density=14,10&line=histogram&compareLine=column,14) in Stream Lab. Open **Replace the histogram calculation**. Stage the unselected share, read the checked expression, then apply. The original replay selects 99 of 179 observations in bin 10. The replacement shows the other 80. The density column keeps its own revision. Change the brush after staging to see a stale proposal rejected. **Discard** removes the draft.

```js
const expected = active.state().revision
const checked = runtime.compiler.histogramChart(producerSource, producerName, capacity, {
  source, name, counted: true
})
const next = await runtime.replaceHistogramChart(producer, {
  canvas: spareCanvas, source, name, expected, expectedId: checked.id, slot: "primary"
})
console.log(next.replacement())
```

Use the producer's actual capacity and set `counted` for a compacted producer. The fresh canvas must be unused. Keep the old canvas visible until the promise resolves, then install the new one. Pass an optional `AbortSignal` as `signal` to cancel. The browser checks the prior attachment and selection revision before submission and after queue completion. A failed attempt that allocated or submitted work reports it on the error's `replacement` field.

One successful change packs, projects and guards the existing GPU histogram in three dispatches and draws once in one queue submission. It uploads 176 bytes of settings and maps no buffer. The receipt distinguishes temporary candidate buffers and canvas bytes. Inspecting a bin separately transfers 32 bytes. The [host test](../tests/consumer-swap-ui.mjs) covers stale changes, removal during submission, keyboard and touch, and device loss.

## Move a consumer to the other port

`runtime.replaceLinkedChart(producer, {canvas, source, name, expectedId, expected, slot, line, signal})` replaces a slot with a consumer on either port of the same producer. Pass `line: {row}` or `line: {column}` for a density line, or omit `line` for a histogram. Besides the slot revision, the browser checks the producer's density version, range and owner before submission and after queue completion. A stale revision or a brush that lands while the candidate is staged rejects the attempt with `E_STALE`, releases the candidate canvas and leaves the installed consumer and its peer attached. The selector is copied when the call starts. The receipt adds `fromPort`, `toPort`, the memory before and after, `peakAdditionalBytes`, `peakReferencedBytes` and `selectorUploadBytes`. The [browser test](../tests/consumer-ports.mjs) covers direct and compacted producers.
