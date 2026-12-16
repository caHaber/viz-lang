# Paired Wasm layout benchmark

Save a baseline Wasm binary at `target/bench/layout-before.wasm`, then pass one or more candidate binaries. The benchmark reads the files and uses the JavaScript host API. It runs without a browser, WebGPU or a native build.

```sh
node bench/layout.mjs target/bench/layout-candidate.wasm > target/bench/layout-comparison.json
node bench/layout.mjs target/bench/layout-before.wasm > target/bench/layout-aa.json
```

Each comparison starts a fresh baseline and candidate runtime from precompiled modules. The checked chart and its `Float32Array` input are prepared once per runtime outside the timed work. The `.viz` charts use f64 columns, and the reference path widens the already stored f32 samples. Each workload gets six warmups and 31 timed pairs by default. The measurement order alternates between baseline first and candidate first. `VIZ_LAYOUT_SAMPLES` accepts an integer from 5 to 201. The JSON includes raw time samples, nearest-rank p50 and p95, per-pair ratios, Wasm binary sizes and SHA-256 hashes, and the Wasm linear-memory capacity sampled before and after layout. That capacity is a high-water allocation for the instance, shared by its workloads.

| Workload | Input rows | Viewport | Result |
| --- | ---: | ---: | --- |
| Numeric histogram | 4,096 | 800 × 480 | 32 bins, 64 triangles |
| Spatial line | 1,024 | 960 × 560 | 1,024 hits, 8,184 triangles |
| Spatial scatter | 768 | 960 × 560 | 768 hits and point glyphs |

The histogram includes both endpoints and the exact internal boundaries of 32 bins between −2 and 2. It also includes samples on both sides of each boundary, separated by 2⁻²⁰. A separate integer-scaled bin calculation supplies the expected count for each rendered bar. The spatial traces are deterministic fractions chosen to be exactly representable in f32. Before timing, the script compares the checked chart identities and complete bound inputs, then requires identical numeric ranges, tick text and placement, hit positions and values, and geometry buffers. It verifies the results again after timing and reports the result hashes.

The operation measured is `runtime.layout(chart, width, height)` through the same host API used for charts. Each call encodes and copies a JSON request, lays out the chart in Wasm, decodes result metadata and copies the geometry buffers. The public host API has no timer for the layout computation alone. Separate controls time host request encoding, result metadata decoding with representative pointer fields, and Float32 buffer copying. The controls omit Rust JSON processing and the Wasm request-memory copy. Their results explain part of the measured cost and are reported separately.

In the first A/A comparison on Linux arm64 with Node 26.13.1 and a Cortex-A76, the two lanes returned identical ranges, labels, hits and geometry. Both used the same 1,932,666 B Wasm artifact with SHA-256 `823510c9853785c06fc54588af83853c62080c164f0292cf826ed6c7b6f74f03`. The measured times are indicative of this host and run load. The A/A spread shows how far two identical builds can differ under the same protocol.

| Workload | Lane A p50 / p95 | Identical lane B p50 / p95 | Encode / decode / geometry copy control p50 |
| --- | ---: | ---: | ---: |
| Numeric histogram | 7.12 / 12.92 ms | 6.98 / 12.46 ms | 4.98 / 0.16 / 0.03 ms |
| Spatial line | 11.07 / 25.23 ms | 11.73 / 23.59 ms | 1.49 / 1.96 / 0.23 ms |
| Spatial scatter | 6.36 / 9.95 ms | 6.66 / 11.93 ms | 1.12 / 1.18 / 0.02 ms |

## Retained layout requests

```sh
node bench/layout.mjs --retained target/viz/viz.wasm > target/bench/layout-retained.json
```

This mode compares regular and retained layout in one runtime from one Wasm binary. Both paths use the same prepared chart. The setup section records a single first-scene observation per path and the retained setup receipt. Repeat timings alternate path order and alternate between wider and narrower viewports. Each pair uses a fresh size, with the same dimensions in both paths. Before sampling, the benchmark checks the first scene and a second viewport. It verifies that later requests preserve both returned scenes and compares every timed regular scene against its retained counterpart.

Repeat byte counters cover the timed interval and exclude registration, the alternate-viewport check, and warmups. They distinguish request bytes, JSON response bytes and geometry copied to the host. The ordinary request uses the full chart payload. The retained repeat uses its handle and size. The geometry copy is still counted separately. A rejected resize must preserve the prior scene and receipt. The lifetime receipt must account for all successful calls and remain readable after close. Memory capacity belongs to the shared runtime.

On the same Linux arm64 host, a 31-pair run used Wasm artifact SHA-256 `a52b5e761463def64dbc9d5f76d1b4a3a08b9bcced8b04c00d41207b38499afb`. All regular and retained outputs matched exactly. The histogram changed its CSS-pixel geometry at the alternate viewport. The spatial scenes preserved their viewport-independent coordinates.

| Workload | Regular p50 / p95 | Retained p50 / p95 | Regular / retained request bytes per resize | Retained geometry bytes per resize |
| --- | ---: | ---: | ---: | ---: |
| Numeric histogram | 5.25 / 5.63 ms | 0.57 / 0.69 ms | 61,157 / 49 B | 3,328 B |
| Spatial line | 6.35 / 8.99 ms | 4.84 / 6.71 ms | 29,575 / 49 B | 393,416 B |
| Spatial scatter | 4.12 / 4.66 ms | 2.90 / 3.25 ms | 22,416 / 49 B | 15,872 B |

The registration requests were 61,171 B, 29,589 B and 22,430 B respectively. The repeat path reduces JSON request traffic. The receipt still records the full geometry copy and reply metadata for each resize.
