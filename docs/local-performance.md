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

## Standalone tool and incremental compilation

Before introducing direct native code generation, the Pi 5 ran the [distribution protocol](research/direct-compilation.md) with the [standalone fixture](../bench/fixtures/standalone.viz). Its two scalar definitions and line chart use three synthetic rows. Linux ARM64, Node 26.13.1 and a release CLI were used. The old executable had SHA-256 prefix `da34a5a40ca3` and 22,155,200 bytes. The packaged executable had prefix `fe717b4daf2d` and 25,459,976 bytes. The compiler image had prefix `0de00581d058`. Run both harnesses on the same machine before comparing another backend.

The [standalone harness](../bench/standalone.py) ran correctness checks with a new Linux mount and network namespace. Only the packaged executable, shared library directories, device files and a temporary input directory were visible. Type errors were rejected before output and a failed precondition retained its diagnostic. The [browser test](../viz/tests/standalone.mjs) instantiated the emitted scalar modules, checked finite arithmetic and traps, opened the exported HTML with WebGPU disabled and observed zero network requests. A mismatched runtime was rejected before export. The old CLI passed the six core operations and could not export HTML in isolation.

| Fresh CLI operation | Original p50 / p95, ms | Packaged p50 / p95, ms | Packaged peak RSS, median MiB |
| --- | ---: | ---: | ---: |
| Check | 1.77 / 2.47 | 1.92 / 2.12 | 7.08 |
| Interpret one call | 1.81 / 2.62 | 1.82 / 1.96 | 7.06 |
| Emit scalar Wasm | 2.26 / 3.34 | 2.27 / 3.23 | 7.06 |
| Emit and validate WGSL | 2.09 / 3.21 | 2.11 / 2.38 | 7.05 |
| Emit a WebGPU launch module | 2.30 / 3.37 | 2.28 / 2.67 | 7.06 |
| Compute reference layout | 1.95 / 2.61 | 1.89 / 2.22 | 8.09 |
| Export one offline HTML file | Unavailable | 11.10 / 11.89 | 20.48 |

Each timing includes fresh process startup and file I/O, with 31 samples after two warmups. Outputs used Linux shared memory (`--scratch /dev/shm`). The commands rotated through different starting positions. Memory uses five separate BusyBox time trials. The harness excluded filesystem isolation and bootstrap builds from timing. The emitted scalar module, launch module and WGSL matched byte for byte. The builds have different feature sets, and the older run omitted HTML. An exploratory run writing to the Pi's SD card measured a median **185 ms** for the 4,466,850-byte HTML export with large stalls on other file writes. Keep that storage workload separate from the table.

The [incremental benchmark](../bench/direct.mjs) used one in-process compiler with eight warmups and 501 measured rounds. Each round checked the previous source, edited a gain to a new exactly representable value, and checked the edited function and affected chart IDs. An independent guarded function retained its identity. Each edit validated the scalar result, repeated artifacts and the sum of a 4,096-call batch. The program also exercised a type rejection, recovery, a valid guard boundary and a failing Wasm contract. Reported Wasm linear memory after the run was 2,031,616 bytes. This excludes host and device memory.

| In-process operation | p50, ms | p95, ms |
| --- | ---: | ---: |
| Unchanged source check | 0.095 | 0.158 |
| Check one coefficient edit | 0.468 | 0.792 |
| Edit check plus CPU Wasm emission and host compilation | 0.798 | 1.359 |
| Edit check plus WGSL and GPU launch module generation and host module compilation | 0.745 | 1.229 |
| Repeat CPU module request | 0.272 | 0.471 |
| Repeat GPU module request | 0.087 | 0.154 |
| Instantiate scalar module and invoke once | 0.078 | 0.105 |
| 4,096 scalar invocations from JavaScript | 0.112 | 0.151 |

Each combined time sums the corresponding check and emission samples before taking percentiles. The GPU path runs after CPU emission on the same checked program and includes no adapter, pipeline, draw or queue wait. These tests establish the sub-millisecond warm-check goal for this small program. They make no native JIT, AOT, x86-64 speed or whole-compiler self-hosting claim.

