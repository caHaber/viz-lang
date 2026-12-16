# viz-lang design review

viz-lang is a visualization language for agents working inside Rust projects. The design test is whether an agent can answer a precise question, propose a small edit and supply evidence that the revised picture still means what its author intended.

For example, change a height transform while keeping the mesh on the GPU. A good review can show which channel changed, whether the units and the source schema still match, which kernel was rebuilt and exactly how many coordinates now cross the device boundary.

## The four principles

| Principle | Working today | Where the guarantee ends |
| --- | --- | --- |
| Code the computer remembers | SQLite stores resolved definitions, immutable content IDs, named revisions, type and effect facts, evidence and validated Wasm/WGSL artifacts. The definition ID includes resolved dependencies. Changing a helper can invalidate its callers' results while allowing reuse of their type checks. | The native store is local. Browser drafts and direct Cargo builds have separate caches. A cold checkout still needs work. A GPU driver compiles pipelines for its own device. |
| Programs you can ask questions | Query callers, signatures, affected laws, group keys, reducers, marks and channels. Ask for a concrete buffer plan. Change an expression by chart, series and channel, or switch the compute policy. Preview yields a semantic diff. | New general expressions are still written in viz-lang. Only selected edits have structural operations. Ordinary Rust crates remain Cargo dependencies. |
| Requirements an implementation cannot ignore | Separate requirements transactions protect laws, contracts and named visual assertions. Tests can constrain units, gaps, categories, group counts, data bounds, individual values, arithmetic precision, residency and transfer budgets. Native Z3 checks supported integer transforms. | Dataset assertions hold for their fixture. Device budgets check the compiler plan for that input. They do not certify frame time, hardware availability, pixel accuracy or a floating-point theorem. A person must choose the right obligations. |
| Usable parallelism | Independent agents work from one base. A transaction checks its read assumptions against the current revision, then applies all checks before publishing. Conflicting or invalid proposals leave the head unchanged. | SQLite serializes commits. Agents can compute and preview independently. A bad shared assumption still needs a design decision. There is no distributed consensus or remote cache. |

The database is the authority for a project initialized with `viz init`. Run `viz export` to project a revision to text and `viz import BASE FILE` to propose a whole-file update. Direct file commands, Studio and Cargo are useful for drafting or gradual adoption. They do not change the store. The store enforces policy through its transaction API, not against a person replacing the SQLite file.

## A checkable example

From the repository root, build the CLI and use a fresh scratch database.

```sh
cargo build --locked
mkdir -p target/review
viz_review() { target/debug/viz --db target/review/terrain.sqlite "$@"; }
viz_review init viz/examples/normalize.viz
viz_review apply examples/residency/require.json
viz_review show terrain
viz_review plan-db terrain arrow/fixtures/normalized.arrows
viz_review preview examples/residency/propose.json
viz_review preview examples/residency/regression.json
viz_review verify
```

The second preview deliberately fails with `E_DEVICE_RULE`. It attempts to move the required GPU work to the CPU. The first preview proposes a new z expression. Neither preview publishes anything. The requirements fixture checks a small grid. The plan query also evaluates the larger Arrow input, where a 49 × 49 mesh has 2,401 projected positions. Reading those positions back would cost 38,416 bytes. The resident path needs zero position bytes for layout. Optional axis labels request a 32-byte summary after drawing. Framebuffer export and individual inspections are separate operations.

```sh
viz_review apply examples/residency/propose.json
viz_review diff 2 3
viz_review render-db terrain arrow/fixtures/normalized.arrows target/review/terrain.png
viz_review web-db terrain arrow/fixtures/normalized.arrows target/review/terrain.html
```

For a statistical example, start a different database with `examples/statistics/latency.viz` and apply `examples/statistics/requirements.json`. This example needs Z3. It checks capping behavior, the time unit, the expected output count and eligibility for guarded integer compute.

## What the language owns

- A chart declares typed columns, an explicit null policy, mark channels and optional computation. Pipelines compose filtering, mutation, grouped statistics and sorting.
- A kernel declares a portable scalar calculation. The compiler lowers it to Wasm and a guarded or approximate WebGPU kernel with typed input, output and workgroup arithmetic. A chart selects eligible parallel work. The runtime chooses the device, creates buffers and submits passes.
- The compiler emits a WebAssembly module with the `viz-lang:webgpu@1` import and a typed descriptor. The browser host binds that import to WebGPU. Native rendering uses wgpu. Naga and wasmparser validate generated code on the native build path.
- The CPU reference path remains important for precision and unsupported operations. Standard WebGPU uses single precision here. The developer explicitly requests it for floating-point charts with `compute gpu;`. Eligible integer code has range and contract guards. A rejected browser batch retries on the reference path when available.
- GPU reduction moves a small result per group back for sorting and layout. Group-key construction and missing-value handling run on the host. Eligible regular surfaces use GPU projection, tiled bounds and procedural triangle rendering. A camera change updates the view without regenerating the mesh.

## What we chose

The surface language combines Rust-style declarations and kernel types with R-style table verbs. The first milestones use statistical charts, explicit missing-value behavior, typed tables, Coastal colors, proof review and Cargo integration. Keep existing libraries in Rust. Move isolated calculations and charts across one at a time, using reference results for comparison.

## How we evaluate it

Measure compiler startup separately from same-process work. Separate the first draw, upload, grouped compute, GPU completion, camera-only redraw and export. Record memory and data-transfer bytes separately. A time without a fixture, backend and timing boundary is ambiguous. Run `target/debug/viz bench --quick` for a local verification pass. See [performance](performance.md), [swarm tests](swarm.md), [transactions](transactions.md), [syntax](syntax.md) and [proof scope](verification.md).

## Design sources

[John A. De Goes's article](https://www.ziverge.com/blog/does-your-coding-agent-need-its-own-programming-language) supplied the four principles. [Blood](https://blood-lang.org/) and [Unison](https://www.unison-lang.org/docs/the-big-idea/) motivate definition storage. [Zero](https://zerolang.ai/concepts/graph-architecture) motivates queryable graph edits. [Vera](https://veralang.dev/) motivates explicit verification assumptions and evidence reuse. [MoonBit](https://docs.moonbitlang.com/en/stable/language/verification.html) is a reference for verification tooling. See the [46-link research index](research/links.md), [Blood review](research/blood.md), [semantic changes](research/graphs.md), [verification research](research/verification.md), [Handwired notes](research/handwired.md), [Wasm and WebGPU specifications](research/wasm-webgpu.md) and [scene standards](research/scene-standards.md).
