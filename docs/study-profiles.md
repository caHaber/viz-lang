# From a scene to a checked chart

Use the same native CLI and Wasm build for these queries. Each command accepts a small JSON request and returns the input identity, units, checked chart, numeric rows and a pinned request for replay. All bundled examples on this page use synthetic data. The commands run on the CPU and require no GPU.

| Query | What the rows represent | Native rendering or inspection |
| --- | --- | --- |
| `volume-profile` | Original Float32 samples along one grid axis, widened to f64 at physical sample centres | `volume` renders the GPU volume and can inspect one voxel |
| `flow-profile` | Instantaneous velocity magnitude along one independently replayed f64 trajectory | `flow` advances a retained f32 ring and can export the image |
| `flight-plan` | Authored elapsed times in seconds, speed in m/s or positions in metres above a named local origin | Instruments samples a checked trajectory at its playhead |

## Voxel columns

```sh
printf '%s\n' '{"axis":0,"voxel":[9,7,5]}' | viz volume-profile strata -
printf '%s\n' '{"axis":2}' | viz volume-profile plume -
printf '%s\n' '{"axis":1,"voxel":[9,7,5]}' | viz volume-profile viz/examples/volume/strata.json -
```

Axes 0, 1 and 2 mean X, Y and Z. All indices are zero-based. The row at `selected_row` is the original voxel. The profile keeps the other two indices fixed. Samples follow X-fastest storage and coordinates use the declared origin and spacing. Threshold, opacity, camera, clipping and colour mapping have no effect on these values.

The named plume uses the checked thermal field and a temperature anomaly in kelvins. The independent shelf uses degrees Celsius. Local files use their own declared units and a separate `voxel_profile` chart even when the bytes match a public example. A metadata or sample change invalidates `expected_grid`. The full request also binds the scene, voxel, axis, checker, field and chart result. Submit `request` with the same grid to check for drift.

In [Volume](../viz/docs/volume.md), select a voxel and follow the column link into Studio. Picking a mark changes the return voxel while keeping the other coordinates and the display controls. Public links name bundled grids only. A local file never becomes a shareable grid.

## Speed through a field

```sh
printf '%s\n' '{"field":"gyre","seed":{"kind":"halton","count":1152},"selected_seed":36,"phase":0,"steps":400}' | viz flow-profile -
printf '%s\n' '{"field":"cell","seed":{"kind":"cluster","count":1152,"center":[0.6,0.4]},"selected_seed":0,"phase":1.25,"steps":96}' | viz flow-profile -
```

The field name selects two checked velocity components. The selected seed is a zero-based index into the [checked release](../viz/docs/flow-seeds.md). The chart’s first row is the release itself. Each step advances 0.025 s using a midpoint update. At each recorded position the profile evaluates the velocity again at the corresponding absolute time. The chart uses elapsed seconds on X and speed in metres per second on Y. A profile can span up to 1,200 steps and a recipe can name up to 65,536 seeds. Only one path is replayed. The browser exposes 1,152 seeds per bundled study.

Use `request_json` for exact replay of a pinned request. Preserve the numeric text when passing between languages that rewrite signed zero. Field, seed and profile guards are checked separately. A comparison against the [Flow](../viz/docs/flow.md) particle display must account for the device’s f32 arithmetic and bounded history. Opening the profile requires no particle readback.

## Flight telemetry

```sh
viz flight-plan viz/examples/aircraft/coastal.json examples/flight/coastal.json
viz flight-plan viz/examples/aircraft/basin.json examples/flight/basin.json
```

The original file is part of the request. Keep its bytes and `request_json` together. The response exposes the original frame, the normalized ENU table and the sample at the requested second. The declared NED basin input changes down to up and swaps north and east. These studies have different local origins. Sharing a frame name does not establish a common geographic datum.

See [flight data](../viz/docs/flight-data.md) for bounds and [Instruments](../viz/docs/instruments.md) for playhead navigation. Studio uses the nearest authored mark while preserving the exact incoming elapsed time until a record is selected.

## Reproduce the checks

Build the CLI with `cargo build --locked --bin viz` and the browser with `node viz/build.mjs` in the same checkout. Then run the parity tests.

```sh
node viz/tests/volume-profile.mjs target/debug/viz
VIZ_FLOW_PROFILE_CLI=target/debug/viz node viz/tests/flow-profile.mjs
node viz/tests/flight-plan.mjs target/debug/viz
npm --prefix viz test -- volume-links flow-links flight-links
```

The profile tests compare native and browser results with independent coordinates, field formulas or flight interpolation. The link tests cover replay, local data isolation, invalid queries and touch interaction. The checks do not certify the scientific accuracy of the synthetic models.
