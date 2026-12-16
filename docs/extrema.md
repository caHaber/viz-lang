# Grouped minima and maxima

[Open the petal study](https://cahaber.github.io/viz-lang/viz-lang-Studio.html?specimen=Iris-025#extrema) or run the same checked [chart](../viz/examples/extrema.viz) locally. Each interval spans the observed lengths of 50 flowers of one species. Its dot is the midpoint between the extremes. Measurements are in centimetres from Fisher’s Iris table, bundled from UCI under CC BY 4.0. The [specimen guide](../viz/docs/iris.md) explains ties and record identity.

```sh
viz plot viz/examples/extrema.viz extrema viz/examples/iris.json
viz graph viz/examples/extrema.viz extrema
viz wgsl viz/examples/extrema.viz extrema
```

## What the checked program controls

The [standard library](../compiler/std/stats.viz) defines `minimum_pair(left, right)` and `maximum_pair(left, right)`. A grouped `min(petal)` or `max(petal)` references the corresponding helper by resolved identity. Both helpers occur in a range. The [dependency test](../compiler/tests/graph_dependencies.rs) changes a minimum to a maximum with a guarded field edit. Both data and eligible device work change. A title edit preserves them. Applying the old reducer edit again fails with `E_EDIT`.

The reference host applies the missing policy, forms groups and traverses original rows. An empty input or an entirely dropped group produces no interval. A singleton gives equal endpoints. The first observation initializes the accumulator. Both endpoints of one column share a pass. Native and Wasm reference layouts use generated functions with checked identities. The compiler interpreter binds the exact, contract-free pair operation once and interprets a more general body normally. Swapping the arguments or adding a contract disables this specialization. The finite f64 choice keeps the left operand on a tie, including opposite signed zeroes.

The segmented [device shader](../compiler/src/reduce.wgsl) merges the lanes of a 64-thread workgroup using the requested checked expressions. Empty lanes contribute nothing. The f32 profile permits either sign of zero. Distinct measurements can round to one value during upload. The test case with 1 and 1 + 10⁻¹² keeps two endpoints in f64 and produces two ones in f32. Use reference reduction when this distinction matters. Device input is restricted to zero or finite magnitudes from 2⁻⁴⁰ to 2⁴⁰ after narrowing. Values outside that range request the f64 reference path. The [browser test](../viz/tests/compute.mjs) checks the bounds, a 2⁴¹ fallback and the Iris endpoints to 0.000001 cm. These tests exercise floating-point behavior. They supply no solver proof.

The ordinary Iris chart uploads 1,200 bytes and reads back 96 bytes of aggregate results for layout. The resident benchmark below retains its input, waits for the queue and inspects output separately. These two paths have different transfer costs.

## Reproduce the workload

[The baseline](https://github.com/caHaber/viz-lang/commit/81a5edb) fixes a deterministic, synthetic input and exact expected results. Run on each revision with the same hardware and power settings. Each command writes JSON lines. Match both `source_id` and `expected_id` for each shape before comparing.

```sh
cargo build --release --locked --example bench_extrema
target/release/examples/bench_extrema generated 31
target/release/examples/bench_extrema interpreter 31
target/release/examples/bench_extrema gpu 31
node bench/extrema.mjs docs/viz.wasm 31
```

Each shape has eight warmups. The two CPU measurements include grouping and summarizing a decoded table. Wasm includes JSON traffic and the full chart response. GPU timing begins after upload and includes dispatch through queue completion. It excludes two explicit inspections, one after the first warmup and another after the final sample. The 1,024 × 2 shape uploads 16,384 bytes and inspects 65,536 bytes in total. The 64 × 256 shape uploads 131,072 bytes and inspects 4,096 bytes. There is no automatic readback inside that loop.
