# Linked projection density in the browser

Projection density replaces the two-dimensional points panel with a checked 32 × 32 grid. The 3D orbit and the linked histogram remain available, including cumulative counts and equal-tail markers. Each cell contains the number of retained valid points and the number inside the current projection brush and histogram slice. The brush tests each point before binning, so a brush through part of a cell can select some of its points. A compacted plot bins its current retained range.

Use the projection's **Density map** control when the chart has a checked density recipe. Only charts with the recognized equal-width bin and selection definitions expose the mode. Point mode stays available for other checked definitions. Both projection modes require WebGPU for drawing.

Projection cells use zero-based columns from left to right and zero-based rows from bottom to top. A cell's normalized bounds are half-open along each axis, with the final upper edge included. The cell focus indicator lives in the overlay. The caller can enable picking to let touch or pointer choose a cell and let the arrow keys move focus. Escape leaves cell picking and returns the projection to ordinary brushing.

Brushing one cell retains the existing histogram slice. The checked point predicate uses closed bounds, so the host moves each interior upper edge down by one Float32 value. Points exactly on a shared boundary belong to the next cell. The outer top and right edges still include 1.

## Device work and inspection

Point mode begins without a density allocation or pipeline. The first density draw creates an 8,216-byte resident buffer for the orbit draw arguments, status and peak, and the full and selected count planes. A new range or projection refreshes both planes. Changing only the brush or slice clears and recomputes the 4,096-byte selected plane. Rotation, resizing and focus movement reuse the counts. Density draws reuse the existing view uniform and submission. The buffer remains available when switching back to points and is released with its resident chart.

The overlay does not copy data from the device. Choose **Inspect cell** to read one cell's guard and two counts in a single 12-byte readback. The host discards the result if the source, range, brush, mode or cell focus changed while it was pending. The result gives normalized extents without copying source coordinates or physical bounds. A guarded projection reports an error on explicit inspection. A valid empty range reports zero counts.

Run `VIZ_LINKED_DENSITY_WASM=target/viz/viz.wasm node viz/tests/linked-density.mjs` against a paired Wasm build and Chromium with WebGPU. The test compares direct and compacted cell counts for both sparse and dense draws. It checks brush boundary ties, empty and guarded ranges, bytes and submissions, unsupported definitions, separate histogram controls, and overlay-only keyboard and touch input. See the [native density study](../../docs/linked-density.md) for native rendering and inspection.

The ordinary direct and compacted point descriptors omit the density shader suffix. The first density activation requests the matching shader from the checked Wasm instance using the producer source, mode and exact shader hash. A cell inspection reports both the range revision (null for a direct projection) and `brushRevision` for the submitted histogram. The host discards an inspection overtaken by a change to the selection, projection or owner.

## Pin a line to compare

[Compare two density lines](https://cahaber.github.io/viz-lang/viz-lang-Stream.html?density=14,10&line=row&compareLine=column,14) or select a row or column in the live density map, then choose **Pin a line to compare**. The comparison starts at the same coordinate. Change either orientation or fixed index independently. The orange guides share a sample index. Use the slider, keyboard arrows, or tap a plot to move the guides together. **Read share** and the corresponding comparison button inspect separate cells. Both charts continue to follow brush changes. **Remove comparison** releases just the second chart.

Add `compareLine=column,14` to a valid density line link to start a comparison directly. The control needs WebGPU. Each canvas owns a separate checked chart with a private selector, marks and guard. With `runtime.attachHistogramChart`, pass `slot: "secondary"` and a fresh canvas to request the second output. `runtime.histogramCharts(producer)` returns the per-slot activity and combined logical payload. The referenced total counts each shared port once. Stream's live logical storage excludes the presentation canvases and lists their byte estimates separately. See the [native replay](../../docs/linked-density.md#compare-two-lines).

## Compare a histogram and a density line

Choose **Compare a histogram and a density line** in the gallery (`?action=compare-histogram`), or open [the mixed ridge study](https://cahaber.github.io/viz-lang/viz-lang-Stream.html?density=14,10&line=histogram&compareLine=column,14). This starts with the left half of the projection brushed. The primary plot starts on histogram bin 10. The secondary starts on column 14, with the read cursor at row 10. A row line instead takes its read cursor from the column in `density`. The histogram index clamps to its last bin if the requested cursor is higher than its bin count.

From an already-open histogram, choose **Add a density line** to keep its current brush and slice. The line and histogram have independent cursors. Move the line or either cursor using the pointer, touch or keys. **Inspect bin** reads the histogram’s all and selected counts. **Read row** or **Read column** reads the corresponding pair in one density cell. Each action maps 32 bytes and neither chart reads data automatically. Moving an independent cursor or line clears its own inspection. A brush or slice change invalidates both. The ridge preset reports 99 selected out of 179 in bin 10 and 4 out of 4 at cell (14, 10).

Both outputs attach to the same producer with independent selectors, marks, guards and revisions. The secondary shares the producer’s density planes. **Remove comparison** releases the secondary while leaving the histogram open. See the browser checks in `viz/tests/mixed-ui.mjs` and the native request in the gallery inspector.
