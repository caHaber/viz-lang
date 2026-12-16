# Native resident compaction

The [Arrow streaming example](../examples/arrow_stream_gpu.rs) decodes one IPC batch at a time, packs the checked chart inputs and appends the words to one wgpu input allocation. It dispatches the chart through `dispatch_uploaded`, producing a `Resident` projection. The same projection can feed a compaction workspace:

```rust
use viz_gpu::SelectionBox;

let mut workspace = runtime.prepare_compaction(&resident)?;
let plan = workspace.plan();
let mut selected = workspace.select(SelectionBox {
    min: [4.5, 1.0, 0.0],
    max: [6.5, 5.0, 2.0],
})?;
selected.compute_bounds();
runtime.wait()?;
assert_eq!(plan.automatic_readback_bytes, 0);

// Optional host inspection after the device stages finish.
let bounds = runtime.inspect_compacted_bounds(&selected)?;
```

The input is a single-mark projection with four f32 words per row. Selection compares XYZ in the projection’s coordinate units against closed finite bounds and retains rows whose W is 1. Device comparisons use IEEE-754 bit ordering, preserve subnormals, and treat the two zeros as equal for membership. Output rows preserve their bits and source order. GPU passes count matches per workgroup, prefix those counts, and scatter into the corresponding output offsets.

Use `rows_buffer()` for the compacted storage and `count_buffer()` for the valid prefix. `indirect_dispatch_buffer()` contains three u32 arguments for a consumer with 128 rows per X workgroup. The consumer still checks the device count for the last partial group. `compute_bounds()` uses that indirect dispatch and exposes six f32 values through `bounds_buffer()` in min XYZ, max XYZ order. A zero count means an empty selection. Submit a consumer before reusing the workspace for another selection.

The workspace supports up to 1,048,576 rows subject to device storage and dispatch limits. An adapter must support indirect execution. It reserves 16 bytes per input row for output and four bytes per 128 input rows for block offsets, rounded up to a full block. The count and projection guard occupy four bytes each. Indirect arguments and bounds occupy 12 and 24 bytes respectively. Every selection uploads a 32-byte padded box. Selection and bounds issue zero automatic readback. Explicit bounds inspection reads four bytes of count and, for a nonempty selection, 24 bytes of bounds. Explicit row inspection reads four bytes of count plus 16 bytes per selected row.

Run the native example and the compaction tests from the repository root.

```sh
cargo run --locked --release --example arrow_stream_gpu
cargo test --locked -p viz-gpu --test compact -- --include-ignored --nocapture
cargo test --locked -p viz-gpu --test compact maximum_rows_compaction_timings -- --ignored --nocapture
```

## Maximum-capacity run

On a V3D 7.1.10.2 Vulkan adapter, one unoptimized run of the maximum-capacity test over 1,048,576 rows completed the three selection and indirect-bounds submissions in 151.66, 161.48 and 199.76 ms. The final selection retained 932,067 rows in exact source order and matched the expected bounds. Inspections followed all three frames, taking 1.88 ms for the 28-byte count and bounds and 40.75 ms for the 14,913,076-byte count and row payload. The requested device limits were 134,217,728 bytes per storage binding, 268,435,456 bytes per buffer and 65,535 workgroups per dimension. These measurements describe this workload on this adapter.

## Draw a compacted linked chart

Use `dispatch_linked_projection` when a packed host input will feed the linked compaction path. This entry point checks the projection ABI and matching plan, then returns a device-bound `ResidentProjection`.

```rust
let projection = runtime.dispatch_linked_projection(&kernel, &plan, &packed_words)?;
let mut graph = runtime.prepare_linked_compaction(&projection, [256, 192], [0.6, 0.4])?;
runtime.select_linked_compaction(&mut graph, SelectionBox {
    min: [0.0, 0.0, 0.0],
    max: [0.5, 1.0, 1.0],
})?;
runtime.wait()?;
let surface = graph.surface().expect("the selection has been submitted");
runtime.set_linked_camera(surface, [0.2, 0.45])?;
runtime.wait()?;
assert_eq!(graph.plan().automatic_readback_bytes, 0);
```

