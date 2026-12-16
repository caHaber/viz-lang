# Vision and roadmap

**Build an agent-first programming language specifically for visualization.** A person describes the picture and the rules it must preserve. An agent can discover a suitable definition, change a channel or transform, preview the consequences and commit a checked result. A Rust project can adopt one function at a time. A browser can compile the same chart locally.

The primary test of the language is its own visualization library. A chart should own the typed path from input to pixels, including how rows move between Wasm and WebGPU. The developer should not have to initialize a device, write binding code, schedule a dispatch or copy coordinates back just to set up the next plot.

## Decisions to preserve

| Decision | Direction |
| --- | --- |
| Identity | **viz-lang**, CLI **viz**, source files **.viz** only. One source extension throughout Cargo, the agent API, Studio, examples and downloads. |
| Syntax | Rust-style typed declarations and chart blocks, R-inspired pipes and table verbs. Type columns and name transformations. Every chart chooses what to do with missing data. |
| Rust | Work inside Cargo, retain existing crates and public APIs, migrate one function at a time. Start with self-contained examples using real dependencies. |
| Targets | Rust and Wasm for CPU execution. Generated WGSL validated with Naga. Native wgpu is foundational. Browser code binds WebGPU directly through the compiled ABI. |
| Verification | Prefer proved transforms where the model supports them. Give runtime guards, finite laws, device conformance and measurements separate labels. Requirements have their own change operation. |
| Interaction | The Coastal palette, readable labels, useful keyboard and touch controls, linked views, brushing, selection, time scrubbing and genuine 3D camera motion. Studio should discover controls from the compiler. |
| Performance | Treat compilation, data movement, rendering and memory as design constraints. Make claims reproducible on a named workload and machine. Prioritize headless checks and warm redraws. |
| Scope | Statistical charts first, then dense 2D and 3D scenes, maps, scientific coordinates, lunar and orbital views, instruments and arbitrary placed geometry. Keep general-purpose functions available when useful. |
| Self-hosting | Move visualization semantics into checked library definitions as the language becomes expressive enough. Keep the low-level trusted runtime small and auditable. |

## The four properties

1. **Remember checked work.** The native project store is a database of resolved, typed definitions. Names and text are projections. Reuse evidence only when the content, dependencies, checker, target, proof model and relevant inputs still agree.
2. **Ask semantic questions.** Expose signatures, callers, schemas, units, marks, kernels, device plans and editable fields. Agents should send compact, hash-guarded proposals with precise diagnostics.
3. **Make requirements enforceable.** An implementation change cannot quietly weaken a law or a performance requirement. Keep the statement of intent, inputs, assumptions and level of evidence inspectable.
4. **Make parallel work safe.** Check proposals against a snapshot. Accept independent edits from a shared base, reject stale assumptions, and publish a whole checked revision atomically.

See the [design review](docs/design.md) for a running example and limitations, and the [source index](docs/research/links.md) for the 46 supplied links. [Blood](docs/research/blood.md), [Unison and semantic edits](docs/research/graphs.md), [verification systems](docs/research/verification.md), [WebGPU and Wasm](docs/research/wasm-webgpu.md), [open scene formats](docs/research/scene-standards.md) and [handwired](docs/research/handwired.md) informed this direction.

## Working baseline

| Area | Working now | Limit to keep visible |
| --- | --- | --- |
| Authoring | Parser, checker, formatter, pure interpreter, Cargo generation, graph and field queries, checked SQLite transactions and browser drafts | Store authority covers initialized projects. Studio drafts, Rust integration code, shader templates and ordinary Git edits remain outside that transaction boundary. |
| Standard library | 14 chart definitions, including all 12 current primitive mark families, and 13 kernels in [compiler/std](compiler/std) | One standard integer kernel has full solver evidence. Most other transforms are checked at runtime. Primitive rasterization, layouts and interaction machinery are still host code. |
| Compute | Typed plans, device-resident transforms, filters, reductions, mesh generation, GPU bounds, linked brushing, WGSL validation, Wasm modules and native wgpu | Schema work, group keys, sorts, selected reductions and some layouts still use the CPU. A filter can mask rows without physically compacting a buffer. Some views read small metadata. |
| Data | Uncompressed Arrow IPC file and stream inputs, numeric and text columns, validity maps, metadata, dense typed arrays, keyed and geographic matching | A borrowed Arrow slice can still require normalization, packing or a device upload. There is no universal zero-copy guarantee. |
| Visuals | Statistics and intervals, density attractor, million-point braided field, surfaces, globes, orthographic and flat maps, elliptical motion, flight instruments and a glTF subset | The atlas uses a spherical display. The orbit is a mean educational model and the ascent is fictional. Metadata from different frames is preserved. General frame conversions and high-fidelity ephemerides remain separate work. |
| Measurement | Headless checks, CLI and Wasm timings, queue-complete drawing, explicit transfer accounting, memory metrics, reproducible baseline comparisons | Numbers depend on the environment and workload. Process RSS excludes dedicated GPU memory. A clean comparison with other visualization systems is still open. |

