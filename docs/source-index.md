# Stable source ordinals on the device

Opt-in indexed compaction preserves row identity across box and ellipse selections. It refers to the input of compaction, where each row occupies one f32 XYZ/status projection record. An ordinal refers to that projected input after any upstream missing-data policy, sorting, or filtering. An ordinal remains meaningful for that input and revision. A consumer that needs original Arrow row numbers or a durable data key must retain its own mapping to those rows.

`Runtime::prepare_indexed_compaction(&Resident)` checks the same single-mark f32 projection and device ownership as `prepare_compaction`. It also checks for the fourth storage binding needed by indexed scatter. The workspace retains one additional `STORAGE | COPY_SRC` buffer with two contiguous arrays of scalar u32 words. Capacity N and selected count have distinct roles.

| Buffer words | Meaning |
| --- | --- |
| `0 .. selected_count` | Zero-based source ordinals in the same stable order as compacted rows. |
| `selected_count .. N` | Outside the published forward prefix. |
| `N .. 2*N` | For each projected source row, a one-based compacted ordinal or zero if rejected. |

The existing selection predicate determines membership, including its finite-coordinate and validity checks. Indexed scatter writes the inverse word for every projected source row on each selection, including empty selections. It writes the forward prefix using the same stable rank as the compacted row. Device consumers use the retained count for the forward range and capacity for the inverse base. Submit consumers before starting another selection on the workspace. The allocation is reused across selections and the two maps describe the current selection.

The compiler publishes the optional pass under `LinkedCompactionRecipe.sourceIndex`. It uses binding 8 named `sourceIndex` in `scatter_indexed`. `shaderHash` identifies the serialized checked compact shader using the compiler's existing hash convention. The default pass list still uses `scatter_rows`, with no index binding or allocation. Indexed scatter replaces that dispatch, using the same group count. Additional logical resident storage is `8 * N` bytes (8 MiB at 1,048,576 rows). Selection still writes the same 32-byte settings and performs zero automatic readbacks. These figures describe the logical buffer payload and exclude driver allocation or cache traffic.

`Compaction::source_index_buffer()` and `Compacted::source_index_buffer()` expose the opted-in buffer to device consumers. Native `Runtime::inspect_compacted_indices(&Compacted)` checks ownership and copies the selected forward prefix. It transfers 4 bytes for the count plus 4 bytes per published ordinal, with count-only inspection for an empty result. It does not read the inverse or the unpublished tail.

Run the focused tests with a working hardware adapter. The timing test retains identical projected input for both variants and alternates their order across paired selections of 50% or 100% of the rows. It waits for queue completion on each sample and inspects after timing. The result describes complete selection cost on that adapter, including command encoding, submission and the wait.

```sh
cargo test --locked -p viz-lang-compiler --test source_index
cargo test --locked -p viz-gpu --lib source_index_tracks -- --include-ignored --nocapture
cargo test --locked --release -p viz-gpu --lib source_index_paired -- --include-ignored --nocapture
```

A Raspberry Pi 5 run on V3D 7.1.10.2/Vulkan used a Cargo debug test executable built with `CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=1`. Each variant had 21 measured selections of 1,048,576 source rows after both variants warmed up. CPU temperature was 73.8°C at the start and 76.0°C at the end.

| Variant | Additional logical bytes | Queue-complete p50 | Queue-complete p95 |
| --- | ---: | ---: | ---: |
| Plain | 0 | 63.875 ms | 66.535 ms |
| Indexed | 8,388,608 | 68.768 ms | 69.271 ms |

The benchmark compares the two entry points in the same checked shader module on one device. Shader compilation, the initial input upload, index allocation and explicit inspection were outside the timed interval. The benchmark checked the exact published ordinal sequence for a separate selection after timing.

## Use the map in a second resident view

An optional [source grid](../viz/docs/stream-grid.md) places accepted input ordinal `i` at column `i % columns`, row `floor(i / columns)` from the upper left. Choose a positive width dividing the source capacity exactly. Both dimensions must fit the adapter's 2D texture limit. The browser requires an unconfigured WebGPU canvas owned by only one workspace at a time.

```js
const graph = await runtime.prepareLinkedCompaction(chart, {
  sourceGrid: { canvas, columns: 49 }
})
const selected = await graph.select({ min: [-3, -3, 0.35], max: [3, 3, 0.8] })
view.update(selected)
await view.ready()

// Queue an ordinal for the next linked redraw. Use null to clear.
if (graph.focusSourceRow(200)) view.redraw()

// An explicit lookup requests the inverse word. A retained point costs an
// additional 16 bytes when point is true. Both results name the revision.
const { slot, point } = await graph.inspectSourceRow(200, { point: true })
```

For an index with no second display, request `{sourceIndex:true}`. An explicit `graph.inspectSourceIndices()` returns a revision and a typed `ordinals` array containing exactly the published forward prefix. It reads four bytes for the count and four per selected ordinal. No slots are read for an empty selection. A new selection during an inspection invalidates the pending result, including a same-length replacement. A brush alone changes the highlighted subset in the linked view and leaves the ordinal maps intact.

In native Rust, `Runtime::prepare_linked_compaction_with_source_grid` takes the existing projection, viewport, camera and linked options plus a column count. Use `LinkedSurface::source_grid_texture` for the retained texture and `source_grid_recipe` for its shader identity and bindings. Explicit operations include the four-byte `Runtime::inspect_linked_source_row` and the unpadded `Runtime::read_linked_source_grid_rgba`. The [stream-review command](compaction.md) separates indexing, texture storage, one-time shape upload, lookups, padded staging and PNG export.

### Follow one ordinal on the device

In Rust, call `Runtime::set_linked_source_focus(surface, Some(200))` or pass `None` to clear. Each change writes one four-byte word into the existing grid uniform and redraws the linked surface. In the browser, `graph.focusSourceRow(ordinal)` requests a focus and returns whether the current uniform needs updating. The next draw submits the last request, coalescing pointer events between frames. The receipt reports four bytes per changed ordinal separately from initialization and explicit inspection. Neither path copies coordinates, redraws the grid or reruns reductions on a focus change alone.

The marker vertex shader uses the current inverse map on every draw. A retained row gets a ring at the orbit position, a ring at the projected point and a ring aligned to its distribution bin. The orbit uses the same sparse or dense projection as the points. The checked selection predicate determines the highlight color. A missing inverse entry or a failed projection guard suppresses all three markers. A later compaction can bring the same ordinal back. The mount’s row order determines ordinal identity.

The fragment program reads the inverse map, the original linked view's compacted positions and domain, and the same checked brush predicate as the histogram. An invalid projection guard blanks the entire companion. The maps describe compaction membership even when an independent projection guard suppresses display. Query the guard before interpreting a manually inspected slot as a visible point. Each presentation cell adds four logical bytes, and the shape costs one 16-byte uniform. A selection or brush submits the grid in the same command buffer as the linked draw. Camera motion reuses the grid. The measurements above isolate scatter indexing and exclude this second render pass.