Each selection uploads the 32-byte box and submits one device command buffer. The graph counts and packs the selected projection, dispatches bounds from its device count, prepares the linked domain and arguments, dispatches the checked linked histogram, and draws the point panels indirectly. The histogram’s bar draws use the chart’s fixed bin count. Bounds expand constant axes using the same rule as the linked renderer. A projection guard failure is preserved in a separate counter and suppresses linked rendering of that revision. An empty filtered selection issues zero point work.

Repeated selections reuse the output, arguments, counters and viewport texture. Camera and normalized brush updates operate on the same surface. The runtime validates device and queue ownership before recording graph work. The plan reports logical peak bytes for the already resident projection, workspace, arguments, counters, uniform and color texture. The total excludes driver allocations and optional inspection staging.

The ignored hardware test times queue-complete selection through draw and separately inspects the count, bounds, histogram and pixels. It also checks an empty selection, a projection guard failure, reuse, and rejection of a mismatched plan or runtime.

```sh
cargo test --locked -p viz-gpu --test compact_linked -- --include-ignored --nocapture
```

On that same V3D Vulkan adapter, the 65,536-row linked fixture used 2,296,344 logical peak resident bytes, including the existing projection and the 256 × 192 color texture. Four queue-complete filter-to-draw frames took 41.83, 29.58, 9.55 and 31.41 ms for the full, partial, empty and repeated partial selections. A normalized brush update took 13.68 ms and a camera redraw took 20.11 ms. The test inspected the device results after the timed frames. These are single-run timings for the synthetic fixture.

## Compact a streamed chart in the browser

A runtime can prepare a compaction workspace from its own checked linked chart, including a chart created by [Arrow streaming](streaming.md). Bounds use the projected XYZ coordinates and closed intervals.

```js
const sourceChart = await runtime.prepareArrowStream(source, name, response, {rows, signal})
view.update(sourceChart)
const graph = await runtime.prepareLinkedCompaction(sourceChart)

const chart = await graph.select({min: [-1.5, -1.5, -3], max: [1.5, 1.5, 3]})
view.update(chart)
await view.ready()

await graph.select({min: [-1, -1, -2], max: [1, 1, 2]})
view.redraw()
await view.ready()

const selected = await view.selection()
```

The browser receives the counted linked shader, the compaction shaders and their binding and dispatch metadata from the checked Wasm compiler. Native and browser implementations share the shader templates. The workspace leases the source positions, so replacing the source in a view can release its original input and draw resources while the workspace continues to select from the positions. Destroying the workspace or its displayed chart releases the lease and workspace buffers. Chart objects from another runtime or constructed outside the checked runtime are rejected.

Every selection uploads a 32-byte box and reuses its output capacity. The next redraw dispatches the histogram and point draws indirectly using device arguments. Camera-only redraws reuse the histogram. The accessibility label reports source capacity. Histogram totals and projection guard errors are available through explicit inspection. The graph’s peak logical bytes include the retained projection and workspace buffers; the WebGPU view owns its own presentation resources.

```sh
node viz/build.mjs
node viz/tests/compact.mjs
```

The conformance run streamed 19,208 source rows on Chromium SwiftShader, selected 5,000 rows, and matched the 1,352-row brushed result and both histogram arrays against the CPU reference. It used 615,540 logical graph bytes. The test observed zero buffer mappings through indirect draws, then explicitly inspected the histogram. It also checked workspace reuse, lease cleanup, invalid inputs, empty output and a projection guard failure. Use `--texture-target` for a standalone render attachment and `VIZ_ALLOW_SOFTWARE_GPU=1` to allow software WebGPU.

## Review a native stream from the CLI

