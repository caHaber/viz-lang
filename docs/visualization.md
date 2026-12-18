# Charts and compute

The [site reference](https://cahaber.github.io/viz-lang/reference.html#chart-clauses) lists every chart clause, mark, statistic and interaction, checked against the compiler. This page explains how charts compute and draw.

A `chart` takes typed columns. The runtime binds every column to the same row count and validates data against the declaration. A mark is a call whose arguments are visual channels. The name after `as` identifies a series. The expression in each channel can call a checked helper.

```viz
pub chart profile(x: f64, z: f64) {
    missing gap;
    axes "East", "cm";
    line(x, z * 100.0) as "Height";
}
```

Choose a missing-value policy in every chart. `reject` fails on missing input, `drop` removes incomplete rows and `gap` preserves a break in the series. Filtering is a separate operation. Avoid connecting observations across a missing interval unless the chart intentionally drops it.

## Prepare a statistical chart

```viz
pub chart interval(group: String, value: f64) {
    missing drop;
    compute gpu;
    title "Mean and variation";
    axes "Group", "Value";
    data rows
        |> group_by(group)
        |> summarize(center = mean(value), spread = sd(value))
        |> arrange(center);
    interval(group_index, center, spread) as "Mean ± SD";
}
```

The horizontal coordinate is the group index. The mark shows sample standard deviation around the mean. It is a measure of spread, not a confidence interval. Inspect the group keys, aggregate aliases and ordering before changing how it renders. GPU dispatch is stage-specific. Key construction and sorting are host operations. Supported reductions can run on the device, while unsupported statistics such as exact quantiles use the reference path. The execution record identifies the selected target.

## Use the library

A simple source unit can import one definition and its transitive dependencies.

```viz
use std::charts::braid;
```

The [chart library](../compiler/std/charts.viz) supplies named charts for scatter, profile, area, bars, histogram, heatmap, proportions, interval, surface, path, cloud, columns, polar, braid, spiral and interference. The [statistics](../compiler/std/stats.viz), [geometry](../compiler/std/geometry.viz) and [scalar](../compiler/std/viz.viz) modules provide reusable kernels. `viz std` returns the catalogue. `viz init --std` installs the definitions in a new checked project so an agent can inspect and propose changes to the library itself.

| Construct | Meaning |
| --- | --- |
| `rows |> filter(predicate) |> mutate(height = z * 0.01) |> surface(x, y, height);` | Filter source rows and compute a mark channel. A device projection can use a validity lane to mask filtered output. |
| `axes "Length", "Width"; units "cm", "cm";` | Label numeric axes with explicit opaque units. [Paired plots](../viz/docs/comparison.md) require identical units to share a scale. |
| `compute gpu;` | Request GPU execution. A plain request can use a documented fallback. A required device plan fails if its guarantees cannot be met. |
| `link { projection x, y; histogram z, 72; }` | Attach a projection and histogram to the same 3D point set. Brush predicates are interpreted together. |
| `performance { resident gpu; max_readback 0.bytes; max_allocations 4; complexity linear; }` | Require a compatible device plan for the linked chart. The count is the plan's storage buffers. It excludes the device, driver internals, uniforms and framebuffer. |
| `points(x, y);` | A spelling of the scatter mark. The semantic graph uses the canonical kind. |

## Checked linked views

The shorthand `link { projection x, y; histogram z, 72; }` resolves two real definitions from [std::links](../compiler/std/links.viz). Expanded source spells out `using linked_bin, linked_selected;` after the histogram declaration. The bin helper accepts the normalized value and bin count. The joint selector receives two normalized projection coordinates, the histogram coordinate, the four brush bounds, and the low and high slice bounds. Standard selection includes both endpoints. The last bin includes the upper endpoint. The lowering clamps the final bin to the valid range.

The compiler validates signatures, total arithmetic and bounds for the inlined GPU subset. The same predicate is used for highlighting and histogram counts. A helper body change affects the checked identity, caller graph and linked device plan. The `histogram_bin_i64` theorem in [stats.viz](../compiler/std/stats.viz) covers a separate bounded integer function. The resident path uses f32 and has finite parity tests.

Use the browser compiler's `closure(source, name)` to get one definition and its transitive dependencies, or `evaluate(source, name, argumentsJson)` to run a pure function with JSON argument text. The latter returns JSON text in `result`, preserving signed 64-bit values through the JavaScript boundary. The gallery runs each scalar sample through the interpreter and through the Wasm export. This compares the displayed inputs only.

The renderer builds both histogram populations for a new projection. A brush-only change reuses the complete population and refreshes the selected counters. A camera change reuses both. Cumulative counts and equal-tail markers are optional reductions over the same resident bins. The latter use the checked one-based rank `ceil(n × q / 10)` for q = 1, 5 and 9. They report bins, with no marker for an empty group. Exact continuous [type-7 quantiles](quantiles.md) are a separate operation.

Use `stream-review --cumulative --equal-tail` with the required chart and input arguments to request both device stages. Only an explicit inspection or image export copies their results back. See [compaction](compaction.md) for brush counter ranges, logical bytes and measured queue completion.

## Understand the boundary

The [terrain example](../viz/examples/normalize.viz) maps `z` through a scalar kernel and surfaces the result. In a browser, `createCompiler` checks and emits modules without requesting a device. `createRuntime` can also bind Arrow data or a dense typed table and submit work. The standard browser compiler and native command use the same Rust front end.

- `viz fields FILE NAME` reports field IDs, current hashes and available editing controls. A patch using stale field hashes cannot silently overwrite a newer expression.
- `viz graph FILE NAME` shows the mark, channels and references. `viz plan FILE NAME DATA` reports the concrete passes, storage, precision and transfers for a particular input.
- `viz preview PATCH` reports invalidation and compatibility without publishing. `viz review PATCH CHART DATA` can measure a native before-and-after plan. `viz apply PATCH` publishes only after validation.
- `viz plot` computes a reference projection. `viz render` exports a PNG and necessarily downloads its pixels. An interactive resident redraw has a different transfer contract. A requested count, point pick or diagnostic is an inspection.

See [the editor](../viz/docs/studio-edits.md), [device precision](gpu-lowering.md), [the native review protocol](review.md), [the proof model](verification.md) and [performance measurements](performance.md).
