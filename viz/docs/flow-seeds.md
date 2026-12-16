# Reproducing flow releases

The checked seeds for Flow and the native CLI use the same 2 m by 1 m local plane, with positive X to the right and Y up. Positions and the cluster center are in metres. These are synthetic positions for the checked velocity fields documented in [Flow explorer](flow.md).

| Seed recipe | Positions in index order |
| --- | --- |
| `{"kind":"grid","grid":[nx,ny]}` | Native cell-centered grid, X increasing first. The original top-level `grid` form is still supported. |
| `{"kind":"halton","count":1152}` | Base-2 and base-3 radical inverses at indices starting from one, mapped into [0.01, 1.99] × [0.01, 0.99]. |
| `{"kind":"cluster","count":1152,"center":[0.6,0.4]}` | Seed zero is exactly the supplied center at f32 precision. The remaining points use a base-2 turn and a base-3 square-root radial distribution within 0.32 m. Coordinates clip to the plane, so boundary releases can contain repeated positions. |

The recipe checks finite in-domain centers, integer counts and the portable 1,048,576-row limit before allocating. A native graph's history size and adapter limits can impose a smaller limit. Cluster geometry evaluates in f64 using the same math implementation on native and Wasm, then narrows to f32. The cell-centered grid retains its original f32 arithmetic. The shared seed digest hashes the row-major XY f32 words in little-endian order. The digest covers 8 bytes per point. Native uploads 16 bytes per point into the first resident history slot to include midpoint speed and validity.

## Native inspection

The [Halton](../examples/flow/halton.json) and [cluster](../examples/flow/cluster.json) specs choose a zero-based `selected_seed`. The selection refers to authored seed order throughout the history ring.

```sh
viz flow-plan viz/examples/flow.viz gyre_u gyre_v viz/examples/flow/halton.json
viz flow viz/examples/flow.viz cell_u cell_v viz/examples/flow/cluster.json target/cluster.png
```

`flow-plan` resolves the recipe, digest and the checked GPU plan and computes the selected endpoint with an f64 midpoint replay from the same f32 seed. It keeps the device result uninspected. Use `expected_seed_sha256` to guard that exact position payload and `expected_identity` to guard the full checked study. The legacy grid form and reports still work. Each native study advances 1 through 4,096 steps. Its device viewport has a 2:1 aspect and a height from 64 through 4,096 pixels.

`flow` waits for the native draw before reading 4 B of guard results. When `selected_seed` is present it explicitly reads the selected f32 endpoint, midpoint speed and validity in a separate 16 B payload. Its report gives absolute position and speed differences from the f64 replay when the reference succeeds. Guard failure is reported before the PNG export. The PNG requires a separate padded pixel copy, reported alongside transfer counts. Regular resident simulation and draw have zero automatic readback.

Both GPU hosts use the checked transport described in [Flow explorer](flow.md#shared-transport). Each midpoint step uses the same explicit f32 clock word pair prepared from the release epoch and absolute tick. Each batch uploads 32 B of command settings and 8 B per step. The native receipt counts the dispatched batches and partitions its upload payload into clock words and settings. The browser can batch advances with its draw and uses its own trail placement and presentation. An exported browser workload keeps the same seed digest and clock at a compatible native raster size.

The focused tests check the recipe boundary and digest against independent arithmetic, and compare selected endpoints from the native CLI against an independently stepped steady cell. The native device test also advances both a Halton gyre and a clustered cell through history wrap, compares the explicit f32 endpoint to f64, and checks the 4 B guard and 16 B selected inspections separately.

```sh
cargo test --locked -p viz-runtime --test flow_seed
cargo test --locked -p viz-lang --test flow_cli
cargo test --locked -p viz-lang --test flow_cli -- --include-ignored --nocapture
```

On V3D 7.1.10.2 with Vulkan, the 1,152-seed fixtures advanced 24 times through a seven-slot history. The inspected gyre endpoint differed from the f64 replay by at most 1.04 × 10⁻⁷ m per coordinate and 1.34 × 10⁻⁷ m/s in midpoint speed. The clustered cell differed by at most 3.75 × 10⁻⁸ m and 1.34 × 10⁻⁸ m/s. The two inspected particles were valid and the device reported zero guard failures. These are selected observations at the stated steps and seeds.
