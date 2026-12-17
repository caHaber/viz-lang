# Resident projection density

A linked surface can show exact 32 × 32 counts in the existing projection panel. The orbit and histogram retain their controls. The density reduction uses the same normalized projection channels, checked equal-width bin, and checked closed brush and slice as the linked chart. It tests the brush and slice per point, then adds that point to its cell. Cell columns increase rightward and rows increase upward. Both coordinates are zero-based and the last cell includes the upper endpoint.

The grid represents the current projected domain. Stable compaction recomputes that domain from the rows it retains, so the same cell can represent a different physical extent after a new range selection. The returned cell bounds are normalized. A count measures the selected chart projection at device f32 precision. The four-byte count for each population is exact for the admitted row limit.

## Native opt-in

Use `Runtime::render_linked_plan_with_density` for a direct linked projection. Use `Runtime::prepare_linked_compaction_with_density` for checked stable compaction. Both accept the existing `LinkedViewOptions`; the compacted constructor also accepts optional source-grid columns. Existing constructors still draw projection points. They allocate no density buffers and create no density pipelines.

`LinkedSurface::density_recipe()` gives the checked shader, dimensions and byte layout. `LinkedCompactionPlan::density_bytes` reports the extra resident allocation and participates in the plan's peak and stage lists. Code that constructs the public plan as a struct literal can set this new field to zero for a point plan. Use the runtime constructors to obtain an executed plan.

```rust,ignore
let mut graph = runtime.prepare_linked_compaction_with_density(
    &projection, [640, 480], [0.7, 0.5], options, None,
)?;
runtime.select_linked_compaction(&mut graph, selection)?;
let surface = graph.surface().expect("selection submitted");
let revision = surface.density_activity().expect("density enabled").revision;
let cell = runtime.inspect_linked_density_cell(surface, [16, 16], Some(revision))?;
```

The single 8,216-byte device buffer contains 16 bytes of orbit draw arguments, a four-byte guard, a four-byte peak, and two 4,096-byte count planes. The pipeline draws directly into the existing frame texture. A range change clears both count planes and recomputes them even when the number of retained rows stays the same. A brush or slice change clears only the selected plane if the input is immutable. A raw writable projection refreshes both planes on the next selection command. Camera and source focus redraw from the existing counts without changing the density revision. The direct and compacted paths submit one additional compute stage on each density refresh in their existing command encoder.

Each cell inspection checks device ownership, coordinates and the optional revision before submitting. It copies the guard and both counts as one 12-byte staging operation, mapping once. A nonempty plane with an unusable normalization span reports guard 2, even when the producer has already set its general failure flag. Each span needs a finite, positive, normal f32 width. The same rule applies when finite endpoints overflow on subtraction. Other producer failures report guard 1, including an invalid projection with no valid rows. An empty selection has valid zero counts. The inspection transfers no position words. `density_activity()` separates full and brush dispatches, clears, draws and completed inspection bytes. Automatic readback stays zero.

## Native checks and cost

```sh
cargo test --locked -p viz-gpu --lib projection_density -- --include-ignored --nocapture
cargo test --locked -p viz-gpu --test linked_density -- --include-ignored --nocapture
```

The oracle checks every cell against independent f32 arithmetic for direct and counted projections, with a permuted axis order, endpoint and interior bin boundaries, brush and slice intersection, equal-size reselection, an empty projection, an exact singleton that expands its domain, a mutable raw input and guarded normalization. The image check compares the replaced panel while preserving the orbit and histogram pixels. The focused test also checks source-grid coexistence and intentional readback.

The paired timing uses 2,401 and 1,048,576 rows, with a spread grid and a single-cell cluster at each size. A resident source feeds both point and density views. It measures complete range selection, brush, and camera operation through queue completion on each lane, with alternating order. The timings include the change in projection rendering work along with density compute cost. Pipeline creation, upload, and exact cell inspection happen outside the timed intervals. Run on an idle adapter; `VIZ_LINKED_DENSITY_PAIRS=1` executes a validation smoke without a percentile claim.

A Raspberry Pi 5 run used V3D 7.1.10.2 through Vulkan, a 256 × 192 raster and a Cargo debug test executable built with `CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=1`. Each mode had 11 measured samples per workload and operation. The reported run started at 77.65°C and ended at 80.40°C. Both boundaries reported only historical throttle flags. An earlier run reached 83.15°C and had an active soft temperature limit at its final check. The table uses the cooler repeat. With 11 samples the nearest-rank p95 is the slowest sample.

