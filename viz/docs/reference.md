# Reduced Wasm reference computation

For an explicit bounded inspection, `runtime.referenceSample(source, name, rows)` binds up to 4,096 caller-supplied rows through the original checked chart and returns its f64 result. The response identifies the checked definition, reference precision, row count and any linked axes or helpers. It reports `purpose: "reference_inspection"` and `device_plan_executed: false`. This operation needs no device and does not draw a plot. Studio’s live plots require WebGPU and display a clear error if the device is unavailable.

A reference result provides a numerical comparison for the supplied rows. Dense rendering uses its own f32 input, projection, buffering and presentation path. Sampling and precision can change distributions and boundary counts. A compiler proof establishes its stated guarantees over the declared domain. A reference sample checks its bounded inputs, while actual WebGPU rendering and transfer measurements require a device run.

Run `node viz/tests/reference.mjs` with `target/viz/viz.wasm` or set `VIZ_REFERENCE_WASM`. It checks the attractor, braid and spiral on 2,048 deterministic inputs each. Ridge and interference use 33 × 33 grids sampled across the original parameter extents. The test checks the returned definitions and linked helpers and verifies that ordinary preparation still enforces the device requirement.

## Historical browser measurements

An earlier Studio release exposed these reduced workloads in a Canvas 2D modal. In one CPU-only Chromium run on the arm64 Pi, row generation took 1.9–4.1 ms across the default recipes. Checked projection took 7.6–150.9 ms, and Canvas setup and draw readiness took 35.5–117.1 ms. For braid and spiral, scalar Wasm helper setup took 84.1 and 84.5 ms, initial bin construction took 12.5 and 8.8 ms, and a later histogram brush took 1.2 and 1.4 ms for selection and counting respectively. These single-run samples describe different reduced geometries in the retired browser path.
