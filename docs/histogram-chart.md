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
