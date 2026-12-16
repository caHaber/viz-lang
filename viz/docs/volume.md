# Scalar volumes

Open **Volume explorer** for a synthetic thermal plume, or **Shelf thermocline** for a separate synthetic grid. The standalone page opens the second dataset with `#strata`. Both examples run offline. The plume computes its Float32 grid locally in Wasm using the checked `std::geometry::thermal_plume` function. The [shelf grid](../examples/volume/strata.json) is a separately authored temperature field with synthetic layers, a warm lens and a cooler inlet.

Drag or use the arrow keys to orbit. Pinch or use the zoom controls to change the camera. Home restores its initial view. Choose an axis and index to inspect an orthogonal slice. **Clip the 3D view at this sample centre** hides the volume on the positive side of the selected centre. Tap the slice or use its arrow keys to inspect the original Float32 value and the physical position of its centre. The transfer function controls display only.

WebGPU is required to open the explorer. A missing or lost device produces an explicit error. The interactive slice is a companion inspection of the original scalar grid.

**Copy view link** saves the built-in grid identity, yaw, pitch, zoom, transfer settings, clip, slice and inspected voxel. A fresh view checks the grid and all control bounds before applying the link. The copy field supplies an adjacent HTML path when the page is opened offline. Local volumes have no shareable view link. The plan and receipt remain available separately.

## Explore a level surface

Open `#plume-surface` or `#strata-surface`, or choose **Level surface** on a displayed grid. Use the slider, enter a level in the grid's value units, or select **Slice midpoint** or **Selected sample**. The viewer rounds the level to Float32 and uses that exact value in both the contour and the mesh. The contour follows the original samples in the displayed plane. The mesh approximates the three-dimensional level set with one vertex per active cell. Close or disconnected sheets can merge in one cell, and the mesh can deviate from the contour. Both the grid boundary and clip plane stay open.

Orbit, adjust opacity or move a clip without uploading the grid or extracting another mesh. Changes to the Float32 level trigger a new extraction. **Count quads** requests the four-byte indirect vertex count, including geometry hidden by clipping. The viewer shows extraction and draw counts, retained logical storage and explicit readback. The GPU never sends the mesh to the CPU during interaction. The companion slice can trace a CPU-computed contour at the same level. See [browser resources](surface-render.md) and the [native replay](../../docs/volume-surface.md).

**Download native request** saves only the frame request. Keep the original grid alongside it. **Copy view link** and the Studio profile link preserve the surface level, selected voxel, axis and camera for both built-in studies.

```sh
viz volume-plan plume volume-request.json
viz volume plume volume-request.json target/plume.png
```

## Inspect a voxel column in Studio

From a built-in grid, choose an axis and inspect a voxel. **Open X/Y/Z profile in Studio** plots the original values along that axis through the selected voxel. The other two grid indices stay fixed. Positions are sample centres in metres. Plume values are in kelvin anomaly and shelf values in degrees Celsius. The checked profile uses the original Float32 values and does not apply a transfer function, interpolation or display exaggeration.

The chart highlights the original sample. Use **Column sample**, the plot’s arrow keys or mark inspection to choose another sample on the same column. **Locate sample in Volume** restores that voxel and the previous camera, clip and transfer settings. The link binds the built-in grid identity, and invalid or duplicate view parameters open the default checked profile. A plain Gallery profile opens a central column. Local volume files and private Studio edits keep their data in their own tabs and do not publish profile links.

## Measure an interval

