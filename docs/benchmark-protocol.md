# Matched browser scatter benchmark

The comparison runs one mark-only scatter in viz-lang and Vega 6.3.1 with the same input order, coordinates, palette, viewport and pixel ratio. Viz draws through WebGPU and Vega draws through Canvas 2D. The result measures these two complete rendering paths for the specified workload.

## Reproduce

From the repository root, install the existing browser test tooling and the isolated benchmark dependencies. The comparison launches Chrome with the same browser environment variables as the browser tests.

```sh
npm --prefix viz ci
npm --prefix bench/browser ci --ignore-scripts
node viz/build.mjs
node bench/browser/compare.mjs
```

Set `VIZ_CHROME_PATH` when selecting a local Chromium executable. The Viz lane requires a WebGPU adapter. Set `VIZ_ALLOW_SOFTWARE_GPU=1` to opt into a software adapter. The report records the selected adapter and whether it is software. The runner loads the verified local bundle in `target/viz` and writes raw samples and parity results to `target/bench/browser-comparison.json`. Use `--bundle=PATH` to select a different prepared bundle, `--out=target/bench/NAME.json` to retain another report, and `--rounds=N`, `--samples=N`, `--warmup=N` and `--rows=N` to change the workload. The default is 12,000 rows, four browser launches per system, four warm-up draws per interaction and 24 measured draws per interaction in each launch. For a shorter run at the same row count, use `--rounds=2 --samples=6 --warmup=2`.

## Workload and parity

A seeded generator supplies a single hashed little-endian f32 fixture. Both paths use the same fixture. Coordinates span [0,1] on both axes. Each point has a 2.25 CSS-pixel radius on a 900 × 550 canvas with DPR 1. Axes, labels and guides are omitted. Viz uses checked Wasm chart preparation and layout, then uploads the mark geometry to WebGPU. The report records its chart definition and checker identities. Its layout constructs guide geometry, which the harness drops before drawing. Vega uses linear scales, a symbol mark and signal-driven fill in a guide-free specification. The benchmark serves locally pinned assets into a fresh Chrome process for each system, alternating order by round. [Vega symbol marks](https://vega.github.io/vega/docs/marks/symbol/)

The warm sequence changes all point fills to force a visible redraw, then alternates two closed X intervals to recolor brushed marks. Both interactions retain the same point coordinates and radii. Viz recolor changes a palette uniform and reuses mark buffers. Brush classification runs on the host and refreshes the mark buffer with updated colors. Every projected coordinate, radius and final fill is checked against a numeric reference. Compositor screenshots verify visible marks in the initial, recolored and brushed frames. In both directions, at least 99.5% of foreground pixels must lie within one CSS pixel along each axis of the other footprint, and total RGB distance from the paper color must agree within 10%. The report includes the raw foreground overlap and RGB pixel error. The raster checks allow differences in antialiasing while the point-level check enforces the shared geometry.

## Timing and resources

- **Initialization** covers system code loading and initialization. Viz includes Wasm instantiation. Fixture fetching and decoding occur before this sample.
- **First renderer completion** includes row representation conversion, chart preparation, layout and rendering. Viz includes WebGPU device and pipeline setup and waits for queue completion. Vega resolves `runAsync()` after its dataflow processing and rendering. [Vega View API](https://vega.github.io/vega/docs/api/view/)
- **Frame ready** includes renderer completion and two animation-frame callbacks to allow browser painting. A separate host-clock first screenshot interval measures capture of actual compositor pixels and includes automation, fixture loading and screenshot overhead. Physical display scanout timing is unavailable.
- **Warm redraw and brush** each record the renderer and frame-ready intervals. Brush timing starts from a supplied selection value and excludes pointer handling and hit-testing. The recorded p50 and p95 are nearest-rank sample quantiles. Viz waits for submitted GPU work to complete and Vega waits for its View to render. Cold quantiles use one sample per process and become coarse at small round counts.
- **Resources** include a V8 heap snapshot, Viz Wasm memory capacity, and on Linux the sum of current RSS for observable Chromium processes after the final frame and parity checks. Shared pages may appear in more than one process’s RSS. GPU memory is unavailable. Browser and operating-system caches may remain warm across process launches.

Keep renderer, fixture hash, page geometry, browser build, browser flags and host fixed when repeating the comparison. The report describes this workload at these dimensions and counts. The timed workload is a materialized scatter with host layout and classification. GPU projection, streaming and linked charts are outside its scope.

## Historical Canvas 2D run

The earlier `matched-canvas-scatter@1` protocol used Canvas 2D in both lanes. The current `webgpu-canvas-scatter@1` protocol has a different render and completion boundary. Compare reports within the same protocol.

A 12,000-row run on Linux arm64 with headless Chromium 160.0.8195.19 used four independent launches per system and 96 measured samples per warm phase. All 12,000 mark positions, radii and fills matched the reference, with 3,003 marks in the final brush. Initial and recolored compositor screenshots were pixel-identical. The brushed screenshots had foreground IoU 0.99995, with every foreground pixel within the one-pixel tolerance.

| Frame-ready interval | Viz p50 / p95 | Vega p50 / p95 |
| --- | ---: | ---: |
| Initial frame, 4 samples per system | 1,118 / 1,717 ms | 648 / 917 ms |
| Warm recolor, 96 samples per system | 83.5 / 117.0 ms | 169.0 / 233.2 ms |
| Warm brush, 96 samples per system | 96.2 / 133.9 ms | 136.3 / 213.5 ms |

Viz Wasm linear memory was 15,663,104 bytes. Summed Chromium RSS snapshots ranged from 914 to 917 MB on Viz runs and 866 to 870 MB on Vega runs, including shared pages. The full report records renderer-complete timings separately from frame-ready timings.