## Persistent compiler session

The [agent client](../bench/session.py) drove one [`viz session`](session.md) process on the same Pi 5. It replayed eight warmups and 501 canonical gain edits against the three-definition fixture, including Python 3.13.5 JSON encoding, both pipes, base64 in the reply and JSON decoding. SHA-256 prefixes were `86b90db4f04e` for the 25,814,992-byte release executable and `7959c07aa15b` for the input. Linux reported a peak process RSS of 9.875 MiB during the run. The Pi had no active thermal or frequency limit flags immediately before or after the measurements.

| Request or pair of requests | p50, ms | p95, ms |
| --- | ---: | ---: |
| Check unchanged source | 0.043 | 0.082 |
| Check one coefficient edit | 0.482 | 0.725 |
| Check edit and emit scalar Wasm bytes | 0.549 | 0.855 |
| Check edit and emit WGSL plus WebGPU launch module | 0.962 | 1.361 |
| Repeat scalar compilation | 0.037 | 0.073 |
| Repeat WebGPU compilation | 0.138 | 0.205 |
| Interpret one scalar call | 0.026 | 0.060 |

For each edit, sum the measured check and emission latencies before computing percentiles. The CPU and GPU requests used the same checked handle. A module hit still returns all the bytes. No GPU, Wasm engine or Z3 process was involved in this timed workload. Separate tests executed the scalar Wasm, compared byte-for-byte CLI output, replayed solver obligations and rejected changed contracts. Both the fresh-process and persistent correctness tests passed with Linux filesystem isolation. In a separate 31-sample run with the same executable and shared-memory scratch files, fresh CLI checks took **1.932 / 2.303 ms**, and fresh CLI scalar compilation took **2.297 / 2.659 ms**. The fresh process reads the original file and writes a separate output file. The warm client retains checked definitions.

The [in-process Wasm benchmark](../bench/direct.mjs) also compared a fresh verification on each scalar request (`0de00581d058`) with emission from an immutable checkpoint and a bounded byte cache (`85e09281d2dd`). With 501 samples per image, the new image measured **0.685 / 1.092 ms** from edit to host-compiled scalar module, down from **0.823 / 1.351 ms**. Repeated scalar requests took **0.071 / 0.163 ms**, down from **0.285 / 0.499 ms**. Median check-only time for a new edit rose from 0.486 to 0.530 ms. The WebGPU path measured 0.822 versus 0.781 ms median for check and host compilation. The optimization targets scalar code generation. Keep this comparison separate from the pipe protocol, which ends when the client receives the module bytes.

```sh
python3 bench/session.py target/release/viz --isolate --samples 501 --out target/bench/session.json
cargo test --locked --test session -- --include-ignored
```

## Checked extrema

