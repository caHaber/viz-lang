# Local performance on Raspberry Pi 5

These measurements were made on one 8 GB AArch64 Pi with four Cortex-A76 cores. Native GPU work ran on V3D 7.1.10.2 through Vulkan (Mesa V3DV). The browser measurements below use Chromium 156.0.8078.129 for Canvas and Node 26.13.1 for V8. Separate Chromium 160 SwiftShader checks exercise WebGPU correctness on a software adapter. The machine reached its thermal limit during development. Timing varies with temperature, competing work and the browser. The figures below describe individual workloads on this host.

## Resident linked redraw

The release comparison uses the initial checkout (`0a16ef2`) and an intermediate build of the linked renderer. Six runs per revision alternated order. Each warmed up twice and timed 31 brush changes on a 768 × 512 target with 32 histogram bins. Each change includes waiting for queue completion. The table pools 186 samples per revision and size, with median and nearest-rank p95 in milliseconds.

| Rows | Initial p50 / p95 | Intermediate p50 / p95 | Explicit selected count |
| ---: | ---: | ---: | ---: |
| 65,536 | 4.314 / 9.577 | 4.286 / 10.758 | 16,384 |
| 1,048,576 | 71.257 / 135.729 | 56.472 / 123.250 | 262,144 |

Both versions recorded zero automatic readback. Setup, uploading the three f32 input columns, projection, initial drawing and the final counter inspection were outside the timed loop. Shorter paired runs produced different rankings. Treat the spread and the smaller workload's p95 regression as reasons to repeat on the deployment device. The [density measurements](linked-density.md) use a different viewport and optional linked charts.

## Browser and compiler

For this comparison the initial Wasm module had SHA-256 prefix `d990ae925282` and the intermediate 77-study build had prefix `109a7f32a370`. These measurements predate Signal and the resident volume column. Times are p50 / p95 in milliseconds. The gallery grew from 56 studies to 77, and Braid's expanded checked source grew from 1,239 to 1,580 bytes.

| Operation | Samples | Initial | Intermediate |
| --- | ---: | ---: | ---: |
| Precompiled Wasm instance and first terrain check | 31 | 6.187 / 7.667 | 2.587 / 6.522 |
| Warm Braid check | 101 | 0.270 / 0.399 | 0.040 / 0.057 |
| Edited Braid check | 101 | 2.612 / 3.553 | 1.841 / 2.545 |
| Braid graph | 101 | 0.937 / 1.156 | 0.073 / 0.113 |
| Studio summary, 150 rows, three marks, two animation frames | 11 | 920.9 / 971.1 | 709.5 / 760.6 |
| Gallery first decoded hero and two frames, 390 px | 11 | 341.4 / 446.8 | 373.8 / 499.7 |
| Gallery first decoded hero and two frames, 1,280 px | 11 | 396.6 / 512.7 | 411.6 / 506.3 |

The terrain test excludes network and module compilation. Peak observed Wasm linear memory fell from 2,031,616 to 1,441,792 bytes while the module grew from 1,913,222 to 2,981,962 bytes. Studio's delivered bodies grew from 2,705,263 to 4,584,238 bytes. Gallery loopback traffic at idle before filtering fell from 3,682,965 to 317,049 bytes at 390 px and from 5,223,278 to 487,643 bytes at 1,280 px. The delayed compiler link increased median first-use time from 78.9 to 137.3 ms and from 85.3 to 128.9 ms respectively. The gallery loads without starting the compiler. First-image latency did not improve in these runs.

## Repeating a comparison

Keep paired native executables and their matching Wasm and web assets from each checkout. Record the commit, checker, adapter, module size, viewport, sample count and thermal state. Use [the general performance runner](performance.md) for build and CLI baselines. Use the focused runners for individual stages.

```sh
cargo build --release --locked --example bench_linked
target/release/examples/bench_linked 1048576 31
node bench/startup.mjs BEFORE.wasm AFTER.wasm
node bench/linked.mjs BEFORE.wasm AFTER.wasm
node bench/flow-coordinate.mjs target/viz/viz.wasm 36
cargo test --locked -p viz-gpu --test density_line -- --ignored --exact density_line_queue_complete_cost --nocapture
cargo test --locked -p viz-gpu --test histogram_chart -- --ignored --exact checked_histogram_chart_paired_queue_complete_cost --nocapture
```