`viz stream-review FILE CHART DATA ROWS` runs the checked native linked graph on an uncompressed Arrow IPC stream. Use `-` for the stream on stdin. `ROWS` is the number of accepted rows after the chart’s missing policy, from 1 through 1,048,576. Input must end with the IPC end marker and exactly fill the declared input allocation. The command reports the stream’s SHA-256 along with schema metadata and units from the first record batch. It retains a bounded read chunk, one decoded Arrow message and one packed batch at a time, then coalesces at most 256 KiB of complete rows and waits for each upload before reusing staging. Device availability and limits govern admission. An unavailable native GPU path produces a diagnostic.

```sh
cargo run --locked -- stream-review viz/examples/stream-lab.viz streamed_ridge \
  arrow/fixtures/normalized.arrows 2401 \
  --box -100 -100 0.35 100 100 0.80 --inspect --png target/ridge-review.png
```

The six box coordinates are closed XYZ minima and maxima in projected chart units. An omitted box accepts every finite valid projection. After the first draw the command issues a second selection on the same workspace and applies a fixed normalized brush `[0, 0, 0.45, 1]` to the linked views. Queue-completion timings cover each submitted stage and use a host monotonic clock. Ingestion includes host reads, validation, packing and upload waits. First-use timing includes any pipeline work done in the timed stage.

The report lists placement and direct or indirect execution for the device passes. The peak is the larger of the logical input-plus-projection bytes during projection and the retained graph bytes during selection and draw. The input buffer is released after projection completes. The graph owns an output-capacity allocation, counters, indirect arguments, bounds, settings and a 256 × 192 RGBA color texture. Logical accounting excludes driver alignment and allocations, host RSS, and optional readback staging. The source chart’s allocation contract applies to its original checked plan. The native compaction extension reports its own additional resources.

Automatic readback is zero. `--inspect` maps only the compacted count, projection guard, bounds and histogram after all timed redraws. A failed projection guard suppresses linked data even when some rows could be compacted. With inspection omitted, the guard remains resident and the report marks it uninspected. `--png` separately maps the rendered pixels, encodes them and writes a new file. Existing paths are rejected. The report accounts for both the readback payload and encoded file bytes.

The hardware test builds a temporary million-row IPC stream from two genuine Iris batches and retains the report under `target/stream-review-test-*/review.json`. It also checks incomplete input, an empty selection and a guarded projection. Use the same backend and build profile to compare new measurements.

```sh
cargo test --locked --test stream_review -- --include-ignored --nocapture --test-threads=1
```

One debug run on V3D 7.1.10.2 Vulkan consumed 49,875,248 IPC bytes, uploaded 12,000,000 packed bytes in 47 queue flushes and reached 32,228,852 logical peak resident bytes. It matched CPU bounds and both 73-bin histograms for 1,000,000 compacted and 617,203 brushed rows. Projection, first filter through draw, repeated filter through draw, and brush through draw completed in 46.25, 305.82, 305.13, and 109.00 ms respectively. Automatic readback was zero. Inspection mapped 636 bytes and PNG export mapped 196,608 RGBA bytes. The enforced device limits included 134,217,728 bytes per storage binding, 268,435,456 bytes per buffer and 65,535 workgroups per dimension. Other builds were running on the same host during this sample.

## Sparse linked marks

The checked linked draw recipe uses a small, weighted cross in the orbit and projection panels for source capacities up to 8,192 rows. It measures the geometry in CSS pixels on the web and framebuffer pixels on native wgpu. The linked fragment shader accounts for the web backing texture scale, so the same glyph keeps its apparent size at higher device pixel ratios. The sparse orbit has a conservative starting scale that fits the normalized domain at the default zoom. The projection and histogram retain their normalized brush and bin semantics.

A sparse draw uses six vertices per instance and two instances per visible row, one per point panel. For compacted views the device writes the instance count into the same 28-byte indirect-argument buffer that drives linked histogram dispatch. The source capacity selects a stable draw recipe. Selections from larger sources continue to use the one-vertex point list with two panel instances, including when the retained selection becomes small. The point switch adds no storage allocation, transfer, histogram count or automatic readback.

