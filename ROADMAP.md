# Vision and roadmap

**Build an independent, agent-first language for visualization.** A person describes the picture and the rules it must preserve. An agent can discover a suitable definition, change a channel or transform, preview the consequences and commit a checked result. A Rust project can adopt one function at a time. A browser can compile the same chart locally.

The primary test of the language is its own visualization library. A chart should own the typed path from input to pixels, including how rows move between Wasm and WebGPU. The developer should not have to initialize a device, write binding code, schedule a dispatch or copy coordinates back just to set up the next plot.

## Decisions to preserve

| Decision | Direction |
| --- | --- |
| Identity | **viz-lang**, CLI **viz**, source files **.viz** only. One source extension throughout Cargo, the agent API, Studio, examples and downloads. |
| Syntax | Rust-style typed declarations and chart blocks, R-inspired pipes and table verbs. Type columns and name transformations. Every chart chooses what to do with missing data. |
| Independence | Ship a standalone `viz`. Rust implements the bootstrap compiler. Keep Rust source generation, Cargo interop and existing crate APIs available to projects that choose them. |
| Targets | Direct Wasm and WGSL today. Target direct ARM64 and x86-64 machine code through a common typed representation. Generated WGSL validated with Naga. Native wgpu is foundational. Browser code binds WebGPU directly through the compiled ABI. |
| Renderer | Require WebGPU for live visualization. Missing devices, failed setup and device loss show a text warning. Keep source inspection, direct CPU execution and Wasm calculation available. No alternate renderer. |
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
| Authoring | Checked graph and typed field queries, incremental browser checks, guarded proposals and project snapshots, SQLite history, architecture policies, portable evidence replay and Cargo bindings | The checked store governs initialized projects. A Studio draft, generated binding, platform adapter or Git edit has no publication authority. |
| Standard library | [74 definitions](compiler/std) across seven modules, including 20 charts, 28 kernels and 26 ordinary functions. The library supplies linked predicates, binning, numeric scaling, Cartesian and spatial ticks, two vector fields and a scalar volume with checked contour interpolation and saddle decisions. | Z3 checks the integer clamp, integer-width histogram, snapped disk and linked decile-rank contracts on their declared domains. Floating device paths have separate runtime guards and conformance tests. Layout loops, shader scaffolding, primitive rasterization and interaction remain in the host. |
| Compute | Native wgpu and direct browser WebGPU support typed resident projections, bounds, reusable stable compaction, retained histogram passes, cumulative counts, equal-tail bin markers and indirect draw. Native and browser flow retain a circular history. Volume rendering reuses a 3D texture and retains an optional surface mesh across camera and clip changes. | Host work still includes schema matching, key construction, sorting, some reductions and reference layouts. Exact checks, screenshots and some axis views intentionally read specific payloads. A planned buffer count excludes driver memory. |
| Data | Incremental uncompressed Arrow IPC streams, bounded Arrow export for dense numeric tables, file inputs, numeric and text columns, validity maps and metadata, dense typed arrays, keyed and geographic matching | The bounded streaming path requires a declared row count. Normalization, packing and initial device upload can still copy data. |
| Visuals | [Gallery](viz/docs/gallery.md) with 95 interconnected studies, downloadable inputs, checked closures and a queryable index. Statistical distributions, facets, uncertainty and sampling, linked dense and keyed plots, [directed diagrams](docs/diagrams.md), volume and trajectory studies, globes, model orbits, placed geometry and flight instruments | The atlas uses a spherical display. The orbit is educational, the ascent and flight scenes are fictional and the supplied fields are synthetic. A frame label never performs a coordinate transformation. |
| Measurement | Headless CLI and Wasm, first chart and gallery frame, queue-complete native drawing, per-stage transfer accounting, [parallel publication](docs/collaboration.md) and a [matched browser comparison](docs/benchmark-protocol.md) | Browser software adapters and native hardware have different performance. CPU RSS excludes dedicated device memory. Independent hardware reproduction remains open. |

## After the checkpoint

