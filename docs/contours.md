# Checked CPU contours

`viz_runtime::contour::contours(&spec, &values)` extracts isoline segments from a rectangular Float32 slice. Samples are X-fastest, ordered along positive X and then positive Y. The origin is the centre of sample `[0, 0]`. Segments are expressed in the physical coordinates of those sample centres. The function returns independent segments in row-major cell order.

```json
{
  "dimensions": [2, 2],
  "origin": [-3.0, 4.0],
  "spacing": [0.25, 0.50],
  "spatial_units": "m",
  "value_units": "K anomaly",
  "level": 0.5
}
```

The dimensions range from 2 to 128 on each axis, spacing from 10⁻⁹ through 10⁹ in the stated units, and origin coordinates within ±10¹². Spatial units are mm, cm, m or km. The value units label must be nonempty and at most 32 UTF-16 units. The grid requires one finite Float32 value per sample, with magnitude at most 10¹⁸. Adjacent sample centres must be distinct in f64. A finite level outside the sample range yields no segments. The maximum output has two segments per cell, or 32,258 segments at the largest dimensions.

The compiler checks and generates the Rust and Wasm implementations of [`std::geometry::isoline_fraction`](../compiler/std/geometry.viz) and `std::geometry::isoline_determinant`. Marching squares uses the level as the closed lower bound of the high side. A cell whose four vertices lie on the same side has no crossings. Each shared edge interpolates in increasing grid order, so both neighbouring cells compute the same endpoints. Vertices exactly on the level use their sample coordinates.

In an alternating cell, label its corners A, B, C and D counterclockwise from the lower left. The asymptotic decider computes `(A − level)(C − level) − (B − level)(D − level)` in f64. A nonnegative result connects the bottom crossing to the right crossing and the top crossing to the left. A negative result connects bottom to left and right to top. At an exact zero determinant, the fixed first pairing resolves the saddle deterministically. Coincident endpoints and duplicate segments are removed after mapping to physical coordinates. This includes an isolated level vertex and ridges along shared edges. A constant level plateau produces no interior segments.

The `viz-contours@1` result includes `segments` as `[x0, y0, x1, y1]` rows and retains the dimensions, physical origin, spacing, units and level. It identifies the exact little-endian sample words by SHA-256 and binds the request to the compiler, checked helper IDs and extraction implementation. The statistics include scanned and ambiguous cells, exact saddle ties, emitted segments and dropped degeneracies. Extraction uses its supplied CPU slice with zero automatic device readback.

The native tests cover an analytic plane with bit-identical shared-edge coordinates, counterexamples for deciding saddles by averaging, exact ties, constant/equality cases, the largest checkerboard, physical metadata validation and guarded input identity.

```sh
cargo test --locked -p viz-runtime --test contour
```

## Reproduce a volume slice

```sh
echo '{"axis":2,"index":51,"level":2.25}' | target/debug/viz volume-contours plume -
echo '{"axis":0,"index":8,"level":12.0}' | target/debug/viz volume-contours strata -
node viz/tests/contour.mjs target/debug/viz
```

`volume-contours` accepts `plume`, `strata` or a [volume JSON file](../viz/docs/volume.md). Its request is a JSON file, or `-` for stdin. Axis 0 holds X fixed and returns Y–Z segments. Axis 1 holds Y fixed and returns X–Z. Axis 2 holds Z fixed and returns X–Y. Indices start at zero. The command reports the normal coordinate of the plane, both varying axes, the grid identity and a nested contour result under `plane`. Supply `expected_grid` and `expected_identity` from the top-level `grid` and `identity` fields to guard replay, including the slice index and level. A changed request produces `E_STALE`.

The Wasm host can also evaluate a plane without a volume. This example finds a vertical crossing between two columns at X = −2.875 m.

```js
const result = await runtime.contours({
  dimensions: [2, 2], origin: [-3, 4], spacing: [0.25, 0.5],
  spatial_units: "m", value_units: "K anomaly", level: 0.5
}, Float32Array.of(0, 1, 0, 1))
console.log(result.segments)
```

The comparison checks six slices against the sample values and coordinates from the source grids. For the central X, Y and Z slices, respectively, a level halfway between each slice's minimum and maximum yielded 202, 130 and 70 segments on the plume and 17, 23 and 17 on the shelf. The native plane results matched Wasm exactly on these inputs. The host sends one slice of the original scalar grid to Wasm. No device texture is sampled back to the CPU. [Volume explorer](../viz/docs/volume.md#trace-a-scalar-level) can take the chosen voxel to the corresponding one-dimensional profile.

## Measuring the generated helpers

Run the paired native benchmark on an idle machine. It uses identical checked 128×128 inputs for the generated and handwritten arithmetic. The affine input has a sparse contour. The second field repeats an asymmetric bilinear saddle, exercising the determinant and segment assembly in every cell. The benchmark first checks bit-exact segment order and coordinates, identical counts and source digest, and distinct implementation identities.