The native graph plan and WebGPU workspace plan expose the selected mark recipe. Tests exercise the capacity boundary, verify a single compacted mark lights a neighborhood in both panels, and compare histogram totals with the original row counts.

## Native device ownership

A native runtime checks device ownership before binding uploaded inputs or resident results, drawing a surface, or reading it back. Runtime-issued buffers and textures keep their owning device token. Another runtime is rejected even when its adapter, row stride, allocation size and native buffer IDs match. Reading or cloning the exposed `.buffer` or `.color` handle still works. Keep using the runtime-issued result when passing it to the rendering and inspection APIs.

To adapt raw projection words, upload four words per row and call `runtime.projection_from_upload(upload)`. This consumes the upload and reuses its storage without dispatch or a second transfer. Supply the XYZ f32 bit patterns and the W lane required by the consumer. W of 1 denotes a projected row, W of 0 denotes an absent row, and a negative W denotes a projection error. For raw rows passed to linked rendering, use the checked projection’s coordinate range of zero or magnitudes from 2⁻⁶⁰ through 2⁶⁰. The adapter checks ownership and storage shape. For `prepare_linked_compaction`, use a checked `ResidentProjection` from `dispatch_linked_projection` or `dispatch_stream_linked_projection`. Use `runtime.upload` in place of manually constructing `Uploaded`, and this adapter in place of manually constructing a raw `Resident`.

### Streamed ridge residency receipt

The [Streamed ridge lab](../viz/web/stream-lab.html) offers a **Residency report** with a downloadable JSON snapshot. It records the applied compaction revision, the revision whose histogram was submitted, the last queue-complete range revision, and the browser brush revision. An explicit inspection records the revisions it observed. A changed range or brush clears the displayed inspection until the next request. Opening or exporting this report does not map a GPU buffer.

The storage stages account for packed input, the input and projected output during projection, original linked resources, overlap while the workspace acquires its lease, and the visible graph and its linked uniform. The overlap stage names both projection owners and counts the allocation once. The peak measures the largest stage in that scope. Explicit inspection staging has its own live and peak byte counters. The receipt separates requested logical buffer sizes from driver allocation, which is unavailable. Generic renderer startup resources, presentation textures, browser back buffers, overlays and driver resources are outside the linked storage total. The latest color attachment’s dimensions and logical byte size appear separately.

The activity section counts submitted upload, projection, range, draw and inspection work. It includes the actual uniform write spans and histogram dispatch counts, with view totals for the current range and the session. Readback entries distinguish automatic bytes, explicit inspection and metadata payloads, copy submissions and mapping requests/completions. These are API payloads and submissions. They do not measure device bus traffic or GPU timestamp durations. CPU fallback reports GPU fields as unavailable. The browser lab test independently intercepts allocations, releases, writes, submissions, copies and maps to compare these figures.

## Box and ellipse footprints

The Streamed ridge lab can compact the resident 3D projection with a rectangle or an ellipse on the source map. The source map spans −3 to 3 km on each local east and north axis. The footprint position and size controls use percentages of that fixed map. Elevation remains a separate closed interval in metres. The companion linked brush operates over the current compacted result and has its own normalized coordinates. Camera rotation does not change either selection.

Native callers can use `select_linked_predicate` with `CompactionShape::Ellipse` and a closed XYZ box. The checked projection axes determine which two coordinates form the ellipse. The remaining coordinate uses the ordinary closed box bound. The browser equivalent is `workspace.select({min, max, shape: "ellipse"})`. `select_linked_compaction` and calls without `shape` retain the closed box behavior.

