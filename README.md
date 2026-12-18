# viz-lang

**An independent, agent-first visualization language with a Rust bootstrap compiler.** Write a chart in a `.viz` file, call real Rust crates through Cargo, and inspect the checked computation before it runs. The compiler emits scalar WebAssembly and WGSL directly. Rust source generation is available for integration. The native GPU runtime uses wgpu.

[Website](https://cahaber.github.io/viz-lang/) · [Learn](https://cahaber.github.io/viz-lang/learn.html) · [Reference](https://cahaber.github.io/viz-lang/reference.html) · [Tutorial](https://cahaber.github.io/viz-lang/tutorial.html) · [Playground](https://cahaber.github.io/viz-lang/playground.html) · [Examples](https://cahaber.github.io/viz-lang/examples.html) · [Architecture](https://cahaber.github.io/viz-lang/architecture.html) · [Performance](https://cahaber.github.io/viz-lang/performance.html) · [Edit a chart](https://cahaber.github.io/viz-lang/viz-lang-Studio.html#summary) · [Project handoff](HANDOFF.md) · [Roadmap](ROADMAP.md)

[![A million points in three linked views](docs/preview/linked.png)](https://cahaber.github.io/viz-lang/viz-lang-Studio.html#braid)

The [braided field](https://cahaber.github.io/viz-lang/viz-lang-Studio.html#braid) links a 3D view, a brushable projection and a histogram. Drag across a companion chart to highlight matching points. The resident path redraws without fetching the point cloud. Asking for the exact count or a picked point is an explicit readback.

| [Lunar orbit](https://cahaber.github.io/viz-lang/viz-lang-Atlas.html#orbit) | [Illustrated launch](https://cahaber.github.io/viz-lang/viz-lang-Atlas.html#launch) | [Attractor](https://cahaber.github.io/viz-lang/viz-lang-Studio.html#scatter) |
| --- | --- | --- |
| [![Earth and Moon on a modeled orbit](docs/preview/orbit.png)](https://cahaber.github.io/viz-lang/viz-lang-Atlas.html#orbit) | [![A spacecraft above Earth's limb](docs/preview/launch.png)](https://cahaber.github.io/viz-lang/viz-lang-Atlas.html#launch) | [![Density of an iterated map](docs/preview/attractor.png)](https://cahaber.github.io/viz-lang/viz-lang-Studio.html#scatter) |

The [compiler roadmap](ROADMAP.md#6-direct-compilation-and-compiler-independence) keeps Rust and Cargo integration optional for authors. It targets a standalone edit and run cycle, direct native code on ARM64 and x86-64, and a compiler written progressively in viz-lang. [Optional native generators](docs/native.md) execute checked scalar functions in memory and emit Linux object files. The [comparison](tools/cpu-lab/README.md) has [ARM64 results](docs/local-performance.md#direct-cpu-experiment-on-arm64) for Cranelift and LLVM.

**Browser requirement**  Live plots require WebGPU. Open the gallery over HTTPS or localhost in a browser with WebGPU enabled. The page displays a warning if it cannot use a device. You can still check programs, inspect plans and run portable CPU computations without a GPU.

## Try it locally

Open [Architecture and goals](http://127.0.0.1:4173/architecture) to follow the compiler and review cycle, inspect a Sankey of selected rows or examine a dependency matrix. Each [diagram](docs/diagrams.md) includes editable .viz source and data, keyboard navigation and SVG export.

A checkout includes the prebuilt examples. Search the [gallery](viz/docs/gallery.md) by name, topic or interaction, follow a dependency through the library, and try numeric functions in both the interpreter and generated Wasm. Studio includes [comparison across two independent tables](viz/docs/comparison.md) and [project snapshot editing](viz/docs/studio-edits.md). With Node installed, run the following from the repository root and open [the gallery](http://127.0.0.1:4173/examples). Use a WebGPU-enabled browser for every live chart, including the planetary atlas. Without WebGPU each plot shows an error while source, checks and tables stay available.

```sh
node viz/serve.mjs
```

The server's front page is the language overview. [Learn](http://127.0.0.1:4173/learn) introduces the language concept by concept, the [reference](http://127.0.0.1:4173/reference) lists every construct, library definition, command and JavaScript entry point, the [tutorial](http://127.0.0.1:4173/tutorial) runs eight checked programs, the [playground](http://127.0.0.1:4173/playground) checks, runs and compiles them in the browser, the [architecture description](http://127.0.0.1:4173/architecture.html) explains the compiler stages, and the [performance page](http://127.0.0.1:4173/performance) shows the language timings, download sizes and chart library comparisons with how each was measured.

From [localhost:4173/examples](http://127.0.0.1:4173/examples), try these connected studies.

- Follow a [single specimen](viz/docs/iris.md) across four Iris charts and a reordered comparison.
- [Measure a gap](https://cahaber.github.io/viz-lang/examples.html?action=interval) in a one-second tide record, [compare two Arrow inputs](https://cahaber.github.io/viz-lang/viz-lang-Studio.html?reviewArrow=sample#envelope), or [replace a histogram calculation](https://cahaber.github.io/viz-lang/examples.html?action=swap) while another chart follows the same brush.
- Brush the [streamed ridge](viz/docs/stream-grid.md) and see each retained sample at its input ordinal. Request one point or inspect the upload and readback counters.
- [Align two voltage traces](https://cahaber.github.io/viz-lang/viz-lang-Signal.html) across a known synthetic delay. Compare the correlation to the observed pairs and inspect the original timestamps.
- [Compare two density lines](https://cahaber.github.io/viz-lang/viz-lang-Stream.html?density=14,10&line=row&compareLine=column,14) in Stream with WebGPU. Pin one line, move the other and read the selected count for a single cell. The charts share one density grid.
- [Follow a buoy across four readings](https://cahaber.github.io/viz-lang/viz-lang-Buoys.html). A typed station key keeps the pin attached through row changes. [See the checked animation](docs/interactions.md#follow-a-station-through-a-data-update).
- [Play the tide outage](https://cahaber.github.io/viz-lang/viz-lang-Studio.html#tide_window). Seek through missing observations, change a reference line and adjust the shaded region with a guarded edit.
- [Play the coastal flight log](https://cahaber.github.io/viz-lang/viz-lang-Motion.html). Pin a sample and follow it through two charts, Studio and the instruments. [Write selection, callouts and animation](docs/interactions.md) in the chart itself.
- [Compare a density row](https://cahaber.github.io/viz-lang/viz-lang-Stream.html?density=14,10&line=row). Drag the line across the map, switch to a column or read one exact selected share. The second plot reuses the resident counts.
- Open [selected fractions](http://127.0.0.1:4173/stream?fraction=8). A [second checked chart](docs/histogram-chart.md) consumes the linked histogram on the GPU. Use [both a histogram and a density line](http://127.0.0.1:4173/stream?density=14,10&line=histogram&compareLine=column,14) to inspect one selection. Compare the [fixed ridge reference](http://127.0.0.1:4173/studio#std_brush_fraction) and cross the [ridge profiles](docs/ridge-profile.md) at the same source ordinal.
- Turn a [thermal plume](viz/docs/volume.md), trace a scalar level through a slice, then inspect the same sample in [Studio](docs/study-profiles.md).
- Open the [shelf isotherm](http://127.0.0.1:4173/volume#strata-surface), clip its lit surface at a sample centre, and [replay the checked frame](docs/volume-surface.md) on native wgpu.
- Adjust the radius of a [geographic match](viz/docs/atlas-match.md) across the date line. Check ties and out-of-range observations.
- Open a [checked station fixture](http://127.0.0.1:4173/studio#fixture_station), edit a chart and inspect the assertions that would block a change. Use [requirement review](docs/requirement-review.md) to propose an assertion change separately.

Use [native gallery discovery](docs/gallery-query.md) to find a checked example by dependency, signature or unit, verify its assets and open a private project. The bundled examples and local server work independently of the latest public deployment.

## Run with the installed executable

Start with `viz capabilities` to see which targets the executable includes. Use [`viz test --std`](docs/session.md#test-an-installed-compiler) for a local test of the bundled library, chart graphs, scalar Wasm and WebGPU modules. It needs no source checkout, device or Rust installation.

With `viz` on PATH, save the [small program](bench/fixtures/standalone.viz) and [its data](bench/fixtures/standalone.json) together. The program checks, runs and exports an offline HTML chart without a Rust toolchain.

```sh
viz check standalone.viz
viz run standalone.viz scale '[2]'
viz wasm standalone.viz scale scale.wasm
viz wgsl standalone.viz scale > scale.wgsl
viz web standalone.viz profile standalone.json profile.html
```

Try [Two gauges, one clock](https://cahaber.github.io/viz-lang/viz-lang-Gauges.html) to compare unevenly timed readings through an outage. Change the number of visible points and see which minutes remain observed on both schedules. Use [`viz align-time`](docs/time-alignment.md) to repeat the measurement.

For repeated edits, keep [`viz session`](docs/session.md) open. Its JSON Lines protocol checks source, runs a function, emits Wasm or WGSL and exposes chart fields and graph data. Use [`preview`](docs/session.md#preview-an-implementation-edit) to check an edit against the fields you inspected. Keep input and output buffers on the device across compatible edits with a [WebGPU session](docs/session-device.md). Each accepted program has an immutable handle. A failed edit leaves the last successful one available. Use [`--cache-dir`](docs/session.md#reuse-scalar-wasm-between-processes) with a trusted directory to retain scalar Wasm across processes. With a native generator included, try `viz jit cranelift standalone.viz scale '[2]'`.

The scalar result is `3.0`. Open `profile.html` in a browser. The [distribution checks](docs/research/direct-compilation.md) explain how to verify a standalone executable, which commands need a device or solver, and how to measure an edit.

## Build from source

To build the bootstrap compiler, install stable Rust and run `cargo build --locked --release --bin viz`. The executable is `target/release/viz`. The following developer example uses the debug build. It accepts JSON or uncompressed Arrow IPC.

```rust
pub kernel normalize(x: f64, max: f64) -> f64 {
    x / max
}

pub chart terrain(x: f64, y: f64, z: f64) {
    compute gpu;
    missing reject;

    rows
        |> mutate(height = normalize(z, 100.0))
        |> surface(x, y, height);
}
```

```sh
cargo build --locked
target/debug/viz check viz/examples/normalize.viz
target/debug/viz graph viz/examples/normalize.viz terrain
target/debug/viz plan viz/examples/normalize.viz terrain arrow/fixtures/normalized.arrows
target/debug/viz render viz/examples/normalize.viz terrain arrow/fixtures/normalized.arrows target/terrain.png
```

The last command needs a compatible GPU. A declared `f64` column retains its source type. The current portable GPU path uses checked narrowing to `f32` and reports the precision boundary. For the semantics, see [language syntax](docs/syntax.md) and [GPU lowering](docs/gpu-lowering.md).

## Change one checked definition

The CLI accepts files and standard input for drafts. Inside a project initialized with `viz init`, SQLite holds the checked revisions. The following example creates a scratch database, adds a residency requirement and previews a change to one channel.

```sh
db=target/tutorial-$$.sqlite
target/debug/viz --db "$db" init viz/examples/normalize.viz
target/debug/viz --db "$db" apply examples/residency/require.json
target/debug/viz --db "$db" show terrain
target/debug/viz --db "$db" preview examples/residency/propose.json
target/debug/viz --db "$db" apply examples/residency/propose.json
target/debug/viz --db "$db" diff 2 3
```

- **Remember work.** Hash resolved definitions and reuse type, law, proof, shader and Wasm evidence when the corresponding inputs still match.
- **Query and edit meaning.** Inspect signatures, callers, columns, chart channels, compute stages and compiler-generated editing controls. Preview a guarded field change before committing.
- **Enforce requirements.** Keep a requirement change separate from implementation work. Check contracts, visual assertions and device budgets against named inputs. A supported integer proof uses Z3. Runtime guards and finite examples carry different evidence.
- **Work in parallel.** Independent changes based on the same revision can land. A conflicting edit fails with a diagnostic and leaves the shared head intact.

Try the [native review](docs/review.md), [transaction protocol](docs/transactions.md) and [swarm tests](docs/swarm.md). The store is local. Use `viz studio-db` to inspect a private project draft and export a guarded browser proposal. Keep [architecture policy](docs/architecture.md) and [visual fixtures](docs/visual-fixtures.md) separate from implementation changes. A [replay manifest](docs/replay.md) lets another checkout reproduce the evidence.

## Bring a Rust project

Use `viz_lang_compiler::build("pricing.viz")` in a Cargo build script. Keep a stable Rust API while moving one function at a time. [The migration example](examples/migration/README.md) tests the same consumer at three stages. [Direct crate calls](examples/direct) and [a typed statistical chart](examples/observatory) show the two integration paths. General Rust code is an opaque boundary to the verifier.

## Build and verify

Run `npm --prefix viz run test:library` with Node and npm for offline feedback from a checkout. It checks the seven source modules against the bundled Wasm compiler, inspects chart graphs, compiles the remaining definitions, tests bin boundaries and rejects a bad change. See the [Pi measurements](docs/local-performance.md) for timing and scope.

For compiler and site development use recent stable Rust with the WebAssembly target, a current Node LTS release, npm, Python 3 and Chrome. Install the [Z3 executable](https://github.com/Z3Prover/z3/releases) on your path or set `VIZ_Z3` as described in the [proof guide](docs/verification.md). The browser compiles and checks programs locally. Solver-backed receipts are produced by the native toolchain.

```sh
rustup target add wasm32-unknown-unknown
cargo fetch --locked
npm --prefix viz ci
npm --prefix viz run build
cargo test --workspace --locked
npm --prefix viz test
cargo run --locked --bin viz -- bench --quick
```

The full GPU and proof checks, build instructions for Pages and headless commands are in [HANDOFF.md](HANDOFF.md). Benchmark reports in `target/bench/` record inputs, environment, raw samples, medians, tail latency and memory measurements. Use [the performance guide](docs/performance.md) for baseline comparisons.

## Explore the implementation

| Area | Entry points |
| --- | --- |
| Language design and trade-offs | [Four principles](docs/design.md), [research index](docs/research/links.md), [Blood](docs/research/blood.md), [handwired](docs/research/handwired.md) |
| Compiler and standard library | [Compiler](compiler/src), [checked charts and kernels](compiler/std), [Direct compilation](docs/research/direct-compilation.md), [Wasm and WebGPU](docs/research/wasm-webgpu.md) |
| Native and browser runtimes | [wgpu](runtime), [Wasm interface](viz/src/wasm.rs), [browser host](viz/web/engine.js), [Arrow IPC](arrow), [incremental streams](docs/streaming.md), [GPU compaction](docs/compaction.md), [source index](docs/source-index.md) |
| Visual tools | [Editor](viz/docs/studio-edits.md), [linked views](viz/docs/dense.md), [atlas](viz/docs/atlas.md), [instruments](viz/docs/instruments.md), [matching](viz/docs/data-matching.md), [paired plots](viz/docs/comparison.md) |
| Scientific views | [Flow](viz/docs/flow.md), [volume](viz/docs/volume.md), [contours](docs/contours.md), [lunar features](viz/docs/lunar.md), [instruments](viz/docs/instruments.md) |
| Data provenance | [Planet imagery](docs/research/planet-maps.md), [atlas records](docs/research/atlas-data.md), [Arrow fixtures](arrow/fixtures/README.md), [mesh](viz/docs/gltf.md) |

This is an experimental language. Standard chart definitions and portable kernels are progressively moving into viz-lang. Rust, WGSL and JavaScript still implement core lowering, layout, rendering and host integration. See [what remains](ROADMAP.md).
