# Checked histogram chart

Inspect a consumer edge without opening a device or reading a dataset:

```sh
printf 'use std::charts::brush_fraction;\n' | \
  viz histogram-plan viz/examples/stream-lab.viz streamed_ridge 2401 - brush_fraction --counted
```

Supply the checked producer source and chart name, the supported input capacity, and the checked consumer source and chart name. Use `--counted` for a compacted producer with an indirect dispatch and a device-owned valid count. Omit it for an ordinary linked producer. The plan identifies both kernels, the consumer definition, producer axes and bin count, the canonical binning definition, and the shader hashes. It reports `executed: false` and omits WGSL bytes.

The port supplies four checked `f64` chart parameters in order `bin, bins, total, selected`. Storage values are exact nonnegative Float32 representations of the underlying integer words within the admitted capacity. `bin` is zero-based. `total` refers to the count for that bin before the brush and `selected` is its brushed count. A consumer may define its own supported single GPU scatter expression with `missing reject`. Its displayed coordinates must lie in `[0,1]` on both axes. The bundled chart plots `(bin + 0.5) / bins` against `selected / total` only where `total > 0`.

Pack, checked projection, and guard are separate compute dispatches. They add `32 × bins + 32` bytes of logical storage and make zero automatic transfers. Drawing also needs a viewport settings allocation and a color texture. The guard checks the producer domain, raw counter consistency, and projected mark bounds before publishing the fixed display domain. Code 1 indicates a producer domain failure and code 2 indicates inconsistent counters or an invalid projection. Code 0 can represent a legitimately empty population or a passing chart with zero plotted marks.

Use [native stream review](stream-review.md#checked-brush-fraction-companion) to run the bundled companion on a bounded Arrow IPC stream, inspect one bin explicitly, and measure queue-complete device work.

## Replace one consumer

Use `replace_histogram_chart_at(surface, slot, expected, chart, size)` with the last rendered histogram revision from the same surface and slot. The new chart must consume that same producer and port. Replacing a density-line slot through this operation is rejected. A stale expected revision leaves the previous attachment usable. A successful replacement advances the attachment identity and preserves the producer generation, brush, slice and independent peer.

`replace_linked_chart_at(surface, slot, expected, chart, line, size)` moves a slot between the histogram and density-line ports of the same producer. Pass a density-line recipe with its `DensityLine` selector, or a histogram recipe with no selector. It requires the exact rendered revision of the slot and the current producer histogram, range and density generations. A refused recipe, selector, owner, viewport or native GPU validation result leaves the current output and its peer installed. The returned receipt reports resources before and after, the peak additional and referenced bytes while both candidates exist, settings and selector uploads, submissions, dispatches, draws and zero automatic readback. The [native tests](../runtime/tests/mixed_consumers.rs), [browser test](../viz/tests/consumer-ports.mjs) and `node bench/consumer_ports.mjs --wasm target/viz/viz.wasm --samples 7 --out target/bench/consumer-ports.json` cover direct and compacted producers, a stale range at the same count and the peer's selection.

The [native test](../runtime/tests/consumer_replacement.rs) and [browser test](../viz/tests/consumer-replacement.mjs) compare the resulting marks by explicit inspection. The [browser UI](../viz/docs/histogram-chart.md#replace-a-live-histogram) also exercises invalidation during submission. Device data guards can suppress an accepted chart. Only an explicit read establishes the status of an individual result.

Run `node bench/consumer_swap.mjs --samples 31 --out target/bench/consumer-swap.json` after building the browser runtime on a WebGPU host. The benchmark compares replacement with detach, attach and redraw on two equivalent direct 9,216-row graphs. It reports host submission and observed queue completion separately. A completion fence includes queued work. It does not measure shader time in isolation. Temporary logical buffer and canvas bytes exclude driver allocations.