Ellipse bounds on the two projection axes must lie within −256 to 256 in their respective projected units. The checker requires each indicated width to remain positive after truncating finite f32 coordinates toward zero to a 1/1024-unit lattice. Points outside the original f32 XYZ box are rejected before conversion. Each snapped coordinate is then normalized by integer division toward zero to a signed lattice with radius 1,024. The checked `std::links::linked_unit_disk_q10` predicate takes the resulting signed integer ticks. The generated i32 WGSL tests the declared domain before comparing the sum of their squares with 1,048,576, including ties. The compiler limits each arithmetic intermediate to signed i32.

The on-demand Z3 proof checks the actual source predicate for every pair in the declared [-1,024, 1,024] domain. It establishes safe integer evaluation, a nonnegative squared sum no greater than 2,097,152, and equivalent closed-disk membership. Run `viz prove` on a source file containing `use std::links::linked_unit_disk_q10;`, or run the ignored `linked_disk_q10` test with Z3. Building or rendering the program does not require Z3. The solver proof begins at the Q10 ticks. The f32 clipping and snapping path, signed division, generated shader and retained rows have separate finite checks. The Canvas path stores its Q10 ticks as exact integer-valued f64s and tests the same squared radius. The complete 2,049 × 2,049 Q10 lattice is checked against an i128 oracle and the earlier dyadic f32/f64 calculation. Use the box for arbitrary finite f32 bounds.

The footprint shares the existing 32-byte settings allocation, count and scatter passes, stable row order, indirect extent reduction, and linked histogram and draw. Merely switching shapes adds no storage or automatic readback. The Lab receipt names the applied shape, axes and precision. Changing the camera leaves the compacted rows, histogram and selected count resident.

Before switching the disk predicate from dyadic floats to i32, a native V3D Vulkan comparison warmed both shapes on the same projection and retained all 65,536 rows. Seven interleaved queue-complete frames per shape gave median times of 10.77 ms for the box and 11.85 ms for the ellipse. Both uploaded 32 bytes per selection with zero automatic readback. These samples measure the complete selection through draw on one adapter. Separate tests check exact row order, linked bins, guard suppression, an empty ellipse, and the X and Z axis permutation.

```sh
cargo test --locked -p viz-gpu --test compact_predicates -- --include-ignored --nocapture
cargo run --locked -- stream-review viz/examples/stream-lab.viz streamed_ridge \
  arrow/fixtures/normalized.arrows 2401 \
  --box -3 -3 0.35 3 3 0.80 --ellipse --inspect
```

## Resident cumulative distributions

Choose `LinkedDistribution::Cumulative` as the final argument to `Runtime::prepare_linked_compaction_with_distribution(projection, size, angles, mode)` or `Runtime::render_linked_plan_with_distribution(resident, plan, size, angles, mode)`. The existing entry points use `Histogram`. The compiler shares the two mode names as `"histogram"` and `"cumulative"` and exports the prefix dispatch contract as `LinkedProgram::CUMULATIVE`.

The histogram still bins the checked axis and applies the checked linked brush. A second device pass walks the 4 through 128 bins in increasing order and stores inclusive u32 prefixes for the full and selected populations. The row cap is 1,048,576, so every prefix fits exactly. The bars show both populations against the same full-population scale. The full series reaches 100% at the last bin when rows are present, and the selected series reaches the fraction of present rows that the linked brush selects. Empty or guard-rejected projections yield zero-height bars. The plotted prefixes follow the current normalized bin boundaries, including after compaction changes the extent.

Cumulative mode allocates one additional logical payload of `4 × (4 + 2 × bins)` bytes, or 48 through 1,040 bytes. The dispatch uses the existing histogram, uploads no parameters and shares the same submission as histogram and draw. Camera updates reuse the previous counters. Histogram mode allocates no prefix payload and issues no prefix dispatch. The compacted plan includes the new storage in its peak, and `stages()` reports the additional pass. Automatic readback stays at zero. An explicit `Runtime::linked_cumulative(surface)` maps that payload. The first four words are full count, selected count, full count for the display scale, and zero. The next two arrays contain the full and selected prefixes. The existing histogram inspection still returns the individual bins.