Open [Shelf temperature](https://cahaber.github.io/viz-lang/viz-lang-Studio.html#shelf_profile) or [Through the plume](https://cahaber.github.io/viz-lang/viz-lang-Studio.html#plume_profile) in Studio. Choose **Measure interval** and move either endpoint with touch, a pointer or the arrow keys. The report gives the axis, fixed coordinates, sample count including both ends, physical distance between sample centres, original values and signed change. A one-sample interval has zero distance.

Follow **Locate sample in Volume**, change the inspection axis and open the new profile. The measurement stays on its original column. **Open measured axis** returns to that column with both endpoints. Browser history and the shareable view keep the same grid identity. Each endpoint must be an in-bounds voxel on the recorded column, with the end at or after the start. A changed grid, missing endpoint or invalid order discards the saved view. Local file data and private drafts do not enter public links.

## File profile

**Open volume JSON** accepts the `viz-volume@1` profile. A file declares its title, provenance and data kind, a local Cartesian frame with Z up, spatial and value units, grid dimensions, origin, spacing, sample-centre extent, and an embedded Base64 string containing little-endian Float32 samples. X varies fastest, then Y, then Z. The origin is the first sample centre. The last centre on each axis is origin plus spacing times dimension minus one.

The file reader rejects unknown fields and noncanonical Base64. The runtime checks the canonical metadata and decoded grid before opening a scene. Spatial units may be mm, cm, m or km. Each axis takes 2 through 128 samples with distinct centres and positive spacing. Samples must be finite and within ±10¹⁸. The grid shape, sample-centre extent and payload length must agree. The viewer performs no frame or unit conversion. To keep extreme accepted aspect ratios visible in the slice panel, the slice first fits the physical extents to the viewport, then displays at least two CSS pixels along each axis.

The named examples `/volume#plume` and `/volume#strata` use embedded, shareable datasets. Opening a local JSON uses `#local`. A fresh tab or reload keeps that route and asks for the original file. The page can revisit the file during the current session.

## Rendering and measurement

The compiler supplies the volume WGSL, grid and frame plans. Each WebGPU draw obtains its camera, physical box, transfer and clip uniforms from the checked frame. The renderer uploads the original Float32 values to an `r32float` 3D texture and renders into the checked `rgba8unorm` attachment. The density view uses nearest-texel samples and a step budget equal to the longest grid dimension, with a floor of 64 and an upper bound of 128. The density view caps its longest edge at 480 pixels when settled and 240 during motion. Surface rendering raises those budgets to 1,280 and 480 pixels, respectively. The settled mesh uses up to 1.5 samples per CSS pixel on each axis to smooth its edges. The viewer keeps at most one submitted draw in flight and retains only the latest pending state. It restores the exact settled raster when a drag ends or after 160 ms without continuous input. Inspecting the CPU slice with clipping disabled leaves the GPU frame alone and refreshes the inspected voxel in the receipt. The companion slice inspects the same original CPU samples alongside the WebGPU view.

Texture replacements stage and validate a new texture and bind group before publishing them. The previous resource retires after queued work completes. The counters record checked sample bytes, bytes ingested from the embedded shelf grid or selected file, the current upload, and cumulative WebGPU uniform writes, submissions and completions. The WebGPU timer measures wall time from frame encoding through queue completion. The separate CPU timer covers slice generation and Canvas draw submission. These measurements exclude presentation latency. Automatic GPU readback is zero.

Use **Download plan and receipt** to save the grid identity, checked view and plan, and observed CPU and GPU costs. The JSON contains no raw samples. The receipt reports interactive and settled raster sizes and session submission counts separately. Its `request` object includes the checked viewport, camera and transfer settings, inspected voxel, and expected frame identity. Reproduce the plan with the same grid in the native CLI.

```sh
jq .request volume-receipt.json > request.json
viz volume-plan plume request.json
```

For the shelf sample, use `viz/examples/volume/strata.json` in place of `plume`. For an imported grid, use the original JSON file.

## Verification

Run the browser build and `node viz/tests/volume.mjs` with a WebGPU adapter. The regression checks the generated plume against independent scalar Wasm sampling, the authored shelf's axis order and known voxels, extreme Float32 and aspect-ratio inputs, clipping, queue traffic, staged upload failure and recovery, downloads, and mobile WebGPU and the separate device-unavailable error. For deterministic WebGPU captures, wait for `#volumeStage[data-backend="webgpu"][data-ready="true"]`. The flag follows completion of the latest requested draw. Run `node viz/tests/surface-render.mjs` and `node viz/tests/surface-study.mjs` for surface reuse, counts and links. `node viz/tests/volume-parity.mjs` compares eight color buffers from the native and browser adapters. Run `node viz/tests/study-replay.mjs` for desktop and mobile URL round trips, corruption checks and local-file isolation.

## Browser timing

Run [bench/volume.mjs](../../bench/volume.mjs) against the current browser bundle. It uses an explicit WebGPU adapter, four warmups and 21 samples per field by default. Each grid opens in a fresh document. A pointer drag changes the camera and clip together, and the sample ends at queue completion. `VIZ_VOLUME_SAMPLES` accepts 15–31 samples and `VIZ_VOLUME_ORDER=strata,plume` reverses the grid order.

To compare with a pre-change fixed-size bundle, set `VIZ_VOLUME_FIXED_URL` to that standalone HTML document. Set `VIZ_VOLUME_FIXED_FIRST=1` to start with the fixed lane. When comparing archived documents, point `VIZ_VOLUME_WASM` at their shared compiler binary. The script verifies identical checked requests and byte-identical compositor PNGs at the settled resolution. Host encoding runs from the uniform write to submit returning. Queue wait ends at the completion promise. The separate part of the action before submission includes browser scheduling, checked frame preparation and the companion CPU slice.

A 15-sample run on Linux arm64 with a Cortex-A76, Chrome 160.0.8195.19 and SwiftShader compared live motion at 480 × 314 and 240 × 157. Each lane wrote 960 B of uniforms over 15 motion submissions per field. It performed zero texture uploads and zero buffer maps. Releasing the progressive drag submitted one settled draw at 480 × 314, with the same pixels as the fixed lane.

| Grid | Fixed queue wait p50 / p95 | Progressive queue wait p50 / p95 | Fixed → progressive action-to-completion p50 |
| --- | ---: | ---: | ---: |
| Thermal plume | 273.3 / 352.9 ms | 88.2 / 124.8 ms | 287.9 → 107.2 ms |
| Shelf thermocline | 119.0 / 215.6 ms | 74.2 / 102.4 ms | 163.0 → 88.9 ms |

A reverse-order run pinned both bundles to the same Wasm and again matched final pixels. Its median queue wait fell from 273.3 to 141.7 ms for the plume and from 157.2 to 111.2 ms for the shelf. These are software-adapter wall-clock observations. The renderer and browser may contend with other active work on the host.

The Node scalar check used the same Wasm and confirmed byte-identical plume grids. Plume recipe setup took 30.90 / 38.57 ms p50 / p95, including checked grid identity and the returned sample array. The earlier JavaScript loop around a precompiled scalar Wasm function took 32.61 / 38.21 ms. Compiling that scalar function took 49.03 ms in one separate observation. The shelf JSON and Base64 decode took 1.83 / 2.18 ms, followed by 0.63 / 0.72 ms for its checked grid and returned samples. The measured first upload took 3.2 ms for the plume and 3.0 ms for the shelf in this fresh-document run. Those are single wall-clock observations.

## Trace a scalar level

Turn on **Contour line** to trace one value on the current orthogonal slice. Enter a level in the grid’s scalar units, choose the midpoint of the slice’s range, or use the selected sample’s value. An empty result means the level has no crossing on this slice. Rotate the normal axis to inspect another plane through the same voxel. Moving the normal-axis slider keeps the other two coordinates fixed.

The checked contour input is a Float32 plane with horizontal samples consecutive and vertical samples increasing bottom to top. Segment endpoints use the declared spatial units and sample-centre origin. Wasm computes the contour on the CPU and the slice shows it alongside the WebGPU panel. The outline overlays the slice independently of transfer opacity or threshold.

The page reuses the contour when the selected voxel moves within the slice or the transfer changes. The receipt reports extraction time, segment count and checked identity, without exporting the sample array or creating a GPU readback. Shared links for the bundled grids preserve an enabled contour level, including when following a Studio profile. Local files and their contour settings remain in the tab.

For a warmed browser check, open each bundled grid with WebGPU and keep the default Z slice. Turn on contours and record the midpoint input. Alternate edits at midpoint +0.1 and midpoint −0.1 in the displayed scalar units, wait for each result, and read `vizVolume.receipt().observed.contours.checked_ms` in the browser console. Discard the first two edits and keep the next 15. The stopwatch covers the checked call and its returned segments. It excludes plane packing, Canvas paint, and any WebGPU work.

A historical Chromium run using the retired Canvas path on a four-core Cortex-A76 used a 1,440 × 900 desktop viewport for the plume and a 390 × 844 touch viewport for the shelf. The plume's 14,336-byte plane took 1.0 ms at the median and 1.1 ms at the nearest-rank 95th percentile. The shelf's 1,120-byte plane took 0.4 ms and 0.6 ms. These are browser wall-clock samples at the tested levels, with timer quantization. Segment count and runtime can change with the level and slice.

## Replay the checked contour in the CLI

With the contour enabled, expand **Replay in the CLI** to see the normal axis, zero-based slice index, sample-centre coordinate, and exact level. **Download contour request** saves the current axis and index, the level in its declared units, and the checked grid identity. A checked empty contour can be replayed too. When Web Crypto is available, the request also carries the expected native contour identity.

```sh
viz volume-contours plume volume-contours-request.json > contour.json
```

Use `strata` for the bundled shelf grid. For a private grid, substitute your original JSON file for `plume`. The downloaded request contains the grid fingerprint and numeric selection. It omits the file name, provenance, samples, and segments.

The **Download plan and receipt** action keeps its original ray-march request under `.request`. The separate `.contour` object records the checked CPU plane identity, physical units, and its native request. To replay a contour from a combined receipt, save `.contour.request` as `volume-contours-request.json`. In `contour.json`, compare the native `.plane.identity` with the browser receipt’s `.contour.plane_identity`. The command produces segments from the original grid on the CPU.
