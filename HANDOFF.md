# Resume viz-lang on another device

[Gallery](https://cahaber.github.io/viz-lang/) · [Vision and priorities](ROADMAP.md) · [Design](docs/design.md) · [Source research](docs/research/links.md) · [Agent instructions](AGENTS.md)

## Start in a fresh conversation

Open a checkout of `caHaber/viz-lang` and send the following prompt.

> Continue development of viz-lang from this repository. Read AGENTS.md, HANDOFF.md and ROADMAP.md. Check the working tree and latest commits before editing. Preserve the four agent-first guarantees, the Rust migration path, the typed Wasm/WebGPU backend, GPU residency, evidence-backed review and progressive self-hosting. Start from the first unfinished acceptance test in the roadmap. Run its baseline, implement an end-to-end slice, verify it and document measured results and remaining limits.

The default branch is `main`. The commit you check out identifies the source and bundled demos. A running terminal, local servers, unsaved Studio drafts, SQLite projects, device caches and personal settings stay on the original machine. To transfer a particular checked program, use `viz export` and keep its requirements and fixtures alongside it. The exported source alone does not carry SQLite history or the visual rule table. Back up a live store with SQLite's backup facility if its history matters.

## Get a live demo

```sh
git clone https://github.com/caHaber/viz-lang.git
cd viz-lang
git log -1 --oneline
git status --short
node viz/serve.mjs
```

Open [localhost:4173/examples](http://127.0.0.1:4173/examples) on that computer. The loopback server serves the bundled snapshots and prefers rebuilt pages when present. It binds only to the local machine. The [public gallery](https://cahaber.github.io/viz-lang/) works independently of this server. The individual `docs/viz-lang-*.html` demos can also be opened as standalone files. The gallery itself loads a JS module and a Wasm binary over HTTP.

| Local route | What to exercise |
| --- | --- |
| [Studio](http://127.0.0.1:4173/studio#summary) | Select a statistical chart, open Edit, preview a field, apply, undo and export the guarded patch. |
| [Braided field](http://127.0.0.1:4173/studio#braid) | Rotate, brush the projection, brush the histogram, inspect exact counts and clear the selection. |
| [Attractor](http://127.0.0.1:4173/studio#scatter) | Zoom around a feature and click to inspect a point. |
| [Ridge](http://127.0.0.1:4173/studio#surface) | Increase the grid, orbit and inspect the device plan. |
| [Atlas](http://127.0.0.1:4173/atlas#moon) | Find Aristarchus or a landing, switch projection, drag across the date line, zoom and reset. |
| [Orbit](http://127.0.0.1:4173/atlas#orbit) and [launch](http://127.0.0.1:4173/atlas#launch) | Follow a target, play or scrub the profile, switch scale and rotate the perspective view. |
| [Instruments](http://127.0.0.1:4173/instruments) | Scrub the linked synthetic flight and inspect the aircraft mesh. |
| [Proved transform](http://127.0.0.1:4173/proof) | Review the capped latency example with a native proof receipt. |

## Rebuild and verify

Use stable Rust with edition 2024 support, Python 3, Node with npm and a current Chrome installation. Use a WebGPU device for the hardware suites. The original integration host was Apple Silicon with Metal. Other adapters and drivers require their own checks.

```sh
rustup target add wasm32-unknown-unknown
cargo fetch --locked
cargo fetch --manifest-path tools/gpu-conformance/Cargo.toml --locked
npm --prefix viz ci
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
python3 -m unittest discover -s bench -p 'test_*.py'
```

The opt-in Rust tests exercise Z3 and real hardware. The separate conformance crate checks generated shaders on a device. It includes all 60,001 admissible input values for the integer latency example. These checks do not prove arbitrary floating-point programs.

## Fast feedback and measured comparisons

```sh
target/debug/viz check viz/examples/normalize.viz
target/debug/viz fields viz/examples/normalize.viz terrain
target/debug/viz graph viz/examples/normalize.viz terrain
target/debug/viz plan viz/examples/normalize.viz terrain arrow/fixtures/normalized.arrows
target/debug/viz bench --quick --save target/bench/before.json
target/debug/viz bench --quick --baseline target/bench/before.json --save target/bench/after.json
```

A full run also works with `--samples 15` or `--cold-build`. `--cpu-only` skips GPU and browser work. For a standalone headless run, first build `cargo build --release --locked --bin viz` and `node viz/build.mjs`, then run `node bench/headless.mjs 31`. See [measurement scope](docs/performance.md) and [the latest reference run](docs/measurements.md). Establish a fresh comparison on each machine. Do not compare cross-device numbers as a regression gate.

## Public demos

`npm --prefix viz run site` rebuilds the Wasm compiler and standalone apps, checks the proof example, updates gallery previews and verifies Pages under the repository subpath. Run it from a machine with Chrome, WebGPU and Z3. Review the generated changes before publication. GitHub Pages serves `docs/` on `main`. To check the deployed gallery, run the following from the repository root.

```sh
VIZ_PAGES_URL=https://cahaber.github.io/viz-lang/ node viz/tests/pages.mjs
VIZ_ATLAS_URL=https://cahaber.github.io/viz-lang/viz-lang-Atlas.html node viz/tests/atlas.mjs
```

## Where work continues

The first active objective is [progressive self-hosting](ROADMAP.md#1-close-the-self-hosting-loop). See [the standard library](compiler/std), [editor descriptors](compiler/src/editor.rs), [linked compute shader](compiler/src/linked.wgsl), [native linked rendering](runtime/src/linked.rs) and [browser linked rendering](viz/web/engine.js). Performance and schema edits belong in the same review as the chart. Keep the next milestone small enough to demonstrate in Studio, through a semantic proposal and through a headless test.