See the [profile measurements](volume-profile-performance.md) for repeated identical volume queries. A cache hit, a change of selector, a fresh dataset and an export have different costs.

## Whole-library checks

The [full-library benchmark](../bench/library.mjs) ran against the published 63-definition build `67f6bc6` on this Pi. Both runs used the same 3,143,708-byte Wasm compiler and the same release CLI. Each lane had two warmups. Each fresh check uses a new instance of a precompiled Wasm module and the entire canonical standard program. The repeat check uses the same instance and source. The native CLI starts a new process and checks the two applicable integer obligations, `clamp_i64` and `histogram_bin_i64`, using Z3 4.13.3. The other definitions did not receive these proofs.

| Work in milliseconds | Other builds running, 11 samples p50 / p95 | No competing builds, 21 samples p50 / p95 |
| --- | ---: | ---: |
| Fresh Wasm instance and first full check | 45.48 / 68.77 | 24.92 / 33.99 |
| Repeated full Wasm check | 2.61 / 6.06 | 1.54 / 2.25 |
| Inspect 17 chart graphs, compile and validate 46 Wasm modules, exercise bin boundaries and reject a bad edit | 640.79 / 689.11 | 377.73 / 447.20 |
| Native CLI plus proof gate | 146.30 / 181.56 | 77.94 / 107.86 |

The [architecture build](https://github.com/caHaber/viz-lang/commit/7ae6375) added three diagram charts. A second pair of runs checked all 66 definitions in six modules using the 3,177,445-byte Wasm compiler with SHA-256 prefix `646634e6ec61`. The release CLI and Wasm reported identical definition IDs. The proof gate covered the same two integer obligations. The Pi was warm at the start of the quieter run and reported a soft temperature limit at the end. Treat these as feedback times for the stated workloads. The chart count and compiler changed between builds.

| Work in milliseconds | Browser regressions running, 11 samples p50 / p95 | No competing builds, 21 samples p50 / p95 |
| --- | ---: | ---: |
| Fresh Wasm instance and first full check | 42.77 / 55.88 | 24.65 / 27.58 |
| Repeated full Wasm check | 2.58 / 2.87 | 1.54 / 1.95 |
| Inspect 20 chart graphs, compile and validate 46 Wasm modules, exercise bin boundaries and reject a bad edit | 607.27 / 656.59 | 358.96 / 428.00 |
| Native CLI plus proof gate | 150.14 / 170.11 | 76.58 / 80.03 |

The compiled program and compiler have separate SHA-256 values in the machine-readable report. The artifact and checkout must match. These workloads exclude browser startup, GPU execution and the full test suite.

```sh
npm --prefix viz run test:library
cargo build --locked --release --bin viz
npm --prefix viz run build
node bench/library.mjs target/viz/viz.wasm target/release/viz 21
```

## Linked normalization

The paired release benchmark used the same driver and locked dependencies in two intermediate builds, immediately before and after moving the coordinate fraction into a checked definition. It checked each full projection, the two complete brush histograms and both RGBA images after the timed region. All matched. It recorded zero automatic readback. Each row count used four process pairs in alternating order with 21 measured updates per process. Times include queue completion. The temperature rose from 80.4 °C during the preceding library run to above 83 °C and a soft temperature limit flag was active during the paired comparison.

| Rows | Before p50 / p95 in ms | Checked normalization p50 / p95 in ms |
| ---: | ---: | ---: |
| 64 | 0.580 / 0.712 | 0.396 / 0.431 |
| 65,536 | 3.790 / 7.565 | 3.773 / 7.536 |
| 1,048,576 | 52.321 / 92.264 | 52.197 / 102.022 |

The two larger medians were close. The million-row p95 increased. This comparison supports output parity and records a cost range on V3D. It cannot establish a general speedup. Run `python3 bench/linked-normalization.py BEFORE AFTER --samples 21 --pairs 4` with the same [driver](../examples/bench_linked.rs) built against each revision.
