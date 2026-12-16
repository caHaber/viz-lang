# Native stream review

Use `viz stream-review` to compare retained linked views on an Arrow IPC stream. See the [native stream protocol](compaction.md#review-a-native-stream-from-the-cli) for accepted-row counts, provenance, and selection bounds.

```sh
viz stream-review viz/examples/stream-lab.viz streamed_ridge \
  arrow/fixtures/normalized.arrows 2401 --brush-cell 14 10 --density-cell 14 10 \
  --cumulative --equal-tail --source-grid 49 --focus-row 101
```

`--density` replaces the projection’s points with a 32 × 32 density grid. Orbit marks, the distribution, the brush, and source-row focus still use the retained selection. Density requires the checked equal-width bins and checked linked selection. Each projected point is tested against the brush before its selected count is added to a bin.

`--density-cell COLUMN ROW` reports one cell after the final brush and optional focus redraw. Both indices are zero-based and run from 0 through 31. Columns increase rightward and rows increase upward in the projection’s axis order. The normalized bounds in the receipt describe the cell; its last row and column include the upper endpoint. `total` counts compacted points in the cell before the brush, and `selected` counts those inside the brush. An empty valid selection returns zero for both. A failed projection guard or invalid domain produces a diagnostic.

Use `--brush-cell COLUMN ROW` to brush exactly one density cell. It enables the density view and leaves inspection off unless requested separately. At interior cell boundaries the closed brush stops one Float32 step below the next cell’s lower edge, so boundary points are not counted by both brushes. With the default full `--slice 0 1`, brushing a cell makes its selected count equal its total. `--slice LOW HIGH` narrows the selection along the linked slice axis without changing the cell’s total. For a free rectangle, use `--brush LEFT BOTTOM RIGHT TOP` instead. These explicit normalized bounds and the slice use closed intervals.

Density adds 8,216 resident bytes. Selection and reselection each dispatch a direct reduction over capacity and clear the full density buffer. Brush updates dispatch a direct selected-only reduction and clear 4,096 bytes of selected counts. The existing histogram dispatch stays indirect. Focus redraws can reuse the current density without another reduction. The receipt lists actual reduction, draw, clear and inspection counters.

The density view and its redraws incur zero automatic readback or added settings uploads. Explicit cell inspection maps only 12 bytes for the guard and the two counts. It does not imply full histogram, bounds, or coordinate inspection. `--inspect` and PNG output remain independent opt-in operations. The default point view retains its existing allocation and receipt.

## Checked brush fraction companion

```sh
viz stream-review viz/examples/stream-lab.viz streamed_ridge \
  arrow/fixtures/normalized.arrows 2401 --brush-fraction --fraction-bin 27
```

`--brush-fraction` attaches the checked standard scatter to the resident raw linked histogram before the first selection. The scatter displays the selected fraction of each nonempty bin. Reselection updates the raw histogram and its source range, while brushing updates the selected counts and reuses the range. Focus redraws retain the latest fraction chart without running its projection again. The companion works alongside cumulative or equal-tail views because it consumes the raw counts.

The receipt's `workload.brush_fraction` identifies the checked connection. `brush_fraction.plan` accounts for the new packed rows, projected marks, guard domain, draw settings and color texture. The shared histogram and producer domain are already counted with the producer. `brush_fraction.activity` reports process-local rendered revisions, dispatches, draws and any additional submissions. The selection and brush queue-completion timings include the attached chart. `timings_ms.attach_brush_fraction` measures host attachment separately.

`--fraction-bin N` optionally inspects one zero-based bin after the final brush. It maps 24 bytes for the plotted count, guard and one projected Float32 mark. A valid empty selection reports guard code zero, a plotted count of zero and a null mark. A nonzero guard code also suppresses the mark. Without explicit inspection, the companion has zero automatic readback. The existing `--inspect` remains a separate full producer inspection. See [checked histogram charts](histogram-chart.md) for the planning query and port contract.

Combine `--brush-fraction` with `--compare-line row N` or `--compare-line column N` for a [mixed comparison](linked-density.md#compare-a-histogram-and-a-density-line). The optional `--fraction-bin` must fit both charts. `comparison_fraction` reports the line's own selector, activity and measured reading. Use the slot and phase labels in `passes` to attribute work to the histogram and line separately.
