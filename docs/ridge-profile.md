# Follow a ridge transect

The Stream Lab ridge is a synthetic folded surface in a local east–north–up frame. The embedded Arrow IPC stream stores 2,401 Float32 samples, with East changing fastest. Each horizontal axis starts at −3 km, advances by 0.125 km and ends at 3 km. Elevation is stored in centimetres. This local frame has no geographic origin.

A transect uses the original grid and remains the same as the live range, footprint, or brush changes. Axis 0 follows East at fixed North. Axis 1 follows North at fixed East. Each cut carries 49 source ordinals, their original centimetre elevations, and a checked line chart whose `elevation_cm / 100.0` projection is in metres. The chart evaluates that division in f64 after exactly widening each Arrow f32 value. Stream Lab's resident WebGPU projection performs its coordinate conversion in f32. The receipts therefore identify the same input sample with their respective numeric precision.

Open an east or north profile from a source row in Stream Lab. **Measure an interval** lets you place two endpoints with a touchscreen or arrow keys. The chart rings both endpoints. The strip below the endpoint controls distinguishes retained and excluded samples. The readout gives the signed elevation change from start to end, physical length, inclusive sample count and number of samples retained by the footprint and elevation range. Projection brushes and histogram slices remain separate.

The return link carries the original grid and definition identities, source ordinal, footprint controls, elevation limits and optional interval indices. Stream Lab restores the footprint and draws the measured interval on the source grid. Its source grid follows Arrow order with North increasing down. The footprint preview is north-up. Centring and width controls display kilometres. Switching to the perpendicular cut preserves the footprint and the intersection ordinal. Set a new interval on that cut.

## Native replay

```sh
printf '%s\n' '{"axis":0,"ordinal":101}' | viz ridge-profile -
printf '%s\n' '{"axis":1,"ordinal":101}' | viz ridge-profile -
```

The original ordinal is zero-based. At ordinal 101, the selected source position is East −2.625 km and North −2.750 km. Its selected row within the East cut is 3. Within the North cut it is 2. Both charts report the exact same stored Float32 elevation. The receipt's `ordinals` maps each chart row back to the original grid position.

The request accepts integer axis 0 or 1 and integer ordinal 0 through 2400. Optional `expected_grid` and `expected_identity` fields reject drift. The returned `request` includes both for replay. The grid identity pins the exact Arrow IPC content and the receipt includes its raw SHA-256. The profile identity also pins the checked definition, axis, ordinal, and chart. Changing the chosen ordinal changes identity even when two points share the same complete cut.

Optionally give `footprint` the controls `{"shape":"ellipse","east":49,"north":11,"width":91,"height":39,"min_cm":35,"max_cm":84}`. Centres and widths are the integer positions of the public Stream Lab controls. The receipt returns `footprint.retained` in transect order and adds the recipe to its identity. The checker uses the closed f32 bounds and the checked Q10 disk predicate. Only the original public Arrow stream can use these links.

The embedded fixture is decoded by Rust on both native and Wasm. It validates the stream and field metadata, ordered lattice, sample count, Float32 type, missing policy and finite elevations. A profile call makes no GPU readback and uses no local user file. The paths below exercise both representations.

```sh
cargo test --locked -p viz-runtime --lib ridge_profile
cargo test --locked -p viz-runtime --test ridge_profile
node viz/tests/ridge-profile.mjs target/viz/viz.wasm target/debug/viz
```
