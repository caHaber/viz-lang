# Grouped quantiles

Use `quantile(column, probability)` inside `summarize`. The measure must be declared as `f64`, and the probability is a finite numeric literal between 0 and 1 inclusive. The [Iris percentile example](../viz/examples/percentiles.viz) computes P10, P50, and P90 from typed species and petal-length columns.

```viz
data rows
    |> group_by(species)
    |> summarize(
        p10 = quantile(petal, 0.1),
        p50 = quantile(petal, 0.5),
        p90 = quantile(petal, 0.9)
    )
    |> arrange(p50);
```

For a group of `n` sorted observations, the zero-based rank is `p × (n − 1)`. The value is linearly interpolated between the enclosing observations, using the type-7 sample quantile convention. `q1`, `median`, and `q3` use the same method at probabilities 0.25, 0.5, and 0.75. At probabilities 0 and 1 the result is the actual minimum and maximum. A singleton always returns its observation. Empty input yields no groups. Missing values follow the chart's `reject` or `drop` policy.

Ordered statistics sort one copy of each requested measure per group with `f64::total_cmp` and share it among their reducers. Other statistics retain the source observation order. Rust selects the enclosing observations and returns the original value when the rank is exact, including the sign of zero. For a fractional rank the host calls [`std::stats::type7_interpolate`](../compiler/std/stats.viz) once and passes the difference between the two endpoint sign bits. This preserves the arithmetic branch for pairs containing signed zero, whose sign is invisible to numeric comparisons.

The checked helper requires finite ordered endpoints and a fraction between 0 and 1 inclusive. It verifies the sign flag for nonzero endpoints. At zero endpoints the caller supplies that sign information. The opposite-sign branch avoids subtraction that can overflow; both branches preserve the enclosing interval. These checks are interpreter guards on ordinary `f64` operations. Decimal probabilities and results can require tolerance in visual fixture assertions.

The graph exposes the shared CPU sort, reducer probability and the interpolation operation separately. The checked helper ID appears in the data dependency group and can be inspected through `viz std`. The visualization runtime compiles the bundled checked closure to Rust at build time and uses the same generated function on native and Wasm. It binds the compiled helper ID once per table that requests ordered statistics. Compiler-only table APIs retain the bounded interpreter as a reference. The ID checks version agreement for the trusted compiled call and cannot authenticate a callback provided by a Rust caller. An explicit `quantile` requires a chart without `compute gpu`. The WebGPU parallel reducer handles the existing moments-based summaries.

## Measure reference summary work

Build the [summary driver](../viz/examples/quantile_aggregate.rs) once to measure the generated and interpreter paths with the same input validation, fixtures and timing loop. Run the two modes serially on one machine and alternate their order. The driver emits raw monotonic timings and a checksum of the output value bits for each workload.

```sh
CARGO_BUILD_JOBS=1 cargo build --locked --release -p viz-runtime --example quantile_aggregate
target/release/examples/quantile_aggregate interpreter
target/release/examples/quantile_aggregate generated
```

The driver measures the summary stage, including partitioning, shared sorting, reduction and materializing grouped output. Input generation, decoding, table copying and chart projection are outside the timer. It records 25 samples after ten warmups, so the candidate samples exclude initial helper parsing and checking. Both synthetic workloads calculate five quantiles per group, with either 1,024 groups of two values or 64 groups of 256 values. Compare results only when the output checksums match.

The original migration measurement compared generated interpolation with the earlier handwritten Rust implementation on an ARM64 Raspberry Pi 5. The Rust 1.100.1 release builds ran pinned to the same core with the `ondemand` governor. Six alternating pairs gave 150 samples per version and workload. Pair starting temperatures ranged from 74.9 to 77.1 °C, and the highest recorded post-run temperature was 79.9 °C. The output value checksums agreed for each workload.

| Groups × rows | Previous Rust interpolation p50 / p95 | Generated interpolation p50 / p95 |
| --- | ---: | ---: |
| 1,024 × 2 | 1.26 / 1.86 ms | 1.35 / 1.39 ms |
| 64 × 256 | 3.96 / 4.47 ms | 4.25 / 5.15 ms |

Generated interpolation raised median summary time by about 7% on both workloads. In an earlier paired run on the same machine, the checked interpreter raised median time from 1.28 to 15.60 ms for 1,024 groups of two and from 3.98 to 4.89 ms for 64 groups of 256. The interpreter cost recurs for every fractional reducer, so it is most visible when each group's sort is cheap. These measurements cover native summary work on one host.

Studio exposes the probability as a continuous field from 0 to 1. Changing the probability changes the checked reducer and preserves its sorting dependency, grouping, and input measure.