Run the focused native tests with an available Vulkan adapter. The first checks odd and maximal bin counts against independent CPU counts, camera redraws, empty indirect output, and guard suppression. The timing test pairs complete brush-to-display submissions on the same 66,048-row projection with a 320 × 240 viewport and 128 bins. It includes one 24-byte brush write, device histogram and draw for both modes. Cumulative mode adds its single dispatch and changes panel fill coverage. Sixteen interleaved samples per mode follow two warm-ups, and inspections occur after the last timed frame.

```sh
cargo test --locked -p viz-gpu --test cumulative cumulative_resident_selection_and_indirect_draw -- --include-ignored
cargo test --locked -p viz-gpu --test cumulative measure_cumulative_linked_updates -- --include-ignored --nocapture
```

Two quiet V3D 7.1.10.2 Vulkan runs started at 77.65 °C and 78.75 °C. Neither showed an active throttle flag at the start or finish. In milliseconds, the histogram p50/p95 was 4.494/4.902 and 4.478/5.663. Cumulative p50/p95 was 4.585/8.873 and 4.610/4.823. Both runs verified the device results after timing. The observed median difference was 0.091–0.132 ms for the whole update, including the change in bar heights. With 16 samples per run the nearest-rank p95 is the largest sample, and the tail varied across runs.

## Equal-tail bin summaries

Use `--equal-tail` with `viz stream-review` to draw low-decile, median and high-decile markers for the full and brushed populations. It works with the regular histogram and with `--cumulative`. Native Rust callers opt in through `LinkedViewOptions { distribution, equal_tail: true }` and `Runtime::render_linked_plan_with_options` or `Runtime::prepare_linked_compaction_with_options`. The regular entry points keep their existing allocation and dispatch counts.

The device reduces the resident bin counts after the linked brush applies. For a population of `n` rows it looks up the 1-based ranks `ceil(n/10)`, `ceil(5n/10)` and `ceil(9n/10)`. The brushed subset uses its own count. The first bin whose inclusive prefix reaches a rank supplies that bin index. Ties remain in their bin and a singleton repeats one index three times. The markers use the centers of these bins and a line between the tail markers. The returned indices describe the normalized f32 histogram of the checked axis. They give bin locations without reconstructing coordinates or interpolating observations. The [grouped quantile reducer](quantiles.md) computes a separate Type-7 statistic over original f64 values.

This summary requires the exact checked `std::links::linked_bin` definition. Other admitted histogram expressions can reorder the axis and remain available for ordinary bins and cumulative counts. The versioned recipe identifies both that checked bin definition and `std::links::linked_decile_rank`. The compiler checks and lowers the rank expression to bounded i32 computation. The domain caps the population at 1,048,576 and accepts numerators 1, 5 and 9. The expression `(numerator * count + 9) / 10` computes the inclusive rank without overflowing. The checked contract asserts that the rank lies in the population and satisfies the exact integer ceiling inequalities.

One additional device dispatch scans at most 128 bins for each of two populations. It writes a 32-byte buffer containing `[count, p10_bin, p50_bin, p90_bin]` for each population. An empty population stores zero count and three reserved integer sentinels. Inspection renders those sentinels as null and the GPU hides the associated markers. The result stays resident for camera redraws. Marker rendering consumes it in the same draw pass as the other panels. Enabling the summary adds 32 logical device bytes, no new parameter upload, and zero automatic readback. Native and browser hosts allocate only when requested. Native `inspect_linked_equal_tail` and `stream-review --inspect` explicitly read the 32-byte payload and report it separately from histogram, cumulative, projection guard and pixel export.

The native fixture checks exact results against independently sorted per-row bin indices and validates empty, singleton, ties, odd and maximum bin counts, device ownership, camera redraws and projection guard suppression. Run it alongside the checked contract and bounded Arrow CLI receipt tests.

