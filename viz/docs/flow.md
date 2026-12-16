# Flow explorer

Open `/flow` for the oscillating double gyre or `/flow#cell` for the steady circulation cell. The build also produces `target/viz/viz-lang-Flow.html`, a standalone document with its compiler and synthetic field definitions embedded.

The scene opens paused at 1.5 s with a deterministic distribution of released particles. Play or step forward, change the release time, or click or tap the plot to release a cluster. The plot’s arrow keys move the release marker, Enter releases, and Space plays or pauses. The same actions work through the labelled buttons and X/Y fields. The seed slider highlights one path and reports the seed, current position and instantaneous speed using checked scalar Wasm. A new release starts a fresh 30 s simulation window. Each trail retains up to 72 samples.

Both fields use a synthetic local Cartesian plane, X to the right and Y up. The domain is [0, 2] × [0, 1] m, time is in seconds, and velocity is in m/s. The gyre uses a polynomial periodic wave, with a 10 s period and lateral excursion parameter 0.25. The independent steady field comes from the polynomial streamfunction 0.45 x(2−x)y(1−y). These fields model circulation without using observations or claiming to reproduce a measured flow.

## Replay a paused release

Pause playback and use **Copy replay link** to preserve the checked field and seed identities, release time, release point or default distribution, step count and inspected seed. The replay opens paused after validating the field, seed digest and input bounds. It carries no measurements. The link can reopen in the browser without WebGPU, including a selected seed outside the 96 background Canvas trails. That seed’s overlay still follows checked f64 Wasm. Offline copies provide a relative path for adjacent standalone files.

**Download replay JSON** includes the small replay state, the selected f64 trajectory’s recent samples, workload parameters and browser transfer counters. The checked seed recipe uses the first 1,152 seeds of the deterministic Halton distribution or a cluster centred on the release point. Canvas draws the first 96 of this shared input. The native request object sketches the corresponding flow workload at 640 × 320, independent of the browser raster. It includes the expected packed f32 seed hash. A release at step zero has no native request because the CLI study requires at least one step. The browser and CLI may batch f32 simulation clocks differently. The seed identity and nominal clock permit input comparison, while the f64 inspector and device pixels require their own evidence.

## Open the checked speed profile in Studio

Pause a release, pick a seed and choose **Plot seed speed in Studio**. The checked f64 profile records the instantaneous velocity magnitude at each retained tick of that seed’s midpoint RK2 trajectory. Elapsed time starts at zero relative to the release, with samples every 0.025 s. Studio’s default **Particle speed** example uses seed 37 of the 1,152 Halton points in the oscillating gyre, with 400 steps.

The elapsed-step slider in Studio shows that sample’s local X and Y position in metres and its speed in m/s. Choose **Replay paused in Flow** to reopen at the selected tick with the same field, phase, seed, and release recipe. A position and speed announcement also follows a step, pause or seed selection in Flow. Continuous playback does not announce every frame.

The forward link carries a synthetic recipe with the checked field, seed fingerprint and profile identity. Studio validates these against the local implementation. A stale link falls back to the default example, and an existing private draft stays local. Neither link sends an edited source, private input table or device particle buffer. The chart and backlink work through adjacent standalone Flow and Studio files.

## Execution paths

The browser supplies `viz/examples/flow.viz` and two component names to `runtime.flowField`. The checked component kernels take `x, y, t` as f64 parameters and return f64 velocities. The compiler’s WebGPU plan lowers the components and a bounded midpoint RK2 step to f32. It exposes `flow_velocity(p, t)` as `(u, v, valid)` and `flow_step(p, t, dt)` as `(next_x, next_y, midpoint_speed, valid)`. The view uses fixed 25 ms steps. The checked `std::flow::flow_advance_axis` helper clamps the midpoint and final coordinate to the plane. The compiler lowers it into the device program and generates the Rust implementation used by native profiles and the browser's f64 batches. Field metadata identifies the helper and includes distinct velocity, integration and eligible-device dependency keys. The device guard hides invalid particles.

## Shared transport

The compiler supplies the checked flow field and a versioned WebGPU transport recipe. Native wgpu and the browser execute the same compute entry point and use one frame-major XYZW history ring plus a four-byte device guard counter. The browser schedules its WebGPU commands directly. Each invocation keeps its particle in registers within a batch and writes every intermediate step to its own ring lane. When a valid particle fails, the GPU increments the counter once and retains the invalid flag. A release overwrites the first slot and clears the counter. The visible history starts at the new release, so older slots cannot appear even before the ring fills.

The compiler assembles each start from the release epoch and absolute tick in f64, narrows both start and step to f32, and checks that the f32 start, midpoint and end remain distinct. Adjacent samples must remain distinct in the supported device precision. The GPU receives explicit clock pairs so the batch partition does not change their values. Each batch can contain up to 64 steps with a separate ceiling of 1,048,576 particle-steps. Smaller device buffer limits can prevent admission, in which case the browser uses its Canvas 2D reference. Intermediate browser submissions are queued without waiting for individual steps. A redraw with no advance uses the current ring and sends no clock words.