| Rows and distribution | Operation | Points p50 / p95 | Density p50 / p95 |
| --- | --- | ---: | ---: |
| 2,401 spread | Range | 2.81 / 3.09 ms | 2.72 / 4.71 ms |
| 2,401 spread | Brush | 1.88 / 3.86 ms | 1.70 / 1.95 ms |
| 2,401 spread | Camera | 1.45 / 1.76 ms | 1.20 / 1.32 ms |
| 2,401 single cell | Range | 3.90 / 4.33 ms | 3.41 / 3.77 ms |
| 2,401 single cell | Brush | 2.87 / 3.19 ms | 2.44 / 2.56 ms |
| 2,401 single cell | Camera | 2.48 / 2.92 ms | 1.85 / 2.56 ms |
| 1,048,576 spread | Range | 174.00 / 177.52 ms | 128.36 / 129.68 ms |
| 1,048,576 spread | Brush | 83.04 / 85.27 ms | 34.73 / 35.52 ms |
| 1,048,576 spread | Camera | 73.05 / 75.45 ms | 14.97 / 17.38 ms |
| 1,048,576 single cell | Range | 249.20 / 250.93 ms | 192.40 / 201.67 ms |
| 1,048,576 single cell | Brush | 158.03 / 159.15 ms | 99.12 / 99.77 ms |
| 1,048,576 single cell | Camera | 145.91 / 148.60 ms | 75.98 / 81.92 ms |

These queue-complete times compare the displayed point and density modes. Their render workloads differ because density replaces the projection point draw while retaining the orbit. The single-cell case also concentrates its updates on a small number of atomic counters. The timing ratio therefore includes both projection rendering and density reduction.

## Feed a density row or column to a checked chart

A density line supplies 32 rows of the existing checked
`bin, bins, total, selected` table. A row fixes the second projection axis,
counting from the bottom, and varies the first. A column fixes the first
axis, counting from the left, and varies the second. The fixed interval is
`[index/32, (index+1)/32)`, including the upper endpoint at index 31. The
coordinate along the strip is the normalized cell centre. Labels follow the
checked projection axis order, including permutations such as Z then X.

The standard selected-fraction chart divides a cell's selected count by
that same cell's total. Selection includes the current projection brush and
histogram slice. Empty cells have no point. Occupied but unselected cells
plot zero. Counts remain exact when packed into Float32 within the supported
producer capacity of 1,048,576 rows. Chart expressions use Float32 arithmetic.

In Rust, compile `HistogramChart::compile_density_line` and attach it to a
checked density surface using `Runtime::attach_density_line_chart` or
`attach_compacted_density_line_chart`. `set_density_line_chart` accepts
`DensityLine::Row(index)` or `DensityLine::Column(index)`. In the browser,
draw the producer density first, then pass `line: {row: index}` or
`line: {column: index}` to `runtime.attachHistogramChart`. The returned
child's `setLine` updates the strip. A pending batch of moves uses its last
selector. Points mode or a temporarily undersized child canvas suspends
the companion until a valid producer frame can render it again.

The child shares the 8,216-byte producer plane allocation and its domain.
It adds 512 bytes each for packed rows and marks, a 32-byte guard domain,
176 bytes of draw settings, and a four-byte selector, before color storage.
Brush and range updates run the child's pack, Project, guard, and draw in
the producer's submission. Moving the selector does the same child work in
one separate submission and writes only its four-byte control. The
producer density, histogram, and color frame are reused. Ordinary camera
and focus frames reuse the child, except when its presentation needs a
redraw. These paths do not map coordinates, counts or marks.

An optional inspection takes a published producer, range, density,
attachment, and selector generation. The single-slot inspection reads 24
bytes for guard, plotted count, and mark, or 32 bytes with its exact counts.
Guard code 1 suppresses a failed producer projection, code 2 catches an
invalid selector, counts or chart projection, and code 3 catches invalid
density normalization. A passing but empty strip has guard code zero and
no marks.

Query the checked line recipe before opening a device, or replay a row and
then move to a column in the native stream review:

```sh
printf '%s\n' 'use std::charts::brush_fraction;' | \
  viz histogram-plan viz/examples/stream-lab.viz streamed_ridge 2401 - brush_fraction --counted --density-line
viz stream-review viz/examples/stream-lab.viz streamed_ridge arrow/fixtures/normalized.arrows 2401 \
  --density-line row 8 --move-density-line column 14 --fraction-bin 8 \
  --brush 0 0 0.5 1 --slice 0 1
```

The plan binds the checked density shader identity and the exact counter
plane layout. Selector changes advance only the line generation. The
native receipt times the selector write and child-only submission through
queue completion. The browser separates requested inspection bytes from
completed maps, so discarding a late result does not hide transfer work.

The focused native driver checks row and column parity, shared boundaries,
guard and ownership behavior, same-size reselection, and movement costs.
The timing case compares nine alternating pairs after three warmups, at
2,401 and 1,048,576 input rows. It measures complete submissions on the
same device and leaves inspection to the end of each case.

```sh
source target/env.sh
CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=1 \
  cargo test -p viz-gpu --test density_line -- --ignored --skip queue_complete_cost
CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=1 \
  cargo test -p viz-gpu --test density_line -- --ignored --exact density_line_queue_complete_cost --nocapture
```

