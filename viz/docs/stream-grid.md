# Follow a source row in Stream Lab

The **Source grid** shows 2,401 projected samples in their original order. Ordinal 0 is the top-left cell. Ordinal 49 starts the second row. These are zero-based projection ordinals after the checked missing policy. A slot is the sample’s zero-based position in the current compacted buffer and may change after filtering.

Paper cells failed the current elevation range or map footprint. Blue cells are retained outside the brush. Orange cells are within the brush, including all retained cells when the brush is clear. The grid follows the same brush and filter as the orbit, projection, and histogram. The cell layout encodes input order. Inspected coordinates give east and north in kilometres and elevation in metres.

Hover, move the crosshair with the arrow keys, or enter an ordinal directly. A ring identifies a retained row at its projected position in the orbit and the map, and at its bin on the histogram. The orbit ring follows the camera. Moving a filter past that row hides every ring until the row returns. Press Escape on the grid to clear the highlight.

Click or tap a cell, press Enter, or choose **Inspect row** to request its current slot and coordinates. A filtered row reads a four-byte inverse index and has no slot or point. A retained row reads the same four-byte word and then a 16-byte packed point. Moving the cursor and changing the filter or brush keep the data on the GPU. If the cursor or range changes during a read, the old result is discarded. The CPU reference continues to apply the elevation range and footprint.

The residency receipt separates grid draws, the initial 16-byte settings upload, the current focus ordinal, focus draws and four-byte focus updates. Moving several cells in one animation frame sends only the final change. Moving back to the last submitted ordinal before the next frame costs no upload. A focus draw includes the three marker instances even if the device suppresses an excluded row. Its storage totals include the two four-byte indices per projected sample and the 16-byte settings buffer. The browser owns the 49 × 49 RGBA8 target, whose 9,604 logical color bytes appear under presentation. That figure describes pixel storage and excludes driver allocation overhead. The grid shares the main frame’s command submission and reuses its last image for camera-only motion. Explicit row reads count in the same inspection traffic as count and marker reads.

## Replay row 101

Open `/stream?study=source-row` on the local server, or append `?study=source-row` to the standalone Stream page. The preset starts with the full rectangular footprint and a 0.35–1.10 m elevation range. The grid targets ordinal 101 in row 2, column 3, counting from zero. The point is east −2.625 km, north −2.750 km, at about 0.546 m. **Raise minimum to 0.60 m** keeps the cursor at that ordinal and excludes the underlying sample. **Restore full range** reveals the same sample again. Both controls restore the full rectangular footprint, so the replay works after changing any of the range and footprint controls.

Opening this preset and using either range control causes zero automatic readback. In the WebGPU view, **Inspect row** requests 20 bytes when the point is retained and 4 bytes when it is filtered out.

### Replay without WebGPU

Use the same replay link in a browser without WebGPU, or append `&renderer=canvas` to force the CPU reference. The ordinary CPU ridge view also links to this lookup. The 49 × 49 CPU grid uses the page’s original bounded Arrow fixture. The checked CPU chart leaves a null slot at each filtered ordinal, so the grid never renumbers cells. Both the rectangular range and snapped ellipse use the same checked predicate as the CPU orbit.

Paper cells are filtered out and blue cells are retained. Touch a cell, use the arrow keys and Enter, or type a zero-based ordinal. The lookup shows the original coordinates even when the current range excludes the row. A retained selection is highlighted in the orbit. The CPU report records the ordinal, coordinates, membership and zero readback bytes. GPU slots, linked brushing and device inspection remain features of the WebGPU view. The standalone CPU replay works without any network requests.

The native replay uses the same source and Arrow artifact. Run these commands from the repository root with a compatible native GPU.

```sh
viz stream-review viz/examples/stream-lab.viz streamed_ridge arrow/fixtures/normalized.arrows 2401 \
  --box -3 -3 0.35 3 3 1.10 --source-grid 49 --source-row 101
viz stream-review viz/examples/stream-lab.viz streamed_ridge arrow/fixtures/normalized.arrows 2401 \
  --box -3 -3 0.60 3 3 1.10 --source-grid 49 --source-row 101
```

The native `--source-row` receipt reports a retained slot of 101 and then `null`. Each command asks for only the four-byte inverse index. Add `--grid-png target/source-grid.png` to a separate run for a 49 × 49 image export with 9,604 logical RGBA bytes, excluding staging row padding.

To see the same marker in a native export, replace `--source-row 101` with `--focus-row 101 --png target/ridge-focused.png`. Use a fresh output path for each run. Focus uploads four bytes to the existing settings buffer and redraws the linked panels without reading the inverse index into the host. The focus receipt and queue timing are separate from the explicit PNG export. Add `--source-row 101` back to also check the slot explicitly.

## Cross a source cell in Studio

Select an ordinal on the bundled grid and follow its East or North [ridge profile](../../docs/ridge-profile.md). The 49 samples come from the original Arrow lattice, so moving either filter leaves the source location well defined. Switch profiles to keep the same cell or pick another point and follow it back to Stream Lab. The CPU and WebGPU paths check the Arrow bytes before offering these links. An edited chart, changed metadata or incompatible grid cannot stand in for this public study.

The [selected fraction](histogram-chart.md) view answers a different question. It shows the current brush and slice as a share of the population in each live elevation bin. Only an explicit inspection maps the result.