WebGPU seeds 1,152 particles with 18,432 B per release including speed and validity lanes. The browser retains 1,327,108 B for the 72-slot ring and guard counter, with an additional 32 B frame uniform and 512 B clock allocation. Each batch writes its 32 B frame and 8 B per clock pair. A draw without advancement writes 32 B. Both hosts record device draws using those history lanes. The browser keeps its letterboxed presentation, trail shading and point heads. The overlay draws the axes and the selected seed’s checked f64 path. Ordinary rendering requires no device readback. Explicit inspection can retrieve one historical particle for 16 B or the guard count for 4 B. On Canvas 2D the scene advances 96 displayed particles in f64 batches. The CPU call returns step-major coordinate and midpoint-speed triples. The trail uses midpoint speed, and the selected reading evaluates instantaneous velocity at the recorded position and tick. Native `viz flow*` labels its selected device comparison as an independent f64 midpoint oracle with checked velocity components.

## Verification

Run `node viz/tests/study-replay.mjs` against the built browser pages for checked links, mobile Canvas and offline paths. Set `VIZ_STUDY_GPU=1` to exercise desktop WebGPU, and `VIZ_STUDY_CLI` to a CLI built from the same checker for native request comparison.

`viz/tests/flow-advance.mjs` checks generated f64 batches, partition parity, stale requests and the effect of an independently guarded helper edit on the integration and device groups. The velocity group retains its identity. An unsupported helper is refused during checked lowering. `viz/tests/flow.mjs` evaluates the scalar kernels and the independent JS midpoint oracle against the independent f64 points in `viz/examples/flow/reference.json`. The browser test compares an explicitly inspected f32 endpoint and midpoint speed from each device field against the checked f64 replay after 60 steps. The test allows an absolute error of 0.0002 m per coordinate and 0.0002 m/s for midpoint speed. It instruments buffer mapping to verify zero automatic maps during regular rendering, keyboard seeding, playback, field switching and reference inspection. The two explicit test inspections each map 16 B. A 390 px touch viewport exercises the Canvas fallback with WebGPU disabled, including a direct `#cell` load, touch release, release-time adjustment and stepping. Offline tests verify that the standalone page makes zero HTTP requests.

Use `node bench/flow-coordinate.mjs target/viz/viz.wasm 18` for a paired CPU comparison of the previous scalar-call loop and the checked batched execution. The script reports p50 and p95, verifies positions and midpoint speeds, and measures neither painting nor GPU work. Native test targets `viz-lang-compiler:flow` and `viz-runtime:flow_profile` exercise guarded edits and long reference trajectories. The optional `viz-gpu:flow` cases check authored coordinate changes, wall endpoints and suppression of invalid results on device.

The two-slot cross-host check compares every retained XYZW word for three seeds after 119 steps. It also tests that an already-used browser ring can reset and reach the same endpoint with a different batch partition. The test performs its explicit maps after advancing. The same-device partition comparison is bit-exact. Cross-adapter f32 arithmetic can introduce small numerical differences, so the cross-host check compares XY and speed numerically and checks validity exactly. In the measured three-seed run, all 24 retained words matched between V3D Vulkan and Chromium SwiftShader.

From the repository root, run the native fixture and pass its log record to the browser test. Source the local adapter environment and use a display or Xvfb for headed Chromium.

```sh
cargo test --locked -p viz-gpu --test flow -- --include-ignored --nocapture \
  |& tee target/flow-native-test.log
sed -n 's/^.*FLOW_RING_JSON=//p' target/flow-native-test.log > target/flow-native-ring.json
VIZ_FLOW_NATIVE_RING=target/flow-native-ring.json node viz/tests/flow.mjs
```

## Transport measurements

The isolated transport experiment used 1,152 identical grid seeds, 96 steps at 0.025 s and a 72-slot ring per field. Each sample excluded initialization, draw and inspection and included command construction, writes, dispatch submission and final queue completion. The legacy native transport advanced one step per submission, the legacy browser transport synthesized clocks in batches of eight, and the shared transport used explicit clocks with batches of eight or 64. The legacy browser path changed some gyre ring words due to f32 clock synthesis. At 0.03125 s, a dyadic interval, all three were bit-exact on each adapter. At 0.025 s, the shared transport was bit-exact against the original native transport on each adapter. The legacy browser changed up to 20,839 gyre ring words on SwiftShader, with a maximum absolute difference of 5.96 × 10⁻⁷ in one component.

| V3D Vulkan, 16 samples/mode | Legacy native 1 | Legacy browser 8 | Shared 8 | Shared 64 |
| --- | ---: | ---: | ---: | ---: |
| Gyre p50 / p95 (ms) | 21.02 / 29.25 | 15.01 / 15.15 | 14.82 / 15.00 | 13.89 / 15.87 |
| Cell p50 / p95 (ms) | 20.56 / 22.04 | 4.48 / 5.15 | 4.33 / 4.52 | 3.66 / 3.76 |
| Chromium SwiftShader, six samples/mode | | | | |
| Gyre p50 / max (ms) | 23.20 / 26.30 | 15.70 / 16.80 | 16.05 / 17.20 | 12.65 / 13.90 |
| Cell p50 / max (ms) | 14.95 / 21.90 | 5.50 / 9.70 | 5.55 / 7.90 | 5.60 / 8.40 |

Set `VIZ_FLOW_TIMING=1` when running the browser test to collect five complete warm-reset and draw samples per backend. That browser workload also includes rendering and uses the scene’s different GPU and Canvas particle counts. The V3D host reported no active throttle flag at the start or finish of the measurements. The Chrome adapter was software. The legacy browser and shared eight-step versions were close in these compute-only samples. Each 96-step workload wrote 1,536 B for legacy native uniforms, 384 B for legacy browser uniforms, 1,152 B for shared batches of eight, or 832 B for shared batches of up to 64. The shared browser renderer removes the separate seed and current-state GPU buffers and its device initialization dispatch, in exchange for a larger release upload and explicit clock words.
