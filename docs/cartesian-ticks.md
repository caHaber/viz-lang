# Checked Cartesian tick spacing

The CPU reference layout uses [`std::stats::cartesian_tick_step`](../compiler/std/stats.viz) to choose a step for Cartesian axes. The operation rounds a rough step up on the 1, 2, 2.5, 5, 10 ladder within a decade. A whole-number axis rounds the chosen step up to an integer of at least one. A zero result asks layout to fall back to the observed endpoints.

The same operation handles ordinary and min/max sampled lines, scatter and area charts, and the numeric height axes of bars, intervals and histograms. The caller handles empty extents, constant domains, overflow-safe spans, decade estimation, fitted endpoint checks, bounded tick generation, labels and geometry. Histogram bin assignment keeps its decimal boundary convention. Resident GPU axes and spatial axes follow their own layout paths.

Cargo resolves the bundled tick operation and its helper, then lowers the checked definitions with the compiler's Rust backend. Native and browser reference builds call the generated Rust operation, including its finite arithmetic guards. There is no interpreter invocation during layout. The visual graph exposes the bundled operation under `backend/layout_ticks` with its qualified symbol and definition ID. The project can define a function of the same name without overriding the renderer's bundled implementation.

Finite fixture receipts include the bundled semantic `layout_helper` ID for charts that use these ticks. The reference fixture key includes that ID and the Rust geometry implementation identity. A semantic edit to the bundled helper or a resolved helper it calls changes the reference evidence key.

The reference domain policy also uses two checked scalar operations. `std::viz::cartesian_domain_endpoint` leaves an increasing pair intact and pads a constant nonzero sample by 10%, with a minimum of one subnormal unit. Zero pads by one unit. `std::viz::spatial_domain_endpoint` pads constant samples by 5%, with a one-unit minimum. Both saturate outward at the finite binary64 limits. Returning one endpoint per call lets the generated scalar backend preserve the original signed-zero bits on increasing spans.

Extent scans, the choice to include zero for bars and filled areas, and the extra cell spacing for spatial bars remain in the layout host. The device axes overlay still uses its supplied ranges. The visual graph and finite fixture receipt identify the appropriate checked reference operation under `backend/layout_domain` and in the `layout` dependency group.

The [paired layout protocol](layout-benchmark.md) compared builds before and after the domain helpers on the same Raspberry Pi 5, using Node 26.13.1 pinned to one core. Thirty-one timed pairs after six warmups produced identical scene geometry and metadata for all three standard workloads. A separate check matched the full scenes for eight constant-domain cases across the same builds, including the smallest subnormal and both finite extremes.

| Workload | Before p50 / p95 (ms) | After p50 / p95 (ms) | Median per-pair ratio |
| --- | ---: | ---: | ---: |
| 4,096-row numeric histogram | 5.10 / 5.82 | 5.08 / 7.60 | 0.997 |
| 1,024-row spatial line | 3.50 / 11.26 | 2.96 / 11.39 | 0.998 |
| 768-row spatial scatter | 1.42 / 2.32 | 1.42 / 2.61 | 1.003 |

The median per-pair ratios were close to one. The full path includes host serialization and geometry copying, and the tails varied across runs. These observations do not isolate the two scalar endpoint calls.

Run the compiler and reference layout regression tests with ordinary Cargo:

```sh
CARGO_BUILD_JOBS=1 cargo test --locked -p viz-lang-compiler --test cartesian_ticks
CARGO_BUILD_JOBS=1 cargo test --locked -p viz-runtime --lib plane::tests
```