The [extrema workload](extrema.md) uses two synthetic shapes and matches the source and expected-output digests across all four paths. Measurements below are p50 / p95 milliseconds on the same ARM64 Raspberry Pi 5 with V3D 7.1.10.2 Vulkan. Each lane has 31 samples after eight warmups. The current throttle flags were clear at the sampling boundaries. The first column uses [the frozen workload before the change](https://github.com/caHaber/viz-lang/commit/81a5edb).

| Path and group shape | Original | Checked pairs |
| --- | ---: | ---: |
| Decoded table, interpreter, 1,024 × 2 | 1.046 / 1.094 | 1.011 / 1.029 |
| Decoded table, interpreter, 64 × 256 | 3.980 / 4.292 | 4.144 / 4.839 |
| Decoded table, generated native, 1,024 × 2 | 1.055 / 1.149 | 1.025 / 1.117 |
| Decoded table, generated native, 64 × 256 | 4.029 / 4.415 | 4.110 / 4.493 |
| Full chart with Wasm and JSON, 1,024 × 2 | 7.523 / 8.242 | 7.368 / 8.085 |
| Full chart with Wasm and JSON, 64 × 256 | 26.915 / 29.355 | 26.550 / 28.405 |
| Retained input through GPU queue completion, 1,024 × 2 | 3.712 / 3.869 | 3.644 / 3.735 |
| Retained input through GPU queue completion, 64 × 256 | 0.457 / 0.514 | 0.411 / 0.417 |

An initial implementation called the JSON interpreter for every pair. It took 20.689 ms at the median on 64 × 256 in an 11-sample trial. Decoding the exact checked pair operation once removed most of that cost. The larger decoded CPU table still shows a small median increase and a higher interpreter tail. This single set of paired runs cannot establish a general speedup. The GPU workgroup count scales with groups. Reducing more rows across fewer groups can therefore take less time on this device. See the [separate transfer accounting](extrema.md#what-the-checked-program-controls) before comparing against an interactive chart.

## Moving a keyed scatter plot

[Buoy Watch](interactions.md#follow-a-station-through-a-data-update) uses keyed observations with changing row order. The [paired benchmark](../bench/motion.mjs) used 256 synthetic stations in reversed order at 640 × 420 CSS pixels, a pixel ratio of one and a fixed domain. Each trial created a fresh retained destination layout from the same bound model. One lane submitted the destination once. The other lane drew nine fixed progress values from zero through one using a checked 700 ms linear transition. Every submission ended with an explicit queue completion wait. The harness checked the destination geometry, source keys and device traffic.

The Pi 5 used Chromium 160 under Xvfb and SwiftShader WebGPU. Nine paired trials followed two warmups in each lane. Entries are median and p95 in milliseconds. The timing excludes input parsing, user gestures, callout painting, display composition and real-time playback. The measured work does not predict frame rate on a physical GPU.

| Work | One final draw | Nine progress steps |
| --- | ---: | ---: |
| Layout and matching, per trial | 1.550 / 5.540 | 1.410 / 3.565 |
| Key matching alone, per trial | — | 0.150 / 2.100 |
| Enqueue, per draw | 0.365 / 1.115 | 0.240 / 0.475 |
| Queue wait, per draw | 11.930 / 14.165 | 12.160 / 14.525 |
| Draw through queue completion | 13.045 / 14.415 | 12.445 / 14.720 |
| Entire trial, including all waits | 14.625 / 16.080 | 112.975 / 122.835 |

Both lanes wrote 5,504 bytes of geometry and 160 bytes of settings per trial. Motion added 2,048 bytes of XY origins once and nine four-byte progress values. All 90 submissions together made zero buffer maps or buffer copies. The browser view allows two intermediate draws in flight and samples the monotonic clock again when the queue frees up. A separate WebGPU test checked pixels at both endpoints and the midpoint.

The queue was sensitive to CPU scheduling. With a combined quota of 73% of one core, median wait per animated draw was 86.960 ms. The table uses the run without that limit, with no active throttle flag at either endpoint. The following [selection test](../bench/interaction.mjs) reached the Pi thermal limit. Its 161 uninterrupted frame callbacks took 0.210 / 0.480 ms and all 13 interruptions completed. Treat those timings as observations under load. The older Canvas measurements below have a different rendering path.

```sh
node bench/motion.mjs --wasm target/viz/viz.wasm --rows 256 --samples 9 --out target/motion.json
node bench/interaction.mjs --wasm=target/viz/viz.wasm --samples=13 --layout-samples=5
```

## Moving a selection

The following measurements describe the earlier Canvas renderer. Live plots now require WebGPU. The current harness uses the WebGPU plot and a separate annotation layer. Repeat measurements on the same renderer before drawing performance conclusions.

The [flight log](interactions.md) uses two materialized charts. To isolate one indicator, the [benchmark](../bench/interaction.mjs) binds a synthetic 34-point line, two fixed callouts and one selection label. It changes the selected observation using a 240 ms smoothstep transition. Headless Chromium 156.0.8078.129 on a Raspberry Pi 5 used a 640 × 420 Canvas at pixel ratio 1, Node 26.13.1 and the same Wasm module for both hosts (SHA-256 prefix `d5b1382f3f33`). Each run warmed twice, then measured 13 selections per lane. Both runs began and ended with the current thermal flags clear.

| Browser work, milliseconds | Original median / p95 | Axes on the base Canvas, median / p95 |
| --- | ---: | ---: |
| Start a transition | 1.050 / 1.395 | 0.815 / 1.720 |
| Frame callback during movement, 195 samples | 0.510 / 0.705 | 0.200 / 0.290 |
| Frame callback with interruption, 221 samples | 0.515 / 0.710 | 0.205 / 0.280 |
| Instant selection with reduced motion | 0.635 / 0.695 | 0.465 / 0.535 |
| Replace the model, lay it out and select the destination | 2.255 / 2.380 | 2.035 / 2.255 |

The first implementation measured and painted every axis label on the overlay. Painting axes during the existing base draw reduces the time in a typical callback. The start-time p95 increased in this small sample. The median interval between observed animation frames was 16.665 ms, with 250.2 ms median elapsed to the settled state. The callback time includes the Wasm easing call and Canvas commands. Neither the frame interval nor the callback measures GPU completion.

The uninterrupted work issued 182 scalar easing calls, 13 final callbacks and 13 initial overlay paints. All 13 mid-flight changes interrupted a running transition. Normal, interrupted and reduced-motion selections made **zero new layouts and zero base draws**. The replacement lane made 13 of each. Reduced motion made zero easing calls. No resident WebGPU buffers were part of this reference workload.

Five interleaved layout samples per variant used the same 20,000 observations. The medians to create a retained layout with zero, two and eight static annotations were 38.59, 39.29 and 39.58 ms. The corresponding resize calls took 10.33, 10.60 and 10.93 ms. The harness checks matching triangle, line and dot byte digests before timing subsequent layouts. Results include Wasm boundary work and hit materialization. The small spread is insufficient to establish a repeatable large-data speed difference.

```sh
node bench/interaction.mjs --wasm=target/viz/viz.wasm --samples=13 --layout-samples=5 > target/interaction.json
```

## Direct CPU experiment on ARM64

The [CPU lab](../tools/cpu-lab/README.md) compares Cranelift 0.138.1 and LLVM 19.1.7 on the [four frozen functions](research/direct-compilation.md#frozen-numeric-comparison). The [architecture diagram](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#targets) reads the [checked summary](research/cpu-arm64.json). This is a separate experimental executable. The installed `viz` tool still interprets native scalar calls.

A Raspberry Pi 5 ran six rounds on Linux AArch64. Each generator used generic target features and received the same checked plan. Per generator and function, six first compilations took place in fresh processes. Each process then repeated compilation seven times. First compilation starts with the plan available, excludes process startup and parsing, and ends with a callable address for JIT or object bytes for AOT. The repeat path constructs fresh generator state. The driver alternates generator order and rotates the C control. The first-call times are separate from these measurements.

| Time in ms, median / p95 | First JIT | Repeat JIT | Repeat ARM64 object |
| --- | ---: | ---: | ---: |
| Affine · Cranelift | 0.464 / 0.483 | 0.272 / 0.350 | 0.212 / 0.264 |
| Affine · LLVM | 6.335 / 6.846 | 5.325 / 6.956 | 4.730 / 6.556 |
| Window · Cranelift | 0.422 / 0.446 | 0.259 / 0.350 | 0.172 / 0.200 |
| Window · LLVM | 5.924 / 6.426 | 4.950 / 5.392 | 4.524 / 5.028 |
| Contrast · Cranelift | 0.540 / 0.621 | 0.378 / 0.485 | 0.289 / 0.344 |
| Contrast · LLVM | 7.217 / 8.019 | 5.880 / 6.429 | 5.480 / 5.919 |
| Guarded · Cranelift | 0.527 / 0.592 | 0.347 / 0.460 | 0.262 / 0.287 |
| Guarded · LLVM | 6.594 / 6.905 | 5.626 / 6.260 | 5.241 / 5.968 |

The link step dominated AOT setup for these small functions. Running the system C driver and linker on the prebuilt runner and one generated object took 19.20–20.19 ms across medians. The Pi executed the ARM64 artifacts. Both generators emitted deterministic ARM64 and x86-64 objects over the measured rounds. The foreign objects passed ELF architecture and symbol inspection. Physical x86-64 execution is still open.

Each batch below includes 4,096 scalar invocations, status accumulation and checksum work. Each of the six processes warmed up eight times and recorded 31 batches, giving 186 samples per cell. Compare JIT columns together and the three linked columns together. The Rust JIT harness calls through an entry pointer. The linked objects use direct calls in a shared C runner. The [handwritten control](../tools/cpu-lab/baseline.c) includes finite checks, contract statuses and ordered ties. GCC 14.2 compiled that control separately at O2, with fast math and floating-point contraction disabled.

| Batch in µs, median / p95 | JIT Cranelift | JIT LLVM | Linked Cranelift | Linked LLVM | Linked C |
| --- | ---: | ---: | ---: | ---: | ---: |
| Affine | 20.981 / 21.444 | 27.352 / 38.629 | 20.537 / 20.555 | 19.685 / 20.352 | 18.815 / 18.945 |
| Window | 20.074 / 21.833 | 20.537 / 20.555 | 17.130 / 17.148 | 15.408 / 15.648 | 16.277 / 16.296 |
| Contrast | 31.370 / 31.537 | 30.777 / 30.925 | 30.546 / 30.778 | 27.407 / 27.425 | 28.407 / 28.481 |
| Guarded | 29.388 / 29.463 | 27.352 / 27.741 | 27.453 / 27.667 | 22.296 / 23.148 | 23.333 / 23.481 |

Cranelift had lower JIT setup cost on all four. The faster JIT execution varied with the arithmetic. Linked LLVM was within 6% of the C control by median in all four, including a slower result on affine. These small, hot functions provide little evidence about vector work, whole programs or rendering.

The JIT process read its own Linux VmHWM after compilation and execution. Peak observations ranged from 49.5 to 49.6 MiB with Cranelift and 61.4 to 61.6 MiB with LLVM. Both libraries were available in the same lab executable. The linked runner observed 1.47–1.52 MiB. The parent process's wait4 peak can also include the launcher before exec. It is kept separately in raw reports. No browser test or background build ran during timing. The driver sampled 77.65 and 81.5 °C and flagged this as a warm run. The Pi's current throttling flags were clear at the start and end. These snapshots cannot exclude brief clock changes.

The experiment verified all 25 frozen inputs, 36 additional non-finite inputs and the 4,096-row batch for each applicable method. Failure paths leave the output untouched. There is no default CPU generator yet. Reproduce on both physical architectures, extend the admitted IR and retest rejected source and diagnostics before making that decision.

## Loading LLVM on demand

A `viz` built with both native generators used to record `libLLVM.so.19.1` as a load-time dependency, so every process loaded LLVM before reading its arguments. The [CPU lab](../tools/cpu-lab/README.md) now opens the library at the first `llvm` request in a process. [Native code generation](native.md) describes the behavior without the library.

On the same Pi 5, four release executables were compared: the default build without native generators, a Cranelift-only build, and builds with both generators linked at load time and loaded on demand. Each round ran 201 `viz --version` calls, the [standalone harness](../bench/standalone.py) with 31 samples and the [session client](../bench/session.py) with 501 samples per executable. The order rotated between three rounds. Each value is the median of the three round medians.

| Measurement | Default | Cranelift only | Both, linked at load | Both, on demand |
| --- | ---: | ---: | ---: | ---: |
| Dynamic relocations at startup | 337 | 339 | 14,336 | 339 |
| `viz --version`, ms | 1.16 | 1.43 | 14.13 | 1.41 |
| Fresh check, ms | 3.78 | 3.78 | 15.69 | 3.71 |
| Fresh check peak RSS, MiB | 7.6 | 8.1 | 50.6 | 7.6 |
| Session, warm check, ms | 0.060 | 0.083 | 0.059 | 0.057 |
| Session, edit through Wasm bytes, ms | 0.79 | 0.98 | 0.78 | 0.75 |
| Session peak RSS, MiB | 10.6 | 11.0 | 52.2 | 10.9 |

The Pi was not idle. Load averages were 3.2–9.1, the processor reached 74.7–87.3 °C and the soft temperature limit flag was set at times. Every build measured slower than in the earlier sections. A second run alternated the four executables on every sample for 300 cycles. The on-demand build took a paired median of 0.13 ms longer than the default build for `viz --version` and 0.12 ms longer for a check, within interquartile ranges of about 0.7 and 1.6 ms. The build linked at load took 15.6 and 15.8 ms longer than the on-demand build. HTML export times were too noisy to compare.

Both builds with two generators produced byte-identical ARM64 and x86-64 objects for the four frozen functions. The lowering identity in generator metadata changed for both generators because it covers the loader source.

```sh
readelf -d target/release/viz | grep NEEDED
LD_DEBUG=statistics target/release/viz --version
python3 bench/standalone.py target/release/viz --without-llvm --samples 0
python3 bench/native_session.py target/release/viz --without-llvm
```

## Checked GPU routing

On the same Pi 5, [the earlier build](https://github.com/caHaber/viz-lang/commit/ac8df59) selected stage and precision with Rust branches. The [checked policy](compiler-policy.md) parses and checks a sealed `.viz` function and evaluates a 48-entry table once per compiler instance. Existing operations still run through their previous shader generators.

The paired run used release executables and matching Wasm builds. Linux bubblewrap validated the standalone path. Timing ran outside the wrapper. [Native sessions](../bench/session.py) and [Node's Wasm compiler](../bench/direct.mjs) had 8 warmups and 501 samples each. The [standalone process test](../bench/standalone.py) had 31 timed calls per operation. Both versions used the same source digests and measurement definitions. Each value below is median / p95 in milliseconds.

| Operation | Earlier | Checked policy |
| --- | ---: | ---: |
| Native session, warm check | 0.043 / 0.069 | 0.043 / 0.074 |
| Native session, changed definition | 0.479 / 0.680 | 0.484 / 0.744 |
| Native session, edit through Wasm bytes | 0.546 / 0.816 | 0.552 / 0.880 |
| Native session, edit through WebGPU module | 0.955 / 1.280 | 0.967 / 1.445 |
| Native session, interpretation | 0.028 / 0.055 | 0.027 / 0.063 |
| Wasm compiler, warm check | 0.096 / 0.171 | 0.098 / 0.173 |
| Wasm compiler, edit through scalar module | 0.667 / 1.205 | 0.694 / 1.205 |
| Wasm compiler, edit through WebGPU module | 0.789 / 1.357 | 0.828 / 1.343 |
| Wasm, 4,096 scalar calls | 0.113 / 0.251 | 0.113 / 0.248 |
| Fresh process, check | 1.978 / 2.656 | 2.246 / 2.726 |
| Fresh process, emit Wasm | 2.331 / 3.099 | 2.575 / 2.914 |
| Fresh process, emit WGSL | 2.167 / 2.560 | 2.420 / 2.744 |
| Fresh process, export HTML | 11.793 / 14.024 | 12.206 / 13.026 |

The native session includes Python serialization, pipes and full responses. Each edit-to-target sample adds that edit's check and emission requests. Emission stops at bytes, before device dispatch. Session peak resident memory was 9,715,712 and 10,469,376 bytes respectively. Wasm linear memory ended at 2,031,616 and 2,097,152 bytes. The standalone binary grew by 4,648 bytes. The Wasm compiler grew by 8,587 bytes.

An initial run reached the Pi's thermal cap and measured 0.053 ms for the new native warm check. The table uses a separate pair with no active throttle flags at any of four checks per build. The new build ran first at 77.65–80.95 °C and the earlier build second at 76.55–81.5 °C. These are local observations. They do not isolate any one cause of the roughly quarter-millisecond increase on fresh checks and emissions.

One offline `test:library` pass took 283.9 ms on the new build for 71 definitions across seven modules, 20 chart graphs, 51 validated Wasm modules, bin edges and a rejected edit. The earlier 285.6 ms pass exercised one fewer function. Neither run contacted a solver or drew a frame. The [bootstrap comparison](compiler-policy.md#reproduce-the-table) separately checks interpreter results and direct Wasm bytes.