On V3D 7.1.10.2 through Vulkan, the native debug executable
(`CARGO_PROFILE_TEST_DEBUG=0`, one build job) ran the paired case at 74.35°C
before the test and 79.85°C after it. Neither boundary reported an active
throttle flag. The table gives complete update p50/p95 in milliseconds.
With nine measured pairs, the nearest-rank p95 is the largest sample.

| Source rows | Control full | Line full | Control brush | Line brush | Selector only |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 2,401 | 2.852 / 3.653 | 3.465 / 4.569 | 1.803 / 2.178 | 2.505 / 3.162 | 0.850 / 0.964 |
| 1,048,576 | 130.487 / 134.492 | 130.927 / 132.077 | 36.485 / 38.563 | 37.166 / 37.729 | 1.147 / 1.535 |

The line added 197,844 logical bytes including its 256 × 192 color target.
No automatic readback ran in the timed frames. The post-timing check
explicitly inspected 32 bytes. These are queue-complete frame timings from
one host. They include rendering and do not isolate the individual kernels.

## Compare two lines

[Compare two density lines](https://cahaber.github.io/viz-lang/viz-lang-Stream.html?density=14,10&line=row&compareLine=column,14) on the synthetic folded ridge or choose **Compare two density lines** in the [gallery](https://cahaber.github.io/viz-lang/examples.html?action=compare-lines). Each view has an independent fixed-coordinate selector. Both start from the same retained 32 × 32 density map and share the normalized brush, slice and sample index. For opposite orientations the same index refers to different physical axes. A cell without observations has no plotted mark.

```sh
viz stream-review viz/examples/stream-lab.viz streamed_ridge \
  arrow/fixtures/normalized.arrows 2401 --brush 0 0 0.5 1 \
  --density-line row 10 --compare-line column 14 \
  --fraction-bin 14 --fraction-counts
```

The primary cell is column 14, row 10. The comparison cell is column 14, row 14. `--move-density-line` moves only the primary. Each chart has independent `activity`, `plan` and `bin_inspection` fields under `brush_fraction` and `comparison_fraction`. Omitting `--fraction-bin` avoids both inspections. Requesting one bin on both charts reads 48 bytes altogether, or 64 with counts. `--fraction-png` exports only the primary. Native activity separates logical RGBA bytes and mapped staging bytes with row padding from the inspection traffic.

Rust methods with the `_at` suffix take a `LinkedChartSlot` after the surface or compacted graph. Methods without a slot use `Primary`. For example, call `attach_compacted_density_line_chart_at(&mut graph, LinkedChartSlot::Secondary, &recipe, line, size)` to install a second chart. A replacement is validated before the slot changes. Each attachment gets a distinct revision token. Moving one selector uploads four bytes and redraws its own chart. A new range or brush updates both consumers in the parent's submission. Camera motion alone reuses both. Failed projection guards suppress the affected output and a failed source guard suppresses both.

`surface.histogram_charts()` reports each plan. Its `referenced_bytes` covers the resources used by the consumers, counting their common source buffers once. Add only `additional_peak_bytes` to a producer total. `graph.plan().peak_resident_bytes` already includes both outputs. In this example each chart adds 1,056 bytes of data and guards, 176 bytes of settings, a four-byte selector and its own color target. Both reference the same 8,216-byte count planes and header and the same producer domain. These logical sizes exclude driver bookkeeping and separate export staging.

The [native tests](../runtime/tests/density_line.rs) check revisions, controls, ownership, exact counts, shared storage and teardown. The [browser tests](../viz/tests/histogram-chart.mjs) also exercise failed attachment and a suspended viewport while a sibling remains active.

## Compare a histogram and a density line

[Open the folded ridge](https://cahaber.github.io/viz-lang/viz-lang-Stream.html?density=14,10&line=histogram&compareLine=column,14) or choose **Compare a histogram and a density line** in the gallery. The braid and spiral also support this view. Both charts open with the left half of the projection brushed. In a running histogram use **Add a density line** to keep the current brush and slice.

The ridge histogram groups elevation into 28 bins. Its bin 10 contains 179 observations, 99 in the brush. The second chart follows column 14 of a 32 × 32 projection. Its row 10 contains four observations, all four selected. The two index controls are independent. Moving an inspection guide discards that reading. A brush change invalidates both readings.

```sh
viz stream-review viz/examples/stream-lab.viz streamed_ridge \
  arrow/fixtures/normalized.arrows 2401 --brush 0 0 0.5 1 --slice 0 1 \
  --brush-fraction --compare-line column 14 --fraction-bin 10 --fraction-counts
```

The CLI uses a common inspection index and rejects an index outside either port before opening a device. Each result reports its own revision and guard. The two explicit 32-byte inspections include the exact integer counts. The automatic readback budget remains zero. The resident histogram and density map belong to the producer and are counted once. Detaching one consumer leaves the other's buffers live. See the [direct and compacted graph tests](../runtime/tests/mixed_consumers.rs) and [browser interaction checks](../viz/tests/mixed-ui.mjs).