## Next work, in priority order

These are proposed implementation steps. A goal is complete when its evidence can be reproduced from a fresh checkout.

### 1. Close the self-hosting loop

- Move a useful remaining behavior, starting with the linked histogram's bin and selection semantics, into a typed standard-library definition consumed by the compiler and Studio. Keep the optimized backend behind the same semantic interface.
- Make the new definition queryable through `viz std`, `show`, `fields` and the browser catalogue. Make the caller graph reach it. Exercise a change that must invalidate a dependent chart and one unrelated change that must reuse evidence.
- Expand the verified transform set with explicit input domains. Test endpoints, empty selections, ties, non-finite inputs, constant domains and overflow. State the difference between an integer theorem and floating-point tolerance.
- Acceptance requires a native and browser parity test, a graph proposal with before/after evidence and a performance comparison. Preserve the no-automatic-readback claim for the linked resident path.

### 2. Make the compute graph composable

- Expose persistent typed intermediate buffers, texture formats, ownership and synchronization across passes. Map, filter, compact, reduce, bin and draw without a host round trip whenever the stage supports it.
- Include per-stage placement, actual transfer bytes, peak live buffers, optional inspection work and explicit fallback reasons in a single review report. Carry device precision and limits into diagnostics.
- Add incremental Arrow record-batch ingestion with bounded backpressure, buffer reuse and tests for offsets, null bitmaps, metadata and unsupported encodings. Measure first upload and repeated reuse independently.
- Acceptance requires parity on fixtures and boundaries, a million-row end-to-end stream test and evidence of zero automatic coordinate readback across interaction frames.

### 3. Make Studio a complete agent client

- Bind a Studio session to a checked project snapshot. Keep drafts private, show conflicts against a moving head and let the user export or submit the exact proposal they inspected.
- Derive new controls from typed fields. Add linked selection across independent plots by stable row identity, shared scales, category filters and consistent unit-aware tooltips.
- Visual requirements should include named datasets, gaps, scale and unit agreement, clipping, selection membership, camera bounds and optional image comparisons.
- Acceptance requires two independent editors succeeding from one base and a competing edit being rejected without publishing a partial state.

### 4. Expand the scene library without losing portability

- Grow the statistical library with distributions, facets, layered uncertainty and large-data sampling policies. Add volumes, vector fields, trajectories, placed meshes, multiple coordinate frames and better lighting.
- Prefer documented open formats when they preserve meaning. Prioritize GeoJSON, glTF, Arrow metadata, declared terrestrial and planetary frames, time systems and explicit conversion policies. A named frame alone does not transform coordinates.
- Promote the atlas and instruments into reusable scene definitions. Keep data provenance, real and synthetic inputs, display exaggeration and measurement units visible.
- Acceptance requires a reusable scene and an independent dataset, accessible camera and touch behavior, CPU reference checks and measurable render budgets.

### 5. Scale verified collaboration and measure speed honestly

- Add portable, content-addressed evidence exchange, with toolchain and input fingerprints, trust boundaries, stale-result rejection and deterministic replay. Keep environment-dependent work distinct.
- Extend policy for published signatures, architectural dependency directions, project placement and duplicate definitions. Measure multi-agent throughput and contention alongside serial latency.
- Compare representative chart systems on identical data, pixel extents, draw completion, hardware and process isolation. Report cold and warm compile time, time to first useful frame, p50/p95 redraw, interaction latency, CPU RSS, Wasm pages and GPU allocations.
- Acceptance requires independent reproduction on a second machine and a checked-in benchmark protocol. No claim of being the fastest follows from a single local run.
