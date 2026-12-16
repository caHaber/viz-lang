# Replay a resident volume surface

A volume study can draw a surface at the chosen scalar threshold. The existing ray marcher remains the default. Use the same checked `viz-volume@1` input, physical coordinates, camera, level and clipping settings in either style. The surface approximates the level set using one vertex per dual cell with a crossing. A quad belongs to each crossed adjacent sample pair. Ghost cells extend the mesh to the boundary sample centres. Clipping discards geometry above the chosen plane and leaves the cut open.

The bundled plume is a synthetic temperature anomaly generated from `std::geometry::thermal_plume`. The bundled shelf is a synthetic temperature grid with explicit axes and values in °C. A local grid uses its original checked JSON.

## Native replay

```sh
viz volume-plan plume examples/volume/surface.json
viz volume plume examples/volume/surface.json target/plume-surface.png
viz volume viz/examples/volume/strata.json examples/volume/surface.json target/shelf-surface.png
```

Use a fresh PNG output path. The request sets `"style":"surface"` at the top level. Omit it or use `"style":"ray_march"` for the ray marcher. A browser frame receipt's `.request` can be saved as the native request. Its expected identity pins the checker, checked grid, style-specific plan, camera, level, clip, and optional inspected voxel. The surface count observation is a separate option. Add `"inspect_surface":true` to a surface request to read it without changing the frame identity. `volume-plan` validates and returns the plan and replay request without opening a GPU or reading the count.

## Transfers and bounds

The surface reuses the resident Float32 3D texture, 64-byte view uniform and color target. Its extra device storage comprises one 32-byte cell record per dual cell, one four-byte word per possible crossed sample pair, a 16-byte indirect draw buffer, and a `depth24plus` target charged at four logical bytes per pixel. The receipt separates those additional bytes from shared resources and reports the actual resident extra allocation after drawing. These figures describe logical payloads and exclude driver storage, alignment and staging.

Native replay uploads the checked texture once. Its draw timing includes queue completion, and the first surface draw includes lazy pipeline creation, resource allocation and extraction. In a retained session, camera and clipping changes reuse the mesh. A changed Float32 level re-extracts it on device. The draw uses the computed indirect vertex count directly with zero automatic readback.

`surface_inspection` reports the exact number of generated quads only when explicitly requested on an executed surface frame. The device copies a single four-byte vertex-count word and divides it by six. This is the extracted mesh count before display clipping. A zero count is a checked empty mesh. The optional four-byte voxel inspection remains independent. PNG export reads the color attachment separately and reports both the tightly packed RGBA payload and the padded staging copy.

## Verification

```sh
cargo test --locked --test volume_cli
cargo test --locked --test volume_cli hardware_surface -- --include-ignored --nocapture
```

The hardware check compares the explicit quad count for both bundled synthetic fields with an independent CPU count of adjacent Float32 sign crossings. It also checks an empty level, odd-width PNG staging, independent voxel and count inspections, and the no-inspection path. Native plan tests cover style and replay identity, unchanged legacy ray behavior, input guards, and the exact planned resource sizes.

A V3D 7.1.10.2 Vulkan replay with `examples/volume/surface.json` produced the following values at 481 × 321 pixels. Both reports recorded one extraction, one surface draw, 64 bytes of view upload, two separate four-byte explicit inspections, and zero automatic readback. Each PNG required 617,604 bytes of RGBA color and 657,408 bytes of padded staging.

| Grid | Extracted quads | Shared logical bytes | Additional logical bytes |
| --- | ---: | ---: | ---: |
| Thermal plume | 9,702 | 1,535,172 | 11,031,476 |
| Shelf thermocline | 328 | 631,108 | 786,228 |