```sh
CARGO_BUILD_JOBS=1 CARGO_PROFILE_TEST_DEBUG=0 cargo test --locked --release \
  -p viz-runtime --lib contour_paired_timings -- --include-ignored --nocapture
```

Both implementations are statically dispatched through the same extractor. Three warm-up pairs precede 31 measured pairs per field, with alternating order. Reported wall-clock times cover domain validation, coordinate construction, input hashing, scanning, segment deduplication, receipt assembly and the allocation of the returned JSON value. They exclude sample generation, fixture validation outside the timer, JSON text encoding, I/O, the Wasm boundary and dropping the returned receipt. The paired median subtracts handwritten time from generated time within each pair. The handwritten implementation is test-only.

`cargo test --locked -p viz-runtime --test contour_dependencies` checks the two helper closures used by the generator against independently edited bodies in memory. Each edit changes its helper's checked identity while preserving the other helper and unrelated geometry identities.

The extractor keeps the output spans of the previous row and the previous cell. A nonzero segment in two closed cells must be on a shared edge. A rounded corner can also coincide with an earlier crossing in the same cell. Looking only at those cells bounds duplicate checks to a constant number of segments per emission. Debug unit tests also compare each decision with a global ordered set over all 2,916 two-cell arrangements with values −1, 0 and 1, both orientations and both ordinary and adjacent-f64 sample centres.

A release run on a Raspberry Pi 5 pinned to CPU 2 started and ended at 76.55°C, with no active throttling reported at either boundary. Both planes used 16,384 f32 samples.

| Plane | Segments | Ambiguous cells | Generated p50 / p95 | Handwritten p50 / p95 | Paired median difference |
| --- | ---: | ---: | ---: | ---: | ---: |
| Affine | 158 | 0 | 0.451 / 0.653 ms | 0.446 / 0.515 ms | +0.004 ms |
| Saddles | 32,258 | 16,129 | 6.288 / 9.434 ms | 5.760 / 8.033 ms | +0.527 ms |

Earlier on the same device, global deduplication with an ordered set measured 11.784 / 13.342 ms for the generated saddle case and 0.439 / 0.452 ms for the generated affine case. The dense field benefited from the change. Sparse results showed more variation. These were separate runs, each alternating the generated and handwritten helpers through the same extractor. The generated functions check their input and output contracts. The control accepts the same admitted samples without repeating the generated checks.

## Measuring the browser return boundary

Run the Chromium driver against a matching bundled engine and compiler. Use the usual `VIZ_CHROME_PATH`, `VIZ_CHROME_ARGS` and `VIZ_CHROME_HEADFUL` launcher settings if needed.

```sh
node bench/contour.mjs target/viz/viz.wasm target/viz/engine.js
```

One Chromium page instantiates the same compiled Wasm artifact twice with separate linear memories. It feeds both runtimes the exact native benchmark fields and checks the little-endian f32 input digest, receipt metadata, and every f64 segment word before timing. One runtime uses the default packed return and the other requests JSON. Untimed probes check the actual Wasm export, operation, response metadata length and record count. The report includes the engine and Wasm hashes, transfer payloads across the JS/Wasm boundary, and the high-water linear-memory extent available through each Wasm instance. Linear memory includes all allocation space available to that instance and excludes Javascript heap and browser RSS.

Each field gets three warm-up pairs and 31 timed pairs, alternating which return format goes first. Measurements start immediately before `runtime.contours(spec, values)` and end when its returned promise resolves. They include input snapshot and IPC, validation and extraction, return encoding, decoding, and reconstruction of the public segments array. They exclude browser startup, Wasm compilation and instantiation, fixture generation, transport probes, digesting, and UI rendering. This is a CPU/Wasm boundary benchmark with no GPU transfers. Raw samples and available Linux thermal readings accompany the p50 and p95.

One Raspberry Pi 5 run used headless Chromium 160.0.8195.19 with `--disable-gpu`, Node 26.13.1 and Wasm SHA-256 `9cdc414b10399344874d62a93d92851219c963f847e2c8d42a15687b6fd36bf2`. CPU temperature was 79.85°C at both boundaries, with no active throttling reported. The table records the full return payload, including packed metadata and records.

| Plane | Packed p50 / p95 | JSON p50 / p95 | Packed return | JSON return |
| --- | ---: | ---: | ---: | ---: |
| Affine | 1.5 / 1.9 ms | 1.8 / 2.1 ms | 6,167 B | 7,764 B |
| Saddles | 6.1 / 8.9 ms | 38.2 / 42.3 ms | 1,033,369 B | 1,131,138 B |

The paired median difference (packed minus JSON) was −0.2 ms for the affine plane and −32.2 ms for the saddle plane. Both lanes reached 1,507,328 bytes of Wasm linear memory on the affine plane. On the saddle plane, packed reached 3,670,016 bytes and JSON reached 8,847,360 bytes. The dense case exercises 32,258 returned segments and stresses JSON construction and parsing. These measurements cover one warm browser session, with extraction and return conversion included. The browser clock reported durations at 0.1 ms granularity on this run.