```sh
cargo test --locked -p viz-lang-compiler --test links
cargo test --locked -p viz-lang-compiler --test links z3_proves_the_guarded_decile_rank_interval -- --include-ignored
cargo test --locked -p viz-gpu --test equal_tail equal_tail_has_exact_order_ranks_and_optional_gpu_markers -- --include-ignored
cargo test --locked -p viz-lang --test stream_review cumulative_stream_receipt_accounts_for_prefix_storage_and_optional_inspection -- --include-ignored
```

The paired timing fixture submits normalized brush updates over the same resident source with 128 bins and a 256 × 192 surface. Eight interleaved samples per mode follow two warm-ups. Timing includes the 24 B brush update, histogram, summary where enabled, markers and draw through queue completion. It excludes setup and explicit inspection. A CPU sort checks the device result after each measured workload.

| Rows | Histogram median / max (ms) | Histogram with equal-tail markers median / max (ms) |
| ---: | ---: | ---: |
| 66,048 | 4.228 / 4.390 | 4.332 / 4.712 |
| 1,048,576 | 44.556 / 45.188 | 45.080 / 46.888 |

The V3D 7.1.10.2 Vulkan host started at 73.25 °C and finished at 74.35 °C without an active throttle flag. This is an end-to-end brush and draw measurement. It includes the additional marker draw and does not isolate the rank kernel.

```sh
cargo test --locked -p viz-gpu --test equal_tail measure_equal_tail_brush_updates -- --include-ignored --nocapture
```

## Brush-only histogram refresh

An initial linked frame or a new compacted selection computes the full and brushed populations together. This includes compaction changes that retain the same number of rows. A linked brush update keeps the projection, domain and binning scheme resident, clears only the selected count and selected bins, and dispatches the selected population path. It evaluates the checked selection first and computes a bin only for a matching row. The full count, peak, reserved word and full bins retain their values. Custom checked selection and bin expressions work through the same eligibility rules as the fused path.

The compiler exposes both entry points, the exact generated shader hash and the byte ranges for the partial clear in the `viz-lang:linked-histogram@2` recipe. The recipe distinguishes counted and ordinary sources through their actual shader hashes. The clear ranges are offset 4 for 4 bytes and offset `4 × (4 + bins)` for `4 × bins` bytes. The browser can take the range information directly from its counted or ordinary checked recipe. Both paths update the existing histogram buffer, without changing its size, allocation count or readback format. Optional cumulative counts and rank bins consume the new selected counts. A camera redraw reuses all derived counts.

Native brush updates still write 24 B. The queue clears and rebuilds the selected counters in the same submission as the dependent summaries and draw. Native same-surface setters serialize uniform writes and submission. Explicit inspections serialize with those setters and see complete submitted frames. Compaction reselect has exclusive access to its workspace and rebuilds the full histogram. Those paths perform no automatic readback. No extra buffers are allocated for partial refresh, and the ordinary histogram inspection payload is unchanged.

The native raw-upload adapter preserves a writable buffer handle. For those surfaces, a brush update retains the full refresh to observe changes made through that handle within the existing domain. The surface recipe reports the absent partial clear. Checked projected and compacted buffers use the brush-only path.

The native tests compare per-bin counts with independent input oracles on ordinary and compacted projections, including custom helpers, closed boundaries, empty populations, same-count reselect with a different domain, and simultaneous camera and brush callers. The timing fixture alternates narrow, broad, full and empty brush updates on the same resident projection. It includes the existing draw and final queue synchronization, and reads results only after timing.

```sh
cargo test --locked -p viz-gpu --test linked_brush brush_preserves_full_revision_across_same_count_compaction_and_empty_output -- --include-ignored
cargo test --locked -p viz-gpu --test linked_brush shared_surface_updates_and_inspections_observe_whole_frames -- --include-ignored
cargo test --locked -p viz-gpu --test linked_brush measure_linked_brush_workloads -- --include-ignored --nocapture
```