The 16 December checkpoint is on `main`. Clippy with `-D warnings`, the workspace tests with solver and device checks, the full browser suite, the gallery journey and the exhaustive unavailable-WebGPU pass ran on the promoted candidate. Its site, embedded Wasm and bootstrap manifest were regenerated from the same tree. The interpreter frame reuse experiment saved about 0.1 ms once per process and was removed. The [handoff](HANDOFF.md#checkpoint-promoted-to-main) records the commands and results. These checks remain open.

1. **Goals 1 and 6.** Repeat matched cold and warm measurements of the optional native CLI with both generators. Preserve the earlier baseline. A second physical machine is still needed for goal 5. Report emulation separately.
2. **Goals 2 and 3.** Run `bench/consumer_ports.mjs` and `bench/session_device.py` on a hardware WebGPU adapter. Browser runs so far used a software adapter.
3. **Goal 1.** Compare operand classes and finite-result decisions with both optional native backends.
4. **Goal 7.** Add undo to the Studio brush review. The proposed `harbor_run` ferry study and Studio promotion hook are unimplemented. Preserve source until an edit is explicitly applied.
5. **Publication.** Capture the gallery previews again on a hardware WebGPU adapter. On a software adapter, restore the committed previews after `npm --prefix viz run site`.

## Acceptance tests and next work

The numbered goals below are continuing project directives. Each progress note records the current implementation boundary and a next test. Use [HANDOFF.md](HANDOFF.md) to reproduce local checks.

**Implementation priority.** Run [direct compilation and compiler independence](#6-direct-compilation-and-compiler-independence) alongside goal 1. Establish reproducible baselines and protect the standalone user workflow before adding native backends.

### 1. Close the self-hosting loop

- Move a useful remaining behavior, starting with the linked histogram's bin and selection semantics, into a typed standard-library definition consumed by the compiler and Studio. Keep the optimized backend behind the same semantic interface.
- Make the new definition queryable through `viz std`, `show`, `fields` and the browser catalogue. Make the caller graph reach it. Exercise a change that must invalidate a dependent chart and one unrelated change that must reuse evidence.
- Expand the verified transform set with explicit input domains. Test endpoints, empty selections, ties, non-finite inputs, constant domains and overflow. State the difference between an integer theorem and floating-point tolerance.
- Acceptance requires a native and browser parity test, a graph proposal with before/after evidence and a performance comparison. Preserve the no-automatic-readback claim for the linked resident path.

The [linked functions](compiler/std/links.viz) are ordinary checked dependencies. Their closures feed the validated device code, chart graph and gallery. [Linked proposals](tests/linked_proposal.rs) cover affected callers, unchanged work, invalid edits and stale guards. [Integer bins](compiler/tests/histogram_proof.rs) have an independent theorem. [Cartesian ticks](compiler/tests/cartesian_ticks.rs) use an identified library function in the reference layout. The new [flow components](compiler/std/flow.viz) share source between the CPU interpreter, Wasm and generated WGSL.

The [scale, bin and axis operations](docs/cartesian-ticks.md) run as generated Rust in native and Wasm layouts. [Dependency groups](docs/graph-dependencies.md) distinguish the data, layout, eligible device work and presentation. [Paired layouts](docs/layout-benchmark.md) compare exact rendered geometry with request and response traffic.

[Type-7 interpolation](docs/quantiles.md), [sample SD and SE](docs/deviation.md) and domain endpoint choices now use identified checked definitions. Generated reference functions serve Rust and Wasm, with the interpreter available for comparison. The host still groups and sorts observations, selects enclosing ranks and accumulates the centered norm. Numeric oracles cover ties, signed zeros, tiny spreads, extreme finite inputs and empty or omitted groups.

[Contour extraction](docs/contours.md) generates the edge interpolation and saddle decision from checked geometry helpers. Each native or Wasm result records their exact identities, a sample digest, units and physical coordinates. The host still traverses cells and removes duplicate segments.

The [contour benchmark](docs/contours.md) compares complete checked and handwritten extractions on identical planes. Packed output reduces browser boundary work for dense contours. The native and Wasm oracles check helper identity, connectivity, ties and exceptional cases.

The [surface renderer](docs/volume-surface.md) lowers two identified standard helpers for level crossings and lighting. Native tests inspect the emitted edges, positions and physical gradients independently of image comparison. Both hosts use Float32 interpolation. The contour and mesh can differ at cell boundaries.

[Selected fraction](compiler/std/charts.viz) filters empty bins and calculates normalized centres and selected shares in the same checked chart. The standalone [reference](viz/web/fraction-reference.js) binds rows derived from the synthetic Arrow ridge. The GPU version consumes a device table and lowers the same expressions through the checked projection kernel. The [density gain](compiler/std/links.viz) is also checked source. Device precision, buffer allocation and drawing remain explicit host responsibilities.

[Linked normalization](viz/docs/linked-normalization.md) and [Flow coordinate advances](viz/docs/flow.md) now use identified helpers with generated CPU and GPU paths. Numeric conformance and scoped guarded edits cover exact boundaries and dependency groups. [Signal delay](viz/docs/signal.md) uses a checked finalizer for Pearson correlation and a shared bounded host algorithm for alignment and accumulation.

[Grouped extrema](docs/extrema.md) now use two checked pair kernels. Generated native and Wasm summaries, the interpreter and a segmented WGSL reduction consume their semantics. The petal study links an interval to all tied observations. The host owns group traversal and the device owns workgroup synchronization.

The [first numeric IR](docs/numeric-ir.md) shares typed scalar operations across a trace evaluator, direct Wasm and eligible WGSL. A live flowchart shows the exact point of failure on rejected inputs. The initial subset handles basic arithmetic, ordered pairs and simple f64 comparisons.

The [first compiler decision](docs/compiler-policy.md) now runs a checked `.viz` policy for GPU stage and precision. A Rust bootstrap checks and evaluates a finite descriptor table. The graph and Architecture inspector expose both the policy identity and final eligibility.

The [reproducible table](docs/compiler-policy.md#reproduce-the-table) compares all 48 interpreted results with a direct Wasm build. Its record binds flag order, policy identity, module digest and the generated bytes. The compiler computes this policy independently of the test fixture.

The [second compiler decision](docs/compiler-policy.md#finite-results-in-the-numeric-plan) determines which operations need a finite-result check in direct scalar Wasm and native code. The IR trace links each arithmetic slot to its decision and the identity of the policy. A 36-case bootstrap comparison protects signed zero and the ordering of errors.

The [third compiler decision](docs/compiler-policy.md#operand-classes-through-arithmetic) carries a known zero or unit operand through arithmetic, so the finite-result decision can omit a proved check. `viz ir` reports the class of each slot beside the guard decisions, each with its policy identity. A 54-case comparison covers signed zero and the ordered minimum and maximum.

The [joint bootstrap check](docs/compiler-policy.md#reproduce-all-three-decisions) compares all three decision tables, 138 cases, against independent rules. The native and Wasm compilers must emit byte-identical scalar modules for each policy, including its imported and canonical forms. Guarded draft changes cannot affect the installed policies.

**Next acceptance test.** Feed the same operand classes and finite-result decisions to the optional Cranelift and LLVM backends. Preserve first failure, contracts and signed zero across the interpreter, Wasm and native code. Show which known operand allowed each omitted check. Repeat the paired `bench/numeric_guard.mjs` measurement on a cool machine.

### 2. Make the compute graph composable

- Expose persistent typed intermediate buffers, texture formats, ownership and synchronization across passes. Map, filter, compact, reduce, bin and draw without a host round trip whenever the stage supports it.
- Include per-stage placement, actual transfer bytes, peak live buffers, optional inspection work and explicit fallback reasons in a single review report. Carry device precision and limits into diagnostics.
- Add incremental Arrow record-batch ingestion with bounded backpressure, buffer reuse and tests for offsets, null bitmaps, metadata and unsupported encodings. Measure first upload and repeated reuse independently.
- Acceptance requires parity on fixtures and boundaries, a million-row end-to-end stream test and evidence of zero automatic coordinate readback across interaction frames.

[Bounded Arrow ingestion](docs/streaming.md) and [stable resident compaction](docs/compaction.md) lead to native and browser linked redraws. The [million-row native review](tests/stream_review.rs) measures ingestion, the first write, remaining upload, projection, reuse, brush, optional exact inspection and image export separately. [Stream Lab](viz/web/stream-lab.html) has a downloadable report of observed interaction work and logical storage. Device identities are checked at native upload, draw and inspection boundaries.

A box and an inclusive snapped ellipse share the stable count and scatter passes. The checked integer disk predicate has a separate proof and an exhaustive finite-domain test. Its floating-point input normalization is guarded and tested on devices. The two shapes have the same uniform storage, no automatic coordinate readback and separate explicit inspection.

[Cumulative counts and equal-tail markers](docs/compaction.md) consume the retained histogram. The checked rank chooses the exact nearest rank in each population. Its display position is a bin, with a separate sentinel for an empty population. Brush-only passes preserve the whole population. The [device tests](runtime/tests/equal_tail.rs) cover direct and compacted selections, reuse, empty results, explicit inspection and device ownership.

The opt-in [source index](docs/source-index.md) maps between accepted projection ordinals and the compacted prefix without another dispatch. A [second device view](viz/docs/stream-grid.md) uses the inverse map and the same normalized brush as the histogram. Changed selections of equal size, empty ranges, projection guards, owner checks, stale inspections and pixel masks have separate regressions. An original file row dropped before projection has no ordinal here.

[Row 101](viz/docs/stream-grid.md#replay-row-101) follows an ordinal into the orbit, projection and distribution with a four-byte update. Excluded rows disappear until the filter admits them again. Native image masks and browser inspection cover retained and excluded rows. [Browser pacing](docs/frame-pacing.md) coalesces pending event redraws on a busy device.

[Projection density](docs/linked-density.md) consumes the retained selection for an optional 32 × 32 map. The shader uses checked bin, predicate and gain definitions. A brush updates only the selected plane, a camera redraw reuses both planes and a range change rebuilds them. Native CPU oracles check the 2,048 counters, including empty and same-length reselections. The [browser](viz/docs/linked-density.md) and [native CLI](docs/stream-review.md) expose an exact cell brush and an explicit 12-byte inspection. The source grid shares GPU row membership with the linked charts.

The [checked histogram chart](docs/histogram-chart.md) consumes raw counters on device. An authored scatter can change its expression without rebuilding the producer. Both hosts run packing, projection and a guard before drawing, refresh on selection changes and reuse the chart on camera motion. [Native tests](runtime/tests/histogram_chart.rs) and [browser tests](viz/tests/histogram-chart.mjs) cover direct and compacted inputs, guard suppression, independent revisions and explicit inspection.

[Density lines](docs/linked-density.md) bind a row or column of two GPU count planes to the checked scatter. Moving the line uploads a four-byte selector. A [volume column](docs/volume-column.md) reads an existing scalar texture and preserves sample-centre coordinates for inspection. Both retain their existing portable references.

[Two chart slots](docs/linked-density.md#compare-two-lines) share a producer in native wgpu and browser WebGPU. Both work on direct and compacted projections. Tests cover wrong owners, rejected replacement, independent line selection, stale revisions, one suppressed chart, resource accounting and zero automatic reads. The gallery offers three replayable two-line comparisons.

[Mixed comparison](docs/linked-density.md#compare-a-histogram-and-a-density-line) carries one selection through histogram and density consumers. Producer buffers survive independent selector movement and partial teardown. The native commands report each pass and resource owner. Browser tests observe the actual transfers.

[Guarded replacements](docs/histogram-chart.md#replace-one-consumer) use a rendered revision to change a histogram expression in place. The side-by-side Stream example retains the original counters, brush and comparison column. The browser checks again after queue completion and releases abandoned candidates. Explicit inspection reports any suppressed marks.

[Cross-port replacement](docs/histogram-chart.md#replace-one-consumer) moves a slot between the histogram and density-line ports of one producer in native wgpu and browser WebGPU. The peer keeps its selection. A stale revision, a brush during queue completion or an incompatible recipe leaves both consumers installed. The receipt reports the peak bytes while both candidates exist and zero automatic readback.

**Next acceptance test.** Report placement, transfers, peak live buffers and inspection work for a linked producer and all of its consumers in one review. Measure cross-port replacement on a hardware WebGPU adapter.

### 3. Make Studio a complete agent client

- Bind a Studio session to a checked project snapshot. Keep drafts private, show conflicts against a moving head and let the user export or submit the exact proposal they inspected.
- Derive new controls from typed fields. Add linked selection across independent plots by stable row identity, shared scales, category filters and consistent unit-aware tooltips.
- Visual requirements should include named datasets, gaps, scale and unit agreement, clipping, selection membership, camera bounds and optional image comparisons.
- Acceptance requires two independent editors succeeding from one base and a competing edit being rejected without publishing a partial state.

[Studio snapshots](viz/docs/studio-edits.md) carry revision, checker, input and proposal identities. [Parallel edits](tests/channel_safety.rs) exercise safe channel rebases and reject overlapping or stale policies. [Compare](viz/docs/comparison.md) links independent plots by typed keys. [Visual fixtures](docs/visual-fixtures.md) cover named data, scale, gaps, selection, clipping and camera bounds. Local image comparison requires a declared profile and tolerance.

[Guarded two-chart edits](docs/multiview.md) bind two checked definitions, both datasets and exact visible keys and units. Studio imports pinned comparison packets and exports the inspected change. Two clients can opt in to a rechecked, disjoint edit. Stale assumptions fail before any history change.

[Comparison review](docs/multiview.md#review-a-newer-studio-base) preserves private edits and makes acceptance of a replacement guarded proposal explicit. [Iris studies](viz/docs/iris.md) share a dataset-local specimen key across four checked charts and a reordered comparison. The [gallery query](viz/docs/gallery.md) rechecks a downloaded example before it can supply a private project with a canonical source closure.

[Visual fixture review](docs/visual-fixtures.md) can compare before and after on a Studio snapshot’s pinned JSON input. The portable subset covers units, retained rows, series counts, gaps and point tolerances. A failed candidate can remain a private draft. Studio disables guarded patch export. Native publication checks all project requirements and a distinct operation governs changes to those requirements.

The station lesson uses a native fixture to review closed chart-space rectangles against the same selection slots. Tests cover gaps, dropped rows, exact signed integers, malformed inputs and stale packets. A newer checked snapshot can be reviewed without overwriting the private draft.

The [portable layout review](docs/visual-fixtures.md) checks fixed scatter domains, axis ranges and CPU hit centres at the declared viewport. Camera assertions use the supplied world-to-clip matrix, including positive clip w. Provenance checks bind a named dataset to its exact input. Native and Wasm tests compare diagnostic details, including clipped points, singular transforms, unsupported frames and stale evidence. Actual GPU draws and pixels require independent observations.

The separate [requirements workflow](docs/requirement-review.md) starts with a native field query or **Edit requirement** in Studio. Changes to tolerances, selection rectangles, axis ranges and hit extents preserve the chart, data and unrelated assertions. Native review compares the full fixture on both sides. Publication rejects stale or mixed changes.

[Requirement transfer](docs/requirement-review.md#transfer-a-private-draft-after-publication) compares each draft and published field with the same base. Studio preserves the original export. Native transfer reads both revisions in one transaction and reviews a new guarded proposal. Overlaps, missing fixtures, changed data or context and disjoint edits that form an invalid interval all block transfer.

[Fixed assertion differences](docs/requirement-review.md#transfer-a-private-draft-after-publication) use stable JSON Pointer paths and exact values. Studio reports the portable changes and directs agents to native review when a value is private. A changed guard still blocks transfer. Native and mobile tests cover edited and untouched fields, signed zero, missing checks, a changed viewport and a native-only assertion.

[Pinned data review](docs/session.md#compare-pinned-inputs) compares input slot changes and distinct category additions or removals. The native agent session and Studio share a bounded implementation. A changed data identity always blocks transfer. The original draft remains private.

[Arrow revision review](docs/session.md#compare-arrow-streams) now compares two pinned IPC streams using the same implementation in Studio, Wasm and a native session. Counts and bounded positions distinguish values, null transitions and trailing rows across different batch cuts. The review leaves chart inputs and proposal guards untouched.

[Keyed review](docs/session.md#match-rows-by-an-exact-key) matches rows of two Arrow streams by an exact `i32`, `i64` or UTF-8 key in Studio, Wasm and a native session. It distinguishes reordered rows from changed cells. A missing, null, duplicate or incompatible key prevents the comparison. Signed integers stay exact and the summary discloses no raw keys.

**Next acceptance test.** Recheck the original snapshot guards before applying an edit proposed from a keyed review. Carry the matched key into a selection on both charts and reject a key that no longer matches.

### 4. Expand the scene library without losing portability

- Grow the statistical library with distributions, facets, layered uncertainty and large-data sampling policies. Add volumes, vector fields, trajectories, placed meshes, multiple coordinate frames and better lighting.
- Prefer documented open formats when they preserve meaning. Prioritize GeoJSON, glTF, Arrow metadata, declared terrestrial and planetary frames, time systems and explicit conversion policies. A named frame alone does not transform coordinates.
- Promote the atlas and instruments into reusable scene definitions. Keep data provenance, real and synthetic inputs, display exaggeration and measurement units visible.
- Acceptance requires a reusable scene and an independent dataset, accessible camera and touch behavior, CPU reference checks and measurable render budgets.

The library and gallery now include [quantiles](docs/quantiles.md), [facets and uncertainty](docs/line-layers.md), [spike-preserving sampling](docs/sampling.md), [volume slices and ray marching](viz/docs/volume.md), [vector fields and retained trajectories](viz/docs/flow.md), [GeoJSON and placement](viz/docs/atlas.md) and [two instrument studies](viz/docs/instruments.md). [Atlas time links](viz/docs/orbit.md) align flight and lunar profiles with Studio. [Gallery coverage](viz/tests/gallery-sources.mjs) checks actual definitions and shipped assets, including multi-chart studies.

[Checked lunar catalogues](viz/docs/lunar.md) connect USGS feature and NASA landing records to independent Studio plots without conflating their frames. Flow and volume share native and Wasm device programs. Volume receipts pin the exact request for native replay, and the browser path settles back to full resolution after motion.

[Flight plans and study profiles](docs/study-profiles.md) expose the two checked flight routes, shared units, local frame policy, scalar columns through a voxel and particle speeds along a seeded path. Links preserve an exact playhead, sample or seed. Private data stays local. The flow replay samples the declared field independently of the display history.

A checked [contour overlay](viz/docs/volume.md#trace-a-scalar-level) shares the selected voxel with the ray-marched volume and Studio profile. The axis control preserves all three indices. The six-plane parity test compares units, helper and sample identities, segment coordinates and replay guards. The underlying extraction runs on original CPU samples.

[Offline gallery queries](docs/gallery-query.md) discover replayable contour requests, named planes and levels. The native contour command checks the grid and request identities and runs without a browser or GPU. [Atlas matching](viz/docs/atlas-match.md) exposes radius, ties, frame and distance policy on synthetic observations around the date line.

The [plume and shelf](viz/docs/volume.md#explore-a-level-surface) now support lit, reusable surfaces, slice contours at the same level, guarded frame replay and a common Studio profile link. A checked slice accompanies the live WebGPU plot. The [volume benchmark](docs/volume-benchmark.md) accounts for each extra device allocation.

[Two ridge transects](docs/ridge-profile.md) cross at one exact, original Arrow source cell. Stream Lab and Studio carry its ordinal, local ENU frame and input identity through the journey. Both can resolve the source on CPU. Edited, mismatched or private data cannot reuse the public link.

[Architecture and goals](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html) includes [checked diagrams](docs/diagrams.md) in native reference layout and Wasm. Two flowcharts explain compilation and review. A Sankey accounts for the synthetic ridge population. A matrix counts direct definition dependencies between modules. The page supports private source and data edits, touch and keyboard inspection, rejected changes and SVG export.

The ridge measurement now carries the original footprint and interval through Studio and back, with explicit retained and excluded ticks. The signal study handles gaps and relates both source records at a selected delay.

The [volume measurement](viz/docs/volume.md#measure-an-interval) keeps both voxel endpoints when the inspection axis changes. Studio and Volume check the original grid identity, axis, bounds and fixed coordinates before replay. The grid format requires finite samples. Absent endpoints and reversed intervals are rejected.

The [tide study](docs/sampling.md#measure-a-recording-gap) carries original endpoints, the public input digest and the projected recording gaps. It reports elapsed and observed seconds and computes extrema on original observed slots. A display budget edit can change endpoint visibility without changing the measurement.

[Two gauges, one clock](docs/time-alignment.md) aligns two independently sampled gauges on one declared time column and unit. It reports shared observed duration without inventing readings or connecting across gaps. Display budgets change only what is drawn, and incompatible units are rejected.

**Next acceptance test.** Promote the aligned gauges into a reusable scene definition with an independent open dataset. Keep provenance and units visible, and test camera, keyboard and touch behavior against a CPU reference.

### 5. Scale verified collaboration and measure speed honestly

- Add portable, content-addressed evidence exchange, with toolchain and input fingerprints, trust boundaries, stale-result rejection and deterministic replay. Keep environment-dependent work distinct.
- Extend policy for published signatures, architectural dependency directions, project placement and duplicate definitions. Measure multi-agent throughput and contention alongside serial latency.
- Compare representative chart systems on identical data, pixel extents, draw completion, hardware and process isolation. Report cold and warm compile time, time to first useful frame, p50/p95 redraw, interaction latency, CPU RSS, Wasm pages and GPU allocations.
- Acceptance requires independent reproduction on a second machine and a checked-in benchmark protocol. No claim of being the fastest follows from a single local run.

[Portable manifests](docs/replay.md) check content and toolchain identities and recompute claims locally. [Architecture policy](docs/architecture.md) covers published signatures, dependency direction, project placement and duplicates. [Collaboration workloads](docs/collaboration.md) distinguish independent edits, contention on one field and disjoint edits coupled by a shared law. The [browser protocol](docs/benchmark-protocol.md) checks rendered output and completion boundaries before interpreting timing.

The [offline library test](viz/tests/library-fast.mjs) checks the canonical source against the bundled Wasm compiler. The [library benchmark](bench/library.mjs) separates fresh and repeated checks, chart and module coverage, and native verification with Z3. [Pi results](docs/local-performance.md) state the tested revision and CPU load.

The [reproduction tool](docs/reproduce-performance.md) checks complete sample sets, transport, workload fingerprints and parity before comparing. It reports incompatible inputs explicitly. Physical separation is caller-attested.

**Next acceptance test.** Reproduce the same protocol and fingerprints on a second physical machine. Report non-comparable samples and adapter differences explicitly. Measurements on a different adapter of one machine do not satisfy this condition.

### 6. Direct compilation and compiler independence

A person or agent must be able to iterate with a distributed `viz` executable and the declared runtime dependencies for the selected target. The normal check, compile and execution cycle must work without producing Rust source, spawning Cargo or rustc, or requiring the source checkout. Keep optional `viz emit`, Cargo and Rust library integration working.

1. Establish the [baseline and conformance matrix](docs/research/direct-compilation.md) before adding a backend. Test installation in an isolated filesystem. Check, compile, execute, reject invalid programs and inspect a real visualization. Declare when a solver, GPU driver or browser is required. No hidden builds or silent fallback.
2. Share a typed intermediate representation across targets. Retain source locations, semantic IDs, effects, contracts, numeric precision and overflow policy, memory placement and transfer boundaries. Keep the checked chart graph queryable. Lower directly to portable Wasm and to validated WGSL for native wgpu and browser WebGPU. A GPU launch module and a CPU scalar module have distinct ABIs.
3. Provide interactive, incremental checking, compilation and execution inside one process. Reuse immutable artifacts by content, including transitive definitions, checker, target, options and ABI. Exercise hits, invalidation, rejected edits and recovery. Preserve device buffers across edits that leave their producers valid. Account for all synchronization and readbacks.
4. Compare Cranelift and LLVM on identical inputs and target features. Measure JIT latency and steady-state speed separately from AOT object emission, linking and execution. Run on physical ARM64 and x86-64. Cross-emission is useful evidence for object format only. Publish costs and parity results before choosing a default.
5. Progress from checked library semantics to compiler passes implemented in `.viz`. Keep a small, auditable bootstrap. Require reproducible stage-to-stage builds, differential tests and a documented trusted boundary before claiming a self-hosting compiler.

**Measured starting point.** The installed tool passes the [isolated distribution test](bench/standalone.py) on Linux ARM64, including HTML export with an embedded, identity-checked Wasm runtime. The [small-program benchmark](bench/direct.mjs) covers cached checks, incremental edits, direct CPU and GPU module generation and Wasm calls. [Pi results](docs/local-performance.md#standalone-tool-and-incremental-compilation) record the workloads and hardware. The default CLI interprets scalar calls. [Optional native builds](docs/native.md) add direct JIT execution and Linux object emission for the checked f64 subset.

[Persistent sessions](docs/session.md) keep incremental checking, scalar execution, direct Wasm and WebGPU module generation and graph inspection in one standalone process. Content keys include the named dependency closure. An unsuccessful check leaves accepted handles and evidence available. The [round-trip benchmark](bench/session.py) includes client serialization and transport. The [scalar Wasm cache](docs/session.md#reuse-scalar-wasm-between-processes) can persist across processes. Optional JIT entries and objects have their own bounded in-memory caches. [Device sessions](docs/session-device.md) keep inputs and outputs on one native WebGPU device across checked kernel edits, with explicit upload, dispatch, inspection, wait and release.

The [numeric comparison](docs/research/direct-compilation.md#frozen-numeric-comparison) fixes interpreter outcomes, module and shader digests and a 4,096-call workload. The separate [native experiment](tools/cpu-lab/README.md) feeds the same [checked IR](docs/numeric-ir.md) to Cranelift and LLVM. The [AArch64 measurements](docs/local-performance.md#direct-cpu-experiment-on-arm64) include direct JIT, object emission, linking, hand-written C controls, memory and signed-zero and failure checks. The [x86-64 execution check](bench/cross_object.py) compares values, error status and untouched failure outputs under emulation. Physical x86-64 measurements and larger workloads remain open.

**Performance objectives.** Warm checks for small programs should take under one millisecond. Incremental compilation should take milliseconds. Report p50 and p95 separately from fresh process startup. Compare native throughput against equivalent optimized native code. Track peak memory, artifact size, first execution and repeated execution for every supported target.

**Acceptance.** On a machine without a Rust toolchain, use only the distribution and named runtime dependencies to check, compile and run supported `.viz` programs. Compare outputs, numeric precision, contract enforcement, diagnostics and deliberate rejections across every claimed backend. Retain explicit diagnostics for unsupported targets. The [target diagram](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#targets) distinguishes the measured native experiment from the installed CLI.

### 7. Make interaction, annotation and animation part of the language

An agent should be able to inspect, edit, execute and test how a chart responds to a person using it. Keep the behavior with the checked chart and carry it into Studio, browser exports and compatible native hosts.

1. Give selection a stable identity. Distinguish transient inspection from a committed selection. Link views through declared fields or verified source identities. Cover keyboard, pointer, touch, cancellation and clear. Never guess a source row from a filtered or grouped position.
2. Support callouts attached to a specific mark or to the active selection. Preserve units and original text, keep leaders legible at phone width and explain missing or stale anchors. Extend this to rule lines, regions and annotation layers.
3. Make timing and easing inspectable. Start with a bounded transition between selected marks, then support data updates, keyframes, scrubbing and replay. Use a monotonic clock, predictable interruption, reduced motion and an immediate settled state for export.
4. Expose semantic fields, dependency identities and guarded edits. Keep presentation-only changes independent of table work. Preserve resident buffers and count automatic, inspection and export transfers separately. Measure CPU frame work, submitted draws and queue completion at their own boundaries.

**First acceptance test.** Follow a selected observation through two charts with distinct axes. Inspect a fixed annotation and the selection callout. Change the easing or label with a guarded field edit, reject a stale or invalid change and confirm the same geometry in native and Wasm reference layout. Exercise keyboard, touch, resize, missing rows, interruption, reduced motion and offline export. Measure the work during a transition and report unsupported paths.

[Selection and motion](docs/interactions.md) now cover the first reference path. The synthetic flight log follows a verified time across two charts, Studio and Instruments. Fixed callouts are laid out by the same native and Wasm implementation. The browser moves a selected label with a checked scalar Wasm function, handles interruption and exports the settled image. Fixed slots are positional. These declarations currently require materialized geometry.

[Buoy Watch](docs/interactions.md#follow-a-station-through-a-data-update) carries a pin through reordered tables by a unique `String` or `i64` key. It rejects duplicate and null keys, clears a missing pin and moves matched scatter marks on WebGPU. New and returning observations start at measured positions. The [benchmark](bench/motion.mjs) separates setup, progress writes, enqueue and queue completion. This path uses materialized input. Device-resident brushing retains its own buffers.

[Checked playback and guides](docs/interactions.md#play-observations-on-a-checked-clock) cover the flight log and an outage at a synthetic tide gauge. A declared period drives seeking and reverse playback in Studio and offline HTML. Rules and regions preserve data coordinates and identify invisible or clipped guides. The [playback benchmark](bench/playback.mjs) observes application WebGPU calls separately from the first draw.

A [region brush](docs/interactions.md#brush-a-region) moves the ends of a named x-axis region in checked steps on Gauges and in Studio. Proposals keep original data coordinates and cannot repeat a sibling region. The gauges carry the selected interval through display-budget changes and explain each boundary.

**Next acceptance test.** Add undo to Studio's brush review. Link a brushed interval across two charts with distinct axes by declared fields. Test a device lost during a drag, keyboard and touch on a physical phone, and reduced motion.

## Backlog and paused work

Recorded on 21 December from the task records, with main at `8ba8c7c`. Every entry names its task key. Nothing below is started unless its record says so. Before relying on a branch or commit, check it: `git branch --contains <sha>` and `git ls-remote origin`. Every viz-lang change gets an independent check by a high-intelligence Antigravity model before it merges. Plans and changes to the language itself are worked on at the high level or above, and if no such model is available, the change waits.

### Approved compiler chain (VIL-84)

The project owner approved this chain on 20 December. It starts with VIL-48. VIL-85, VIL-86 and VIL-87 each wait for the one before, and VIL-55 waits for VIL-48 and VIL-87. VIL-88 waits for VIL-55. VIL-89, VIL-90 and VIL-91 each wait only for VIL-88, so they can run in parallel once it merges. The approved choices are: a core compiler that keeps charts in Rust, recursion with a `decreases` measure checked by Z3, the own-verifier reading for proof queries, and the translation check. Z3 stays the only prover and an outside program, and the self-hosted compiler emits Wasm only. VIL-48, VIL-85, VIL-86, VIL-87, VIL-55, VIL-88, VIL-89 and VIL-90 each update the Learn and Reference pages in the same change, as the project requires for every language, library, CLI or API change. The approved card's parts 1 to 6 are VIL-85 to VIL-90; its list naming parts 1 to 4 for those pages is not an exclusion. VIL-89 and VIL-90 also update `docs/verification.md`. VIL-91 is a plan step and changes neither the language nor those pages. Native viz has no Wasm engine, so the bootstrap stages run in Node and the browser.

1. **VIL-48** Expand the typed scalar IR to i64, bool, branches and calls. Paused and idle, not started. Its branch `inf/expand-the-typed-scalar-ir-to-i64-bool-branches-5ce0` is at main `8ba8c7c` with no commits of its own. It is the first gate and needs its own high-level review.
2. **VIL-85** Add recursion with proved termination. Waits for VIL-48. A recursion without a measure still fails `E_CYCLE`.
3. **VIL-86** Add arrays and byte text with proved bounds. Waits for VIL-85.
4. **VIL-87** Add records and enums with exhaustive match. Waits for VIL-86.
5. **VIL-55** Self-host a checked scalar Wasm emitter with staged bootstrap. VIL-84 re-briefed it to use VIL-86 buffers and VIL-87 records, so it no longer waits on VIL-50 or VIL-54. Its record lists VIL-48 and VIL-87 as waits.
6. **VIL-88** Self-host the front end and close the bootstrap. Waits for VIL-55. Adds a written token specification, `viz bootstrap` with stages 1 to 3, and Z3 proofs that gate each stage.
7. **VIL-89** Let the compiler write its own Z3 proof queries (own-verifier reading). Waits for VIL-88. Also updates `docs/verification.md`.
8. **VIL-90** Prove each emitted integer and bool Wasm function matches its source (translation check). Waits for VIL-88. Also updates `docs/verification.md`. Functions with arrays or records are listed as tested, not proved.
9. **VIL-91** Plan whether `viz` ships the self-hosted compiler by default. A plan step that asks the owner before building. Waits for VIL-88. Changes neither the language nor the docs pages.

Not in the chain: VIL-50 and VIL-54 are not needed for it. The whole-compiler plan (charts, layout and WGSL in viz-lang) was not chosen. VIL-83 is the open parent and VIL-82 and VIL-67 are answered. Z3 stays the only prover, and no proof assistant is planned.

### Paused and cancelled drafts

VIL-79 listed ten paused records on 20 December. Two are still paused: VIL-46 and VIL-48. The other eight were cancelled or superseded. Cancelled work was not delivered, so none of it is on main. Their commits are kept here for recovery and are not paused work.

- **VIL-46** (paused, idle) Stream unknown-length Arrow IPC into GPU storage in sessions. An unbuilt draft: branch `inf/stream-unknown-length-arrow-ipc-into-gpu-storage-df93` at `38d845b`, local only in a live worktree, not pushed, not compiled, not tested, no pull request. The draft grows stream input in bounded device segments, capped by `max_rows` and `max_bytes`, and adds the session actions `stream_open`, `stream_write`, `stream_finish`, `select`, `brush`, `attach`, `replace` and `inspect_linked`. It found that the 16 MiB session budget blocks million-row producers; the draft uses 256 MiB. Remaining: build; tests in `tests/arrow_stream_gpu.rs` (segment growth, cap refusal, and the 1,048,576-row receipt of 9 segments, 12,582,912 segment bytes, 12,000,000 upload, copy and input bytes, and 24,582,912 peak bytes); session tests for stream splits, producer reuse, stale revisions and recovery; an Arrow mode in `bench/session_device.py`; the three session docs; capabilities; Learn and Reference; break-and-restore; independent review. The browser `prepareArrowStream` and `viz stream-review` still need a declared row count.
- **VIL-42** (cancelled) Clear a committed pin with pointer and touch. Latest committed version `2b51f7f`, on base `37b6b47`. Its push conditions passed at `273089d`, and live proof run 1 at `2b51f7f` gave verdict go. VIL-68 cleared the code at `2b51f7f` with no findings; its first pass at `dd60d0b` had four auto-fix findings, all fixed in `2b51f7f`. Live proof run 1 at `2b51f7f` gave verdict go. Its proof read stopped on quota and VIL-68 was then cancelled, so no proof read is recorded. No branch names `2b51f7f`; the branch the draft named no longer exists. Main has no pin clearing by pointer or touch. Before any use, rebase onto `8ba8c7c`: the change overlaps `docs/learn.html`, `docs/reference.html`, `docs/viz-lang-Studio.html` and `HANDOFF.md`. The regenerated docs are in `50b038c` and `2b51f7f`. Not run from its report: the gallery tests, which rewrite the committed preview PNGs on a software adapter.
- **VIL-37** (cancelled) Hash raw input categories for `data_hash` in `viz plot`. Pushed to origin at `c4a1e15` on branch `inf/hash-raw-input-categories-for-data-hash-in-viz-f798`. That commit is patch-identical to the reviewed `5a2597b`, which no branch names. Push conditions passed at `c4a1e15`, and live proof run live-2 at `c4a1e15` passed all five scenarios. Its review (VIL-76) was superseded before the proof was read. No pull request. Not run: the workspace-wide test and the wasm32 Clippy, because the change touches only the CLI crate; Z3 is not installed on that machine, so tests that need it skip. Corrections from the record: `src/store.rs:685` is a visual fixture hash, not the raw-input `data_id`; the raw id is in `src/web.rs`, `src/review.rs` and `viz/src/expectation.rs`.
- **VIL-43** (cancelled) Wire Studio's plot-brush hook and add the `harbor_run` study, with multi-step brush undo (ROADMAP goal 7). Latest head `25d6c4c`, on base `7c201e8`. It is the fix commit that resolves the three round-1 findings of the first version sent for review, `6e40af4` (on base `3866978`). Neither commit is on a branch or on main. The reread of `25d6c4c` (VIL-75) was cancelled without a verdict. No live proof was recorded, and its push-condition gate at `25d6c4c` stopped with an uncaught `E_SOLVER` error in `gallery-index.mjs` (Z3 not on the path) after the `gallery-values` rounds. The log is in its evidence folder, and no VIL-43 report recorded the outcome.
- **VIL-45** (cancelled) Fail closed on uncaptured WebGPU errors in every browser view. Latest committed version `8cee513`, on base `5c9e1d7`; it differs from `9881dd9` only in `HANDOFF.md`. Push conditions passed at `9881dd9`. The earlier version `d217681` got seven findings from its review (VIL-63, cancelled without a verdict). No branch names `8cee513`. No live proof. Not done from its report: a way to recover from a faulted device (the runtime now refuses it for good); an overall time limit for `histogram-chart.mjs` and `dot-engine.mjs`, which print nothing until they finish; hardware WebGPU behaviour, which is unproven.

Dependencies on cancelled work: the plans of VIL-39, VIL-47, VIL-49, VIL-50, VIL-51, VIL-53 and VIL-71 name VIL-37, VIL-42, VIL-43 or VIL-45 as prerequisites. Those records no longer list the cancelled tasks as blockers, but their plans assumed the cancelled code. Start from main without it.

### Recovery

Checked on 21 December against every ref, including `refs/infinitary/kept/*`, the reflog, worktree heads and the evidence folders. Nothing was written. Git has no stash entries, tags or notes.

- Kept, through `refs/infinitary/kept/<task>`: `2b51f7f` and `273089d` (`0bc6b51d`, VIL-42); `9881dd9`, `80db48e`, `85aaf00`, `d217681` and `8cee513` (`dc5d1f5a`, VIL-45); `c4a1e15` (`f7983345`, VIL-37); `25d6c4c` (`c1fd8571`, VIL-43).
- Reflog only: `dd60d0b`, VIL-42's first version, superseded by `2b51f7f`, which is kept.
- Reachable from no ref: `6e40af4`, the first version sent for review for VIL-43, whose findings are fixed in the kept `25d6c4c`. And `5a2597b`, VIL-37's reviewed version, whose patch is `c4a1e15` on origin. These two are at risk of removal by garbage collection. Their evidence folders name them in logs but hold no patch.
- Only branches: VIL-46's `38d845b`, on a live branch in a worktree.

### Waiting on other work

- **VIL-7** Run viz-lang's native checks on a real x86-64 Linux machine. Waits for a go. None of the computers the project uses is known to be x86-64 Linux. First establish whether a GitHub-hosted x86-64 Linux runner meets the roadmap's wording and what it would cost, before asking for a machine.
- **VIL-33** Compare chart speed at 100,000 and 1,000,000 points. Waits for VIL-39. Verify the path on the software adapter and publish no timings from that computer. VIL-15 times it on a laptop afterwards.
- **VIL-39** Validate viewport bounds for resident 2D axes in Wasm layout. Waits for a go. Its plan named VIL-37 as a prerequisite; VIL-37 was cancelled, and the record no longer lists it. Invalid dimensions should return `E_LAYOUT`.
- **VIL-47** Add keyed comparison for JSON snapshots in data review (piece 5). Waits for a go. Its plan came after VIL-37 and VIL-43, both cancelled.
- **VIL-49** Add keyed callout anchors and multi-series keyed transitions (piece 11). Waits for a go. Its plan came after VIL-42 and VIL-43, both cancelled.
- **VIL-50** Self-host the i64 interval policy and brush lattice in `std` (piece 7). Waits for VIL-48. Its plan came after VIL-43, which was cancelled; VIL-82 recorded it as waiting on VIL-43 and VIL-48. Not needed by the chain.
- **VIL-51** Move Atlas and Instruments frame transforms into `compiler/std` (piece 12), with an observed public dataset. Waits for VIL-48. Its plan came after VIL-45, cancelled.
- **VIL-52** Unify artifact cache keys and bounded persistent caching (piece 9). Waits for VIL-48 and VIL-50.
- **VIL-53** Support rules, regions and brushes on resident 2D GPU charts (piece 10). Waits for VIL-39 and VIL-50. Its plan also named VIL-43, cancelled.
- **VIL-54** Publish two-machine benchmarks and pick the default CPU backend (piece 13). Waits for VIL-7, VIL-33, VIL-48 and VIL-52. Not needed by the chain, which targets Wasm only.
- **VIL-71** Re-measure the performance page's runtime size and timings. The page still reports `sha256 cc2adf19`, 3,619,301 bytes. Regenerate from one release build on a quiet reference Pi 5 with `node bench/headless.mjs 31` and `node bench/sizes.mjs`, then `npm --prefix viz run site`. Waits for a go. Its plan came after VIL-45, cancelled.
- **VIL-73** Make the CPU lab pass Clippy `-D warnings` with cranelift and llvm (large enum variant). Fails on main. Waits for a go.
- **VIL-81** Make the Python bench tests pass on Python 3.9, or document Python 3.10+. Fails on main. Waits for a go.
- **VIL-14**, **VIL-77** and **VIL-83** are umbrella records. They close when their parts close, and the items in this section carry their remaining work.
- **VIL-92** Verify this section against the open and paused records, then retire only entries that are documented here. Waits for VIL-94, the task that wrote this section.

### Leftovers with no owning task

- Gallery previews were captured on the SwiftShader software adapter. Only the Gauges preview is a hardware WebGPU capture. Recapture the rest on a hardware adapter. On a software adapter, restore the committed previews after `npm --prefix viz run site`. VIL-12 was superseded, and its review tasks VIL-28 and VIL-29 were cancelled, so no open task owns this.
- Gauges: the Jetty callout's point sits under the left brush handle at the default interval. It predates the checkpoint and was not filed.
- Laptop chart speed at 10,000 and 50,000 points (VIL-15, merged as PR #15). The performance page lists both as not measured. They need a quiet laptop on mains power with a hardware WebGPU adapter.
- The live Pi site (VIL-59) serves `origin/main` at `5c9e1d7`, as VIL-59 records. This section did not check the live site. Redeploy after main settles. The rollback snapshot is recorded in VIL-59. Fifteen older snapshots of 64 to 80 MB each remain, and disk is short.

### Todos from finished work

- VIL-44 (PR #14, merged): run the lazy libLLVM loader on x86-64 Linux hardware (VIL-7); repeat the startup comparison on an idle, cool Pi 5; the Reference generator shows the shared backend notes only on the `viz object` row, not `viz jit`.
- VIL-72 (PR #16, merged): `pages.mjs` still counts a worker or iframe request left in flight at a page change as an error. None occurred in its runs.
- VIL-15 (PR #15, merged): see the laptop timings under leftovers.
