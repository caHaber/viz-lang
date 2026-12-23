# Resume viz-lang on another device

[Website](https://cahaber.github.io/viz-lang/) · [Examples](https://cahaber.github.io/viz-lang/examples.html) · [Architecture and goals](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html) · [Vision and priorities](ROADMAP.md) · [Design](docs/design.md) · [Source research](docs/research/links.md) · [Agent instructions](AGENTS.md)

## Checkpoint promoted to main

The work preserved on the `checkpoint/2026-12-16` branch is now on `main`. It adds the 95-study preview with timeline playback, tide gaps, rule and region guides, the finite-result and operand-class policies, the optional cache, the optional native JIT and object CLI, installed library checks, session preview and device operations, keyed Arrow comparison, cross-port consumer replacement, time alignment with the Gauges study, the named x-region brush, the reorganized website and the performance page. The bundled site, `docs/viz.wasm` and the bootstrap manifest were regenerated from the promoted sources.

### Checks on the promoted candidate

These results describe the candidate as promoted. Rerun the affected checks after newer changes.

- `cargo fmt --all -- --check` and both Clippy commands with `-D warnings` passed. `cargo test --workspace --locked --no-fail-fast -- --include-ignored` passed on a Raspberry Pi 5 with Z3 4.13.3 and the V3D Vulkan adapter. The optional native tests passed with both generators: `cargo test --locked --features native-cranelift,native-llvm --test capabilities --test session_native` and the CPU lab's tests.
- `npm --prefix viz run site` rebuilt the pages, gallery data and `docs/viz.wasm`. A CLI rebuilt on that image exported HTML with `viz web` and no `VIZ_WASM` override, and `npm --prefix viz run test:installed` matched its library report with the Wasm compiler's. The library check covered 74 definitions, 20 chart graphs and 54 Wasm modules. The bootstrap comparison matched 48 routing, 36 finite-result and 54 operand-class decisions. The reviewed manifest diff adds the operand-class policy and otherwise changes only the checker, source and canonical identities.
- Under Xvfb with Chromium's SwiftShader WebGPU adapter, the full browser suite of 124 regressions passed. The gallery journey loaded all 95 studies on desktop and phone. `node viz/tests/webgpu-required.mjs --exhaustive` passed 70 cases: a missing API, adapter, device and surface, and a lost device, on each of 14 surfaces. Drawing on a hardware adapter is outside these runs.
- The interpreter argument frame reuse from the checkpoint was removed. Three paired rounds on the Pi measured a saving of 0.07 to 0.08 ms for each fresh native `viz ir` or `viz wgsl` process, about 2 percent, and 0.14 to 0.42 ms for the first numeric request of a fresh Wasm compiler. Later requests and all outputs were unchanged. The gain occurs once per process and did not justify a second interpreter entry point with its own frame, fuel and result rules.
- `node bench/headless.mjs 31` and `node bench/sizes.mjs` measured the promoted build on the Pi, and `node viz/pages.mjs` rendered the performance page from those reports. This run proved library laws with Z3 4.13.3 and the previous report used another Z3 build, so the fresh library check with the solver is not comparable between the two reports.
- The previews in `docs/preview` remain the committed captures, including the hardware WebGPU capture of Gauges. The site build recaptures every preview, and this run's SwiftShader captures were discarded. Recapture previews on a hardware WebGPU adapter.

### Still open

The [remaining checks](ROADMAP.md#after-the-checkpoint) need hardware WebGPU, a second physical machine or new work. Follow the distribution checks in [the native guide](docs/native.md). Run `session_disk` with both optional features enabled, the isolated native session benchmark and the x86-64 object harness, and measure the default binary with `bench/session_cache.py`. Repeat the paired `bench/numeric_guard.mjs` measurement of the finite-result policy after cooldown before drawing timing conclusions. The 32-operation unit-factor fixture shrank from 1,045 to 403 Wasm bytes and the dynamic case stayed at 821 bytes, but the earlier run reached the Pi's thermal cap. Repeat `bench/playback.mjs` without CPU throttling for latency.

### First checks after cloning

Use a separate Cargo target directory for each checkout. Sharing build outputs across checkouts previously reused incompatible Arrow and GPU libraries.

```sh
unset CARGO_TARGET_DIR
cargo build --locked --bin viz
npm --prefix viz ci
npm --prefix viz run build
npm --prefix viz run test:library
npm --prefix viz run test:bootstrap
```

Use the setup and platform dependencies below.

## Paused work and backlog

The full backlog is in [ROADMAP.md](ROADMAP.md#backlog-and-paused-work), with each task key, branch, commit and next action. Three things matter before starting anything:

- The approved compiler chain begins with VIL-48. Its waits are in the backlog section: VIL-89, VIL-90 and VIL-91 run in parallel after VIL-88 merges. Every viz-lang change gets an independent check by a high-intelligence Antigravity model before it merges.
- VIL-46 stays paused as an unbuilt draft at `38d845b`. VIL-42, VIL-37, VIL-43 and VIL-45 were cancelled, so their work is not on main. Their last commits are `2b51f7f`, `c4a1e15` (on origin), `25d6c4c` and `8cee513`. The backlog section lists which refs keep each commit and which two are at risk.
- `main` fails two checks: the CPU lab Clippy `-D warnings` with cranelift and llvm (VIL-73) and the Python 3.9 bench test (VIL-81).

## Start in a fresh conversation

Open a checkout of `caHaber/viz-lang` and send the following prompt.

> Continue development of viz-lang from this repository. Read AGENTS.md, HANDOFF.md and ROADMAP.md. Check the working tree and latest commits before editing. Preserve the four agent-first guarantees, the standalone compiler and optional Rust migration path, the typed Wasm/WebGPU backend, GPU residency, evidence-backed review and progressive self-hosting. Prioritize direct compilation alongside progressive self-hosting. Start with the next unverified acceptance test. Run its baseline, implement an end-to-end slice, verify it and document measured results and remaining limits.

The default branch is `main`. The commit you check out identifies the source and bundled demos. A running terminal, local servers, unsaved Studio drafts, SQLite projects, device caches and personal settings stay on the original machine. To transfer a particular checked program, use `viz export` and keep its requirements and fixtures alongside it. The exported source alone does not carry SQLite history, visual rules or architecture policy. Save `viz rules` alongside it. Use `viz evidence` and `viz replay` to reproduce claims after recreating the corresponding checked revision. Back up a live store with SQLite's backup facility if its history matters.

## Rendering requirement

All live plots require WebGPU. If a device cannot start or is lost, show the warning in the plot and stop drawing. Keep numerical references and headless checks independently useful. Avoid renderer switches, sample replacements and substitute images. [Missing device tests](viz/tests/webgpu-required.mjs) exercise the unavailable path. Run positive interaction and gallery checks on an actual WebGPU API. Identify software adapters in test results and time device work separately from overlay work.

## Review changed data

Use the [session data review](docs/session.md#compare-pinned-inputs) with the two original JSON inputs. The same Rust code backs Wasm and Studio. Diffs count changed slots and distinct category keys, with at most eight indices in each list. They exclude cell contents. Preserve the draft and block transfer on every data identity change, even if review is unavailable. Keep the tests in `viz/tests/data_revision.rs`, `tests/session.rs`, `viz/tests/data-revision.mjs` and `viz/tests/studio-revision.mjs` together.

For [pinned Arrow streams](docs/session.md#compare-arrow-streams) run `viz session` with `review_arrow`, or open [the buoy review](http://127.0.0.1:4173/studio?reviewArrow=sample#envelope). Without a key it compares the original IPC bytes by position across batches. With a [key field](docs/session.md#match-rows-by-an-exact-key) it matches rows by an exact `i32`, `i64` or UTF-8 value and rejects missing, null, duplicate or incompatible keys. Run `cargo test --locked --test session_keyed_arrow` and `VIZ_BIN=target/debug/viz node viz/tests/run.mjs arrow-keyed arrow-keyed-ui` after changing either path. An unavailable comparison never establishes input equivalence. Keep checks and explicit file operations usable when WebGPU is absent. Typed inputs should be generated on demand in this case.

## Compiler self-hosting

The [finite-result policy](docs/compiler-policy.md#finite-results-in-the-numeric-plan) controls optional numeric guards in scalar Wasm and native code. Keep its ID in the affected artifacts. Re-run the 36 descriptors, negative mutations, strict arithmetic comparisons and [paired benchmark](bench/numeric_guard.mjs). The diagram’s **Trace finite checks** action displays the per-operation decision. The [operand-class policy](docs/compiler-policy.md#operand-classes-through-arithmetic) carries known zero and unit operands into that decision. Re-run its 54 descriptors with `cargo test --locked -p viz-lang-compiler --lib numeric_ir::class -- --include-ignored`. Together the three policies decide 138 bootstrap cases.

The [GPU routing policy](docs/compiler-policy.md) is a sealed, checked function in `compiler/std/compiler.viz`. Rust constructs the descriptor and checks shader eligibility. Keep its ID in WebGPU artifact keys. Run the 48-case differential check, the guarded edit, the graph comparison, Z3 mutation and the nine Architecture presets after changes. The browser exposes both the candidate route and the final decision in [Compiler](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#compiler).

Run `cargo build --locked --bin viz`, `npm --prefix viz run build` and `npm --prefix viz run test:bootstrap` from the checkout to reproduce the checked [policy manifest](bench/fixtures/compiler-bootstrap.json). See [how to review changes](docs/compiler-policy.md#reproduce-all-three-decisions) before updating the fixture.

## Standing compiler directive

Treat [direct compilation and compiler independence](ROADMAP.md#6-direct-compilation-and-compiler-independence) as a priority alongside progressive self-hosting. Build the bootstrap compiler with Rust. Protect the standalone user workflow from Cargo, rustc, generated Rust and repository dependencies. Retain optional Rust/Cargo integration. Keep direct Wasm, WGSL and GPU residency intact. Compare Cranelift and LLVM on the [recorded workloads](docs/research/direct-compilation.md) before selecting a native backend. Work toward a shared typed IR, incremental content-addressed builds, JIT and AOT for ARM64 and x86-64, and a self-hosting compiler. Preserve evidence for rejected inputs, diagnostics, numerical behavior, contracts and costs.

Inspect [ordered numeric instructions](docs/numeric-ir.md) with `viz ir FILE NAME` or a session request. The [live trace](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#ir) uses the same plan. Preserve the [baseline workload](docs/research/direct-compilation.md#frozen-numeric-comparison) when comparing new native candidates. Run `cargo test --locked -p viz-lang-compiler --test numeric_ir`, `cargo test --locked --test session` and `VIZ_BIN=target/debug/viz node viz/tests/run.mjs numeric-ir diagram-parity architecture` after changing it.

The installed path now covers file checks, scalar interpretation, portable Wasm, WGSL, GPU launch modules, layout and offline HTML. The CLI embeds the checked-in `docs/viz.wasm`. A mixed runtime stamp fails with `E_WEB_RUNTIME`. After changes to native/browser shared sources or the standard library, rebuild the site **before** building the distributable CLI. Use `VIZ_WASM` only for a trusted matching development override. Rust source generation remains opt-in. The CPU interpreter is distinct from a native machine-code emitter.

```sh
npm --prefix viz run site
cargo build --release --locked --bin viz
python3 bench/session.py target/release/viz --isolate --samples 501 --out target/bench/session.json
cargo test --locked --test session -- --include-ignored
python3 bench/standalone.py target/release/viz --isolate --samples 31 --scratch /dev/shm --out target/bench/standalone.json
VIZ_BIN=target/release/viz node viz/tests/standalone.mjs
node bench/direct.mjs docs/viz.wasm 501 > target/bench/direct.json
```

Use [`viz session`](docs/session.md) for incremental native JSON Lines requests. Eight immutable accepted programs can coexist. On `E_SESSION`, recheck the desired source. The `run` operation interprets scalars. `compile` emits bytes and target metadata. The solver test above requires Z3. Recheck exact artifact equality, fresh and rejected contracts, recovery, independent edits and named helper ordering when changing cache keys. The session stays local and never publishes to a project.

The [pre-backend results](docs/local-performance.md#standalone-tool-and-incremental-compilation) include fresh CLI and warm compiler timings. Isolation uses Linux bubblewrap. Keep the benchmark outside the measured process. Extend the shared typed numeric path with rejected cases and measure the same fixture before and after each new backend. The [direct CPU lab](tools/cpu-lab/README.md) is a separate workspace. Both generators have [AArch64 JIT and AOT evidence](docs/local-performance.md#direct-cpu-experiment-on-arm64). The [optional CLI builds](docs/native.md) share these generators. Exercise both feature-disabled and feature-enabled tests. Run `bench/native_session.py` with `--isolate` and `bench/cross_object.py` for x86-64 emulation. An LLVM build opens libLLVM at the first `llvm` request, so `readelf -d` lists no libLLVM. Run `bench/native_session.py` and `bench/standalone.py` with `--without-llvm` to check that build on a system without the library. Reproduce on physical x86-64 with the same frozen workload and compare exact results and rejected inputs. Keep the default build independent of both generators while the choice remains open. Check disk misses and hits separately with `bench/session_cache.py`.

For a matching follow-up, build the lab outside the timing loop. Use six rounds, 31 batch samples and seven repeat compilations per process. Run `python3 bench/cpu_summary.py target/bench/cpu-native.json --out target/bench/summary.json` to extract the checked statistics. Keep raw process results local. The architecture page embeds the reviewed [ARM64 summary](docs/research/cpu-arm64.json) and its source fingerprint.

## Get a live demo

```sh
git clone https://github.com/caHaber/viz-lang.git
cd viz-lang
git log -1 --oneline
git status --short
node viz/serve.mjs
```

Open [localhost:4173](http://127.0.0.1:4173/) on that computer for the language overview, Learn introduction, tutorial, reference, playground and architecture description, or [localhost:4173/examples](http://127.0.0.1:4173/examples) for the gallery. The loopback server serves the bundled snapshots and prefers rebuilt pages when present. It binds only to the local machine. The [public site](https://cahaber.github.io/viz-lang/) works independently of this server. The individual `docs/viz-lang-*.html` demos can also be opened as standalone files. The gallery itself loads a JS module and a Wasm binary over HTTP.

| Local route | What to exercise |
| --- | --- |
| [Learn](http://127.0.0.1:4173/learn) | Read the introduction in order: what viz-lang is, a first chart, the core ideas, then thirteen concepts, each with a checked program and its command output. |
| [Tutorial](http://127.0.0.1:4173/tutorial) | Follow eight steps from a first function to the standard library. Each program, command and printed output on the page is checked. |
| [Reference](http://127.0.0.1:4173/reference) | Look up every declaration, chart clause, mark, statistic, library definition, `viz` command, JavaScript method and Wasm operation, with checked examples and diagnostics. |
| [Playground](http://127.0.0.1:4173/playground?program=gauge) | Check a program, run a definition in the interpreter and Wasm, compute chart rows on the Wasm reference path (a chart whose contract needs WebGPU shows its labelled CPU reference), compile WGSL and save the module. |
| [Architecture and goals](http://127.0.0.1:4173/architecture) | Follow a frame or a revision, trace a row population and inspect library dependencies. Edit the [diagram](docs/diagrams.md), reject a broken graph and export the last valid SVG. |
| [Trace a chart](http://127.0.0.1:4173/architecture#trace) | Inspect the actual ridge histogram dependencies. Follow a node or paste a local program, then export the chart and edge table. |
| [CPU targets](http://127.0.0.1:4173/architecture#targets) | Pick a generator, switch the kernel and percentile, compare compilation and batch costs, and save the measured ARM64 summary. |
| [Petal range](http://127.0.0.1:4173/studio?specimen=Iris-025#extrema) | Choose Longest twice to visit both tied setosa flowers. Carry one specimen key to the other Iris studies. |
| [Studio](http://127.0.0.1:4173/studio#summary) | Select a statistical chart, open Edit, preview a field, apply, undo and export the guarded patch. |
| [Gallery](http://127.0.0.1:4173/examples) | Search for a field or library operation, inspect its inputs and checked closure in Details, and follow Related studies without fetching the compiler. |
| [Station fixture](http://127.0.0.1:4173/studio#fixture_station) | Review a checked baseline, make a private edit that changes the selected rows and inspect the failed requirement before exporting a passing change. |
| [Date line](http://127.0.0.1:4173/atlas#match) | Adjust the [spherical match](viz/docs/atlas-match.md) radius and inspect a tie, an unmatched record and a pair crossing 180°. |
| [Density maps](http://127.0.0.1:4173/examples?action=density) | Open the [spiral core](http://127.0.0.1:4173/studio?density=16,16#spiral), choose **Brush cell** and then **Inspect cell**. Compare with the [streamed ridge](http://127.0.0.1:4173/stream?density=14,10) after filtering. |
| [Selected fractions](http://127.0.0.1:4173/examples?action=fraction) | Start at [ridge bin 8](http://127.0.0.1:4173/stream?fraction=8). Inspect the point, slice the selected bin and move the projection brush. The [fixed ridge reference](http://127.0.0.1:4173/studio#std_brush_fraction) uses the same initial selection. |
| [Mixed comparison](http://127.0.0.1:4173/stream?density=14,10&line=histogram&compareLine=column,14) | Inspect bin 10 for 99 of 179 selected, then cell (14, 10) for 4 of 4. Each read transfers 32 bytes. Change either index independently. |
| [Ridge transects](http://127.0.0.1:4173/studio#ridge_east) | Move along one profile, cross to the other at the same source cell and open the selected input ordinal in Stream Lab. |
| [Row 101](http://127.0.0.1:4173/stream?study=source-row) | Follow the ring through the three linked panels. Raise the minimum to exclude it, restore it and request the slot separately. |
| [Signal delay](http://127.0.0.1:4173/signal) | Move the delay between two synthetic traces. Follow each observed pair to its original samples and compare with the peak at +0.8 s. |
| [Density line](http://127.0.0.1:4173/stream?density=14,10&line=row) | Move a row across the population map, switch to a column, and request one cell’s selected share. |
| [Recording gaps](http://127.0.0.1:4173/examples?action=interval) | Measure the morning gap, edit the sampling budget and check the original endpoints. The 902-second interval has one second of connected observations. |
| [Swap a histogram](http://127.0.0.1:4173/stream?density=14,10&line=histogram&compareLine=column,14) | Stage the unselected share. Change a slice and try to apply the stale edit. Stage it again and inspect the complementary count without changing the density column. |
| [The gauge went quiet](http://127.0.0.1:4173/studio#tide_window) | Play across five missing samples, reverse the clock and edit the shaded time span or 2 m reference. |
| [Tide gauge](http://127.0.0.1:4173/studio#tide_watch) | Lower the sample budget, verify the three independent extrema and two recording gaps, then save the original 86,400 Arrow rows in Data. |
| [Through the plume](http://127.0.0.1:4173/studio#plume_profile) and [shelf temperature](http://127.0.0.1:4173/studio#shelf_profile) | Choose **Measure interval**, move both ends, locate a voxel in Volume and change axis. Reopen Studio and follow **Open measured axis** to recover the original column, spacing and endpoint values. |
| [Particle speed](http://127.0.0.1:4173/studio#flow_speed) | Step the elapsed-time slider and replay the same seed at the selected time in Flow. |
| [Braided field](http://127.0.0.1:4173/studio#braid) | Rotate, brush the projection, brush the histogram, inspect exact counts and clear the selection. |
| [Iris specimens](http://127.0.0.1:4173/studio?specimen=Iris-051#petals) | Follow the same [specimen](viz/docs/iris.md) into Iris scores or the reversed comparison table. Use Enter to commit a keyboard pick. |
| [Paired plots](http://127.0.0.1:4173/studio#compare) | Inspect one flower in two tables, hide a species, toggle shared axes and export the selected keys. |
| [Spiral](http://127.0.0.1:4173/studio#spiral) | Turn the synthetic disk, press P and move the projection brush with the arrows. Press S for the histogram slice. |
| [Guarded station edits](http://127.0.0.1:4173/studio#station_shift) | Compare 24 synthetic stations, edit both plots, preview and save the checked source. Use a project packet for guarded publication. |
| [Station bands](http://127.0.0.1:4173/studio#faceted_bands), [percentiles](http://127.0.0.1:4173/studio#percentiles) and [sensor trace](http://127.0.0.1:4173/studio#envelope) | Inspect a gap, edit a quantile or vary the extrema-preserving sampling budget on 100,000 synthetic values. |
| [Stream Lab](http://127.0.0.1:4173/stream) | Switch to an ellipse, brush, and follow one accepted ordinal in the [source grid](viz/docs/stream-grid.md). Inspect the 4 B inverse word and any retained 16 B point separately from the distribution markers. |
| [Plume isosurface](http://127.0.0.1:4173/volume#plume-surface) and [shelf isotherm](http://127.0.0.1:4173/volume#strata-surface) | Adjust the level, follow the exact contour through Studio, return to a different voxel and replay the checked native request. Count the mesh quads separately. |
| [Thermal plume](http://127.0.0.1:4173/volume) and [shelf grid](http://127.0.0.1:4173/volume#strata) | Orbit, clip, enable contours and switch axes at the same voxel. Follow the sample into Studio and save the frame request for native reproduction. |
| [Double gyre](http://127.0.0.1:4173/flow) and [circulation cell](http://127.0.0.1:4173/flow#cell) | Release particles, step the field, and compare the selected seed’s checked replay with the retained trails. |
| [Aristarchus](http://127.0.0.1:4173/studio?feature=usgs-380#lunar_features) and [Apollo 11](http://127.0.0.1:4173/studio?feature=apollo-11#apollo_sites) | Follow a stable feature ID from a checked chart to Atlas and back. The two catalogues retain distinct source frames. |
| [Standard library](http://127.0.0.1:4173/examples?def=links%3A%3Alinked_bin#library) | Inspect linked binning, test a boundary and open a caller. |
| [Local data](http://127.0.0.1:4173/atlas#local) and [placed aircraft](http://127.0.0.1:4173/atlas#placement) | Open a GeoJSON scene, change the mesh display scale and try the portable scene downloads. |
| [Attractor](http://127.0.0.1:4173/studio#scatter) | Zoom around a feature and click to inspect a point. |
| [Ridge](http://127.0.0.1:4173/studio#surface) | Increase the grid, orbit and inspect the device plan. |
| [Atlas](http://127.0.0.1:4173/atlas#moon) | Find Aristarchus or a landing, switch projection, drag across the date line, zoom and reset. |
| [Orbit](http://127.0.0.1:4173/atlas#orbit) and [launch](http://127.0.0.1:4173/atlas?t=0.35#launch) | Follow a target, play or scrub the profile, switch scale and rotate the perspective view. |
| [Buoy Watch](http://127.0.0.1:4173/buoys) | Follow North Jetty across four synthetic snapshots, or pin Harbor Outer to inspect a missing reading. |
| [Coastal flight log](http://127.0.0.1:4173/motion) | Pin a sample in either chart, play or scrub elapsed time, then open the same observation in Studio or Instruments. |
| [Coastal instruments](http://127.0.0.1:4173/instruments) and [Basin survey](http://127.0.0.1:4173/instruments#basin) | Scrub the linked synthetic flight and inspect the aircraft mesh. |
| [Proved transform](http://127.0.0.1:4173/proof) | Review the capped latency example with a native proof receipt. |

The [interactive graphics directive](ROADMAP.md#7-make-interaction-annotation-and-animation-part-of-the-language) covers first-class interaction, callout anchors and animation. Keep source identity, animation interruption, reduced motion, device transfers and guarded edit tests in scope.

[Selection and annotation](docs/interactions.md) are checked in chart source. Preserve the semantic field, the qualified easing identity and the explicit limits on reference charts. Never infer that an ordinal in changed or reduced data retains its identity. Run both `interaction` Rust test targets and `VIZ_BIN=target/debug/viz node viz/tests/run.mjs interaction-view interaction-browser dot-motion dot-engine motion buoys`. The [timing harness](bench/interaction.mjs) separates layout, selection and overlay work. [Buoy Watch](docs/interactions.md#follow-a-station-through-a-data-update) carries a unique typed key through reordering, changed values, gaps and absence. Keyed single-series scatter updates upload XY origins once and change a four-byte progress value on each intermediate draw. Keep the pin and hit locations on the same eased clock. Measure setup, traffic and queue completion with [the motion benchmark](bench/motion.mjs).

See [checked playback and annotation tests](docs/interactions.md#reproduce-the-checks). Use `viz plot` for the original duration and gap summary. Keep timing and guides in the presentation group. Retest interruption, device loss, reduced motion, the guide editor and settled offline export.

Run the focused host tests after rebuilding the site and CLI. `consumer-replacement`, `consumer-swap-ui`, `tide-interval-ui` and `gallery-navigation` need WebGPU. The Arrow review and download UI tests deliberately remove WebGPU.

```sh
cargo test --locked --test session_arrow --test gallery_query
cargo test --locked -p viz-runtime --test arrow_revision --test sampling --test sampled_band
cargo test --locked -p viz-gpu --test consumer_replacement -- --include-ignored
VIZ_BIN=target/debug/viz node viz/tests/run.mjs arrow-revision arrow-review-ui arrow-downloads tide-interval tide-interval-ui consumer-replacement consumer-swap-ui gallery-navigation
node bench/consumer_swap.mjs --samples 31 --out target/bench/consumer-swap.json
```

## What is in this checkout

The [gallery index](viz/docs/gallery.md) covers 95 studies, with 115 checked program entries and 106 distinct asset paths. Together they reach all 74 standard definitions. The [query guide](docs/gallery-query.md) shows how to combine actions, library dependencies and typed signatures. Studio opens 65 individual examples and two linked comparisons. Another 28 entries cover specialist scenes and the proof demo. Together they exercise all 20 standard charts and 47 project chart definitions plus a native visual fixture. The 270 related-study links are reciprocal. Source coverage checks compare actual checked closures, mark kinds and dependencies. Generated files live in `docs` and the local build under `target/viz`. The public Pages deployment can lag a local checkout.

Open a gallery closure as a new private project after building native and Wasm from the same sources. The first query only filters metadata. The second checks the example, its dependencies and local asset bytes before writing source to stdout.

```sh
target/debug/viz gallery target/viz/gallery.json --mark sankey
target/debug/viz gallery target/viz/gallery.json --mark line --unit m/s
target/debug/viz gallery target/viz/gallery.json --capability projection-density --action density
target/debug/viz gallery target/viz/gallery.json --capability density-line --action density-line
target/debug/viz gallery target/viz/gallery.json --action compare-lines
target/debug/viz gallery target/viz/gallery.json --action compare-histogram
target/debug/viz gallery target/viz/gallery.json --action interval
target/debug/viz gallery target/viz/gallery.json --action arrow-review
target/debug/viz gallery target/viz/gallery.json --action swap
target/debug/viz stream-review viz/examples/stream-lab.viz streamed_ridge arrow/fixtures/normalized.arrows 2401 --brush 0 0 0.5 1 --density-line row 10 --compare-line column 14 --fraction-bin 14 --fraction-counts
target/debug/viz signal-lag viz/examples/signal/delayed.json viz/examples/signal/request.json
target/debug/viz gallery target/viz/gallery.json --action follow
target/debug/viz gallery target/viz/gallery.json --capability histogram-chart --action fraction
printf 'use std::charts::brush_fraction;\n' | target/debug/viz histogram-plan viz/examples/stream-lab.viz streamed_ridge 2401 - brush_fraction --counted
target/debug/viz stream-review viz/examples/stream-lab.viz streamed_ridge arrow/fixtures/normalized.arrows 2401 --brush 0 0 0.5 1 --brush-fraction --fraction-bin 8
target/debug/viz stream-review viz/examples/stream-lab.viz streamed_ridge arrow/fixtures/normalized.arrows 2401 --brush-cell 14 10 --density-cell 14 10
target/debug/viz gallery target/viz/gallery.json --action slice --depends geometry::isoline_fraction
target/debug/viz gallery target/viz/gallery.json --capability volume-surface
target/debug/viz volume-plan plume target/viz/gallery-data/plume-surface.json
target/debug/viz gallery target/viz/gallery.json --capability volume-contours
target/debug/viz volume-contours plume target/viz/gallery-data/plume-contours.json
db=target/gallery-example-$$.sqlite
target/debug/viz gallery target/viz/gallery.json studio-flow_speed --source flow_speed --assets | target/debug/viz --db "$db" init -
target/debug/viz --db "$db" show flow_speed
```

The [Studio guide](viz/docs/studio-edits.md) and [comparison guide](docs/multiview.md) cover private edits, loading a newer packet and exporting the guarded proposal. The [study profiles](docs/study-profiles.md) explain which inspected values come from CPU replay or original input and which require an explicit GPU transfer.

## Rebuild and verify

Use stable Rust with edition 2024 support, Python 3, Node with npm and a current Chrome installation. Use a WebGPU device for the hardware suites. Local development has used Apple Silicon with Metal and an ARM64 Raspberry Pi 5 with V3D Vulkan. Check each adapter and driver separately. On Linux, a system Z3 4.13.3 executable also worked. The pinned Python solver wheel below may be unavailable on ARM64.

```sh
rustup target add wasm32-unknown-unknown
cargo fetch --locked
cargo fetch --manifest-path tools/gpu-conformance/Cargo.toml --locked
npm --prefix viz ci
npm --prefix bench/browser ci --ignore-scripts
# If Z3 is not installed and the pinned wheel supports your platform
python3 -m venv target/solver
target/solver/bin/python -m pip install z3-solver==5.5.0.0
export VIZ_Z3="$PWD/target/solver/bin/z3"
cargo build --locked --bin viz
node viz/build.mjs
target/debug/viz --version
target/debug/viz std
```

A system Z3 executable also works. Use `VIZ_Z3` to select a specific binary. The shell examples use a Unix-style virtual environment. For Windows, point the variable at the corresponding executable on that system.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --locked -p viz-runtime --target wasm32-unknown-unknown -- -D warnings
cargo test --workspace --locked -- --include-ignored
cargo test --workspace --locked --release -- --include-ignored
CARGO_TARGET_DIR="$PWD/target/conformance" cargo test --locked --manifest-path tools/gpu-conformance/Cargo.toml -- --nocapture
npm --prefix viz test
VIZ_BENCH_TEST_BINARY=target/debug/viz python3 -m unittest discover -s bench -p 'test_*.py'
```

On an 8 GB ARM host, `CARGO_BUILD_JOBS=2 CARGO_PROFILE_TEST_DEBUG=0` keeps the debug test build smaller. Set `CARGO_PROFILE_DEV_DEBUG=0` for matching development tools. Build the native executable and Wasm from the same working tree before exchanging receipts. Changes to compiler source or embedded shaders can change the checker identity even when public syntax is unchanged.

The opt-in Rust tests exercise Z3 and real hardware. The separate conformance crate checks generated shaders on a device. It includes all 60,001 admissible input values for the integer latency example. These checks do not prove arbitrary floating-point programs.

### Browser and device checks on Linux

`VIZ_CHROME_PATH` selects a local executable. The test launcher accepts a JSON array of flags in `VIZ_CHROME_ARGS`. On ARM64 Linux the system Chromium build lacked WebGPU. A Playwright Chromium build with SwiftShader could run the WebGPU integration tests under Xvfb. That exercises the browser API on software. Use native wgpu for hardware results on this host.

```sh
export VIZ_CHROME_PATH=/path/to/chrome
export VIZ_CHROME_ARGS='["--enable-unsafe-webgpu","--use-gl=angle","--use-angle=gl","--use-webgpu-adapter=swiftshader","--enable-unsafe-swiftshader","--ignore-gpu-blocklist"]'
export VIZ_CHROME_HEADFUL=1 VIZ_ALLOW_SOFTWARE_GPU=1
xvfb-run -a npm --prefix viz test -- --no-fail-fast
xvfb-run -a npm --prefix viz test -- webgpu-required mixed-ui volume-interval studio-revision data-revision
node viz/tests/webgpu-required.mjs --unavailable-only
xvfb-run -a npm --prefix viz test -- gallery-index linked linked-density density-ui compact stream-lab stream-reference
xvfb-run -a npm --prefix viz test -- histogram-chart fraction-reference fraction-ui ridge-profile ridge-links
xvfb-run -a npm --prefix viz test -- station-fixture requirements-ui camera-fixture-review snapshot-precision
xvfb-run -a npm --prefix viz run site
VIZ_BIN=target/debug/viz xvfb-run -a node viz/tests/surface-study.mjs
xvfb-run -a node viz/tests/surface-render.mjs
xvfb-run -a node viz/tests/volume-parity.mjs
xvfb-run -a node viz/tests/frame-pacing.mjs
xvfb-run -a node bench/pacing.mjs --rows=65536 --frames=12 --samples=7
VIZ_CONTOUR_GPU=1 xvfb-run -a node viz/tests/contour-links.mjs
xvfb-run -a node viz/tests/gallery-journey.mjs
```

On Linux ARM64, the native runtime keeps one Vulkan instance per process and requests fresh adapters and devices. The [adapter selector](docs/native-adapters.md) tries hardware Vulkan and then hardware GL before software candidates. EGL contexts remain local to each call. This worked around crashes during concurrent device setup and object naming with Vulkan loader 1.4.309 on the Pi. Validation remains enabled in debug builds. A debugger stress run completed 16 batches of four concurrent linked brush tests. That observation applies to this host and loader.

## Fast feedback and measured comparisons

The [routing policy build](docs/local-performance.md#checked-gpu-routing) took 284 ms for the offline test with 71 definitions, 20 chart graphs and 51 Wasm modules on the Pi. A persistent native session measured a 0.043 ms median warm check, 0.552 ms through scalar bytes after an edit and 0.967 ms through a WebGPU module. A fresh check cost 2.246 ms. The table records the thermal repeat, p95 and memory. These timings exclude GPU execution.

The extrema build checked 68 definitions, inspected 20 chart graphs and validated 48 Wasm modules in 279 ms in one local run of `npm --prefix viz run test:library`. The command excludes solver and GPU work. All 28 focused native tests and seven focused browser suites passed. See [grouped extrema](docs/local-performance.md#checked-extrema) for the timings on fixed inputs.

The published architecture build `7ae6375` passed the workspace with 475 tests, including normally ignored checks with Z3, PyArrow and the Pi V3D adapter. The browser used a separate software WebGPU adapter. Disabled-WebGPU checks visited 85 studies at desktop and phone widths. These counts describe that revision. Always rerun the affected checks for newer changes.

See the [Pi measurements](docs/local-performance.md) for the matched release and intermediate workloads, including queue-complete resident updates, Wasm memory and wire costs. Public pages are generated from the same sources with `npm --prefix viz run site`. Select an unused loopback port with `PORT=4174 npm --prefix viz start` if the default port already serves another project. A visitor on a different machine needs an HTTPS origin for WebGPU.

```sh
npm --prefix viz run test:library
node viz/tests/library-fast.mjs target/viz/viz.wasm
target/debug/viz check viz/examples/normalize.viz
target/debug/viz fields viz/examples/normalize.viz terrain
target/debug/viz graph viz/examples/normalize.viz terrain
target/debug/viz plan viz/examples/normalize.viz terrain arrow/fixtures/normalized.arrows
target/debug/viz bench --quick --save target/bench/before.json
target/debug/viz bench --quick --baseline target/bench/before.json --save target/bench/after.json
```

The offline library test compares every checked source definition with the bundled compiler in `docs/viz.wasm`. Run the second command after rebuilding to check the local artifact. For fresh and warm timings, chart and executable coverage and separate release CLI checks with Z3, use `node bench/library.mjs target/viz/viz.wasm target/release/viz 21` after building both artifacts.

A full run also works with `--samples 15` or `--cold-build`. `--cpu-only` skips GPU and browser work. For a standalone headless run, first build `cargo build --release --locked --bin viz` and `node viz/build.mjs`, then run `node bench/headless.mjs 31`. It refuses to start on a busy machine unless `VIZ_BENCH_ALLOW_BUSY=1`, records the machine's load, free memory and, on a Raspberry Pi, temperature and clock limits, and writes `target/bench/headless.json` or the file named by `--out`. See [measurement scope](docs/performance.md) and [the latest reference run](docs/measurements.md). Establish a fresh comparison on each machine. Do not compare cross-device numbers as a regression gate.

### Other focused checks

```sh
cargo test --locked -p viz-lang-compiler --test diagrams
cargo test --locked -p viz-runtime --test diagrams
cargo test --locked --test requirement_transfer --test volume_column -- --include-ignored
cargo test --locked --test linked_proposal --test architecture --test replay --test visual_fixture --test requirement_review -- --include-ignored
cargo test --locked -p viz-lang-compiler --test checkpoint --test links --test histogram_consumer --test histogram_bin --test histogram_proof -- --include-ignored
cargo test --locked -p viz-gpu --test linked --test compact --test linked_brush --test equal_tail --test histogram_chart --test linked_density -- --include-ignored
cargo test --locked --test arrow_stream_gpu -- --include-ignored --nocapture
cargo test --locked --test multiview --test volume_cli --test flow_cli --test flight_cli --test stream_review --test stream_density --test histogram_cli --test gallery_query -- --include-ignored
cargo test --locked -p viz-lang-compiler --test graph_dependencies --test axis_library
node viz/tests/graph-dependencies.mjs target/debug/viz
VIZ_GALLERY_FULL=1 VIZ_GALLERY_GPU=1 node viz/tests/gallery-index.mjs target/debug/viz
node viz/tests/gallery-values.mjs target/debug/viz
VIZ_BIN=target/debug/viz node viz/tests/diagram-parity.mjs
cargo test --locked --test graph_flow
node viz/tests/architecture.mjs
VIZ_BIN=target/debug/viz node viz/tests/requirements-transfer.mjs
node viz/tests/arrow-export.mjs
node viz/tests/flight-plan.mjs target/debug/viz
node viz/tests/volume-profile.mjs target/debug/viz
node viz/tests/contour.mjs target/debug/viz
node viz/tests/deviation.mjs target/debug/viz
VIZ_BIN=target/debug/viz node viz/tests/fixture-review.mjs
VIZ_BIN=target/debug/viz node viz/tests/camera-fixture-review.mjs
VIZ_BIN=target/debug/viz node viz/tests/snapshot-precision.mjs
VIZ_BIN=target/debug/viz node viz/tests/station-fixture.mjs
VIZ_BIN=target/debug/viz node viz/tests/requirements-ui.mjs
VIZ_BIN=target/debug/viz VIZ_GALLERY_GPU=1 node viz/tests/fraction-reference.mjs
VIZ_BIN=target/debug/viz node viz/tests/atlas-match.mjs
VIZ_BIN=target/debug/viz node viz/tests/studio-revision.mjs
VIZ_FLOW_PROFILE_CLI=target/debug/viz node viz/tests/flow-profile.mjs
node viz/tests/typed-layout.mjs
node viz/tests/layout-reuse.mjs
target/debug/viz compare viz/examples/paired.viz viz/examples/paired.json
target/debug/viz flow-plan viz/examples/flow.viz gyre_u gyre_v viz/examples/flow/native.json
target/debug/viz volume-plan plume examples/volume/view.json
target/debug/viz stream-review viz/examples/stream-lab.viz streamed_ridge arrow/fixtures/normalized.arrows 2401 --box -3 -3 0.35 3 3 0.80 --ellipse --cumulative --equal-tail --source-grid 49 --source-row 200 --inspect
node bench/linked.mjs target/viz/viz.wasm
cargo run --locked --release --example bench_linked -- 1048576 15
cargo run --locked --release --example bench_volume -- both 31 512 384
node bench/browser/compare.mjs --transport=rows --out=target/bench/browser-rows.json
node bench/browser/compare.mjs --transport=typed --out=target/bench/browser-typed.json
```

The browser reports compare identical plotted rows using two different Viz transports. Keep each transport in its own reproduction group. See the [browser protocol](docs/benchmark-protocol.md), [cross-host check](docs/reproduce-performance.md), [layout protocol](docs/layout-benchmark.md) and [collaboration guide](docs/collaboration.md). For the Wasm comparison, pass the baseline and candidate Wasm paths in that order. Use separate Cargo target directories for separate source trees, especially when their package versions match.

## Public demos

The browser suite builds once per invocation. Named suites and `--no-fail-fast` are optional. Use `VIZ_BIN` to select a matching prebuilt CLI in tests that consume it. `VIZ_PYARROW` may point to a Python interpreter with PyArrow for an independent Arrow export check. Standalone application navigation is embedded, including the links between public studies. The gallery inspector and example-data URLs still need a loopback or Pages server.

A full browser build uses the native CLI to make a fresh private project for the [station lesson](viz/fixture-lesson.mjs), install its requirements and export a checked packet. Set `VIZ_BIN` to reuse a matching binary. For host-only edits, `node viz/build.mjs --bundle-only` reuses an existing `target/viz/viz.wasm` and validated lesson cache under `target/viz`. A stale or absent cache needs a full build or a matching `VIZ_BIN`. Use a full build after compiler, Rust or shader edits. `node viz/site.mjs --stage` produces the local apps, proof and gallery assets with a source coverage check. It skips thumbnails and the Pages browser check. The [gallery journey](docs/gallery-journeys.md) separately visits every card on desktop and phone, on WebGPU. It checks missing-device states separately.

`npm --prefix viz run site` rebuilds the Wasm compiler and standalone apps, checks the proof example, updates gallery previews, runs the tutorial and site checks and verifies Pages under the repository subpath. Run it from a machine with Chrome, WebGPU and Z3. Review the generated changes before publication. GitHub Pages serves `docs/` on `main`. To check the deployed gallery, run the following from the repository root.

```sh
VIZ_PAGES_URL=https://cahaber.github.io/viz-lang/ node viz/tests/pages.mjs
VIZ_ATLAS_URL=https://cahaber.github.io/viz-lang/viz-lang-Atlas.html node viz/tests/atlas.mjs
```

The overview, Learn, tutorial, reference, playground, examples, architecture and performance pages are rendered from [viz/site](viz/site). The page list in [shell.mjs](viz/site/shell.mjs) drives the shared header and footer, the generated files and the loopback routes, so a new page is one entry and one template in `viz/site/pages`; the tutorial sits under Learn in the header. The tutorial's and the Learn page's programs, commands and expected output live in [viz/site/tutorial](viz/site/tutorial) and [viz/site/learn](viz/site/learn), with unique file names and command ids across both. [reference.mjs](viz/site/reference.mjs) renders the Reference page: the standard library from the catalog in `docs/viz.wasm`, the commands from the help text in `src/main.rs`, and the language and JavaScript tables from [viz/site/reference](viz/site/reference). [api-reference.mjs](viz/tests/api-reference.mjs) fails when a published page is stale or the reference disagrees with the compiler, the library, the CLI or `docs/engine.js`; a change to any of them updates the Learn and Reference sources in the same change. The following commands regenerate the pages from the last build's gallery index, or from `docs/gallery.json` without a Rust build, and check them. Set `VIZ_BIN` to a CLI built from the same commit to also run every printed command. The site check needs Chrome but no GPU.

```sh
npm --prefix viz run site:pages
node viz/tests/tutorial.mjs
node viz/tests/api-reference.mjs
node viz/tests/site.mjs
```

The overview forwards links to the former gallery address, such as `?action=interval`, `?q=` and `#library`, to `examples.html`, and `#compiler` to the same program in the playground.

The performance page is rendered from the committed reports in [bench/reference/performance](bench/reference/performance) by [bench/site-performance.mjs](bench/site-performance.mjs) and [viz/site/performance.mjs](viz/site/performance.mjs), and its charts are drawn by viz-lang from [performance.viz](viz/site/performance.viz). `language-pi5.json` comes from `bench/headless.mjs` and `sizes.json` from `bench/sizes.mjs`, both run on the Raspberry Pi 5 from the same build. Each `scatter-<rows>.json` from `bench/browser/compare.mjs` on a computer with a hardware WebGPU adapter adds that size to the chart speed section; without one the section is absent. Below the headline figures the page lists what is measured and what is not yet: each planned chart speed size, 10,000 and 50,000 points, until its report is committed, and the 100,000 and 1,000,000 point comparisons, which wait for a resident GPU path. No hardware chart speed report is committed yet: the 10,000 and 50,000 point runs need a quiet computer on mains power with a hardware WebGPU adapter. The page build fails on a report that was not quiet, overrode a gate, timed a software adapter or whose summary disagrees with its raw samples; it judges every machine reading again by the quiet limits it states, and shows several sizes only when one computer, browser, adapter and set of library versions timed them. The page's [method](https://cahaber.github.io/viz-lang/performance.html#method) lists the commands. [bench/fixtures/scatter-swiftshader.json](bench/fixtures/scatter-swiftshader.json) and [scatter-swiftshader-4000.json](bench/fixtures/scatter-swiftshader-4000.json) are real comparisons of 2,000 and 4,000 points on a Raspberry Pi with Chrome's software adapter: the report check requires the page to refuse them, and both checks render copies with their gates marked passed to show how two speed sizes appear, never as a speed result. `bench/reproduce_performance.py` compares two such reports from different computers, and its tests read the first. The comparison stops at 50,000 points because the reference layout path refuses more row-series pairs (`viz/src/dense.rs`). The first check needs no browser; the second needs WebGPU.

```sh
node viz/tests/performance-reports.mjs
VIZ_ALLOW_SOFTWARE_GPU=1 node viz/tests/performance.mjs
python3 -m unittest discover -s bench -p 'test_*.py'
```

## Where work continues

The [architecture page](viz/web/architecture.html) uses checked [flow, Sankey and matrix charts](docs/diagrams.md). The generator in [viz/architecture.mjs](viz/architecture.mjs) derives the population and dependency data from the ridge fixture and standard library. The [chart explorer](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#trace) uses the same local dependency table as `viz graph FILE NAME --flow NODE`. Keep the compiler overview, measured native experiment and progress notes aligned with the implementation. [Native volume columns](docs/volume-column.md) have a replayable plan and an explicit inspection command.

[Signal delay](viz/docs/signal.md) uses observed pairs at integer sample offsets and a checked Pearson finalizer. [Linked normalization](viz/docs/linked-normalization.md) and the [bounded Flow step](viz/docs/flow.md) expose their helper identities. In Stream Lab and Studio, compare [rows and columns](docs/linked-density.md) directly on the resident density map. Ridge profiles preserve a measured interval and the original footprint. Volume can draw a live column through the selected voxel from the same 3D texture. Run `node viz/tests/volume-column.mjs` with browser WebGPU enabled to check both renderers.

Use [graph dependency groups](docs/graph-dependencies.md) to scope edits and keep exact definition, checker and input guards for publication. [Checked comparisons](docs/multiview.md) export a `compare-db` packet with rows, chart fields and fixture evidence. Studio checks the original serialized fixture, previews both edits and exports a patch for `viz preview` and `viz apply`. Use the newer-packet review to keep private work, inspect changed assumptions and decide which conflicting edits to keep. The native guard can opt in to a checked rebase of the untouched peer. For an individual JSON snapshot, Studio rechecks the [portable visual assertions](docs/visual-fixtures.md) on both the original and proposed chart. This includes fixed scatter domains, declared axis ranges, provenance and explicit matrix bounds on CPU hit centres. Live camera state, device behavior and pixel comparisons need separate evidence. Exact packet projection preserves large signed i64 values and negative zero. Use `viz --db DB review-fixtures PATCH CHART` to check the full native requirements. Review transfers only after checking that the newer snapshot belongs to the same project. Keep private packets outside Git.

[Native review](docs/review.md) identifies reused and fresh builds. Request `--cold-artifacts` for a fresh build of each lane. The [interaction benchmark](docs/frame-pacing.md) records final input to queue completion for a resident chart, separately from explicit selection inspection.

[Grouped extrema](docs/extrema.md) use checked minimum and maximum pairs on the CPU, in Wasm and in the segmented WGSL reduction. Run `cargo test --locked -p viz-runtime --test extrema`, `cargo test --locked -p viz-lang-compiler --test graph_dependencies` and `node viz/tests/run.mjs extrema iris-links compute`. Use the [matched benchmark](docs/extrema.md#reproduce-the-workload) before modifying the grouping loop. Keep the chart’s automatic readback separate from explicit GPU inspection.

The [layout operations](docs/cartesian-ticks.md), [type-7 interpolation](docs/quantiles.md) and [sample SD and SE](docs/deviation.md) finalizers are generated from checked source. Ordered quantiles, [facets and uncertainty](docs/line-layers.md) and [sampling](docs/sampling.md) execute on the reference path. [Dense tables](viz/docs/dense.md) expose an explicit reference layout path and a separate GPU planner. [Flow](viz/docs/flow.md) and [volume](viz/docs/volume.md) each have native plan and render commands plus standalone browser studies. The [surface plan](docs/volume-surface.md) generates its crossing rule and lighting from checked helpers. The [native benchmark](docs/volume-benchmark.md) times reuse and re-extraction separately. The [contour API](docs/contours.md) extracts isolines in physical sample-centre coordinates. The [lunar charts](viz/docs/lunar.md) keep each feature in its named catalogue.

A [guarded requirements patch](docs/requirement-review.md) can change existing numeric assertions in a pinned JSON fixture. Use `viz requirement-fields CHART FIXTURE` or Studio’s **Edit requirement** to obtain the exact field identities, review the change in isolation and run `viz preview` on the whole project. After a publication, use `viz --db DB transfer-requirements PATCH CHART` or **Review on a newer snapshot**. Review the changed fields and context, keep the original and preview the replacement separately. A successful transfer does not publish it.

Review the `context_changes` object from [requirement transfer](docs/requirement-review.md#transfer-a-private-draft-after-publication) for exact old and new fixed values. Studio receives only portable leaves. Keep [context paths](viz/src/expectation/context.rs) aligned with the [numeric field visitor](viz/src/expectation/fields.rs) and native assertions. Run `cargo test --locked --test requirement_transfer --test requirement_review --test visual_fixture` and `node viz/tests/run.mjs requirements-transfer requirements-ui fixture-review snapshot-precision` after changes.

[Compare two density lines](https://cahaber.github.io/viz-lang/viz-lang-Stream.html?density=14,10&line=row&compareLine=column,14) in Stream or use **Pin a line to compare** in Studio. The [two consumer slots](docs/linked-density.md#compare-two-lines) have separate identities and guards. Their shared producer is charged once. Run `cargo test --locked -p viz-gpu --test density_line --test histogram_chart -- --include-ignored --skip queue_complete_cost` and the `density-line-ui` and `histogram-chart` browser checks.

The [checked histogram consumer](docs/histogram-chart.md) binds a named scatter chart to an existing raw GPU histogram. The [browser controls](viz/docs/histogram-chart.md) work in both Studio and Stream Lab. The [ridge profiles](docs/ridge-profile.md) use an independent, immutable Arrow source, and open only with the matching definition, asset, grid and ordinal.

[Linked density](docs/linked-density.md) counts all and brushed points on a 32 × 32 grid without leaving the GPU. [Studio and Stream Lab](viz/docs/linked-density.md) let you focus a cell, brush it or inspect the counts. The [native command](docs/stream-review.md) accepts a cell brush, an independent slice and optional 12-byte readback. The Wasm compiler's `projectionDensity(source, name, counted)` describes this opt-in recipe. Point rendering remains the default.

The linked helpers now live in [std::links](compiler/std/links.viz) and lower through the [linked shader](compiler/src/linked.wgsl). `viz std`, `show`, `fields`, the gallery and Studio expose them. See [language semantics](docs/visualization.md), [Editor and guarded snapshots](viz/docs/studio-edits.md), [paired plots](viz/docs/comparison.md), [streaming](docs/streaming.md), [compaction](docs/compaction.md), [source ordinals](docs/source-index.md), [architecture requirements](docs/architecture.md), [visual assertions](docs/visual-fixtures.md) and [evidence replay](docs/replay.md).

The standard link shorthand expands to ordinary checked dependencies. An older project that predates explicit linked helpers may need a source export with its original compiler followed by initialization of a fresh checked store. Keep the original store and its requirements for historical queries. Never transplant target caches across checkers.

Continue from the open acceptance tests in [ROADMAP.md](ROADMAP.md). Keep native hardware measurements separate from software WebGPU results. A second machine is still needed to reproduce environment-dependent measurements independently.