Two runs per executable used a baseline, candidate, candidate, baseline order, with eight samples per workload in each run. V3D 7.1.10.2 Vulkan ran the initial compaction before timed frames. Each sample included one normalized brush update, the existing point and bar draw, and queue completion. The ranges below span the two run medians for each executable. Each run began at 73.25–77.65 °C and ended at or below 80.4 °C without an active throttle flag.

| Rows | Brush | Full refresh median range (ms) | Brush-only refresh median range (ms) |
| ---: | --- | ---: | ---: |
| 66,048 | Narrow | 4.09–4.29 | 3.71–4.21 |
| 66,048 | Broad | 4.33–4.56 | 4.05–4.58 |
| 66,048 | All | 4.63–4.63 | 3.97–4.75 |
| 66,048 | Empty | 4.01–4.04 | 3.82–3.84 |
| 1,048,576 | Narrow | 44.16–44.66 | 41.90–41.93 |
| 1,048,576 | Broad | 45.86–46.53 | 43.19–43.37 |
| 1,048,576 | All | 46.58–46.99 | 43.81–44.19 |
| 1,048,576 | Empty | 43.54–43.94 | 40.67–40.87 |

The largest workload improved by roughly 5–7% at the median. Several lower-row median ranges overlap, and a few individual tails rose. These samples measure the complete interaction with ordinary bars, excluding adapter setup, buffer allocations, pipeline creation and explicit inspection. The second compute entry point introduces an additional pipeline and bind group on native. It reuses the existing counters and linked settings allocations.

### Inspect the source grid

`--source-grid COLUMNS` adds a separate image with one cell per projected input ordinal. Columns must divide the accepted row count exactly, and both image dimensions must fit the device limits. Cells run left to right from the upper-left corner. Ordinals are assigned after the chart’s missing-data policy, before compaction. They refer to accepted input positions across the stream. If rows were dropped, these positions differ from raw file row numbers.

```sh
cargo run --locked -- stream-review viz/examples/stream-lab.viz streamed_ridge \
  arrow/fixtures/normalized.arrows 2401 --source-grid 49 \
  --source-row 101 --grid-png target/ridge-source-grid.png
```

The grid distinguishes excluded cells, retained cells, and retained cells inside the normalized brush. Selection and brush redraw it on device. The projection guard suppresses the linked display when projection errors occur. `--source-row ORDINAL` explicitly reads one 4-byte inverse index and reports a zero-based retained slot or null. A null lookup can mean the row was excluded or did not produce a valid projection. Use `--inspect` to check the overall projection guard.

Grid mode adds 8 bytes per accepted row for the forward and inverse source indices, a 16-byte settings buffer uploaded once, and 4 bytes per cell for the color texture. The main plotting buffers and the grid stay resident across redraws. Automatic readback remains zero. `--grid-png` explicitly reads the grid into a separate new file. The receipt reports the unpadded RGBA payload, padded staging allocation, encoded PNG bytes, and timing. It adds the payload to the explicit export total. `--png` still exports the main linked panels and can accompany the grid export at a distinct new path.

`--focus-row ORDINAL` requires `--source-grid` and marks a retained projected row in the orbit, map and histogram. The marker lookup uses the inverse index on device. A filtered ordinal produces no marker. The option is independent of `--source-row`, which explicitly inspects the retained slot. Focus writes one four-byte encoded ordinal into the existing source grid settings buffer at byte offset 8 and submits one redraw. It adds no resident allocation, automatic readback, histogram dispatch or source-grid redraw. The receipt separates its settings upload and queue-complete draw time from the brush, explicit inspection and PNG exports. The linked PNG includes the current marker. The source-grid PNG remains the same for the same range and brush.

```sh
viz stream-review viz/examples/stream-lab.viz streamed_ridge \
  arrow/fixtures/normalized.arrows 2401 --box -3 -3 0.35 3 3 1.10 \
  --source-grid 49 --focus-row 101 --png target/ridge-focused.png
```
