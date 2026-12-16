# Native resident volume benchmark

`bench_volume` runs the public checked thermal plume and layered strata on the native wgpu renderer. It uses the same uploaded scalar texture for ray and surface draws on the first resident volume. A second resident instance lets the benchmark interleave warm surface draws at a fixed level with draws that change the extraction level, without invalidating the fixed instance's retained geometry.

Build once, then run the prebuilt release example on an otherwise quiet host.

```sh
CARGO_BUILD_JOBS=1 cargo build --release --locked --example bench_volume
target/release/examples/bench_volume both 31 512 384 > target/bench-volume.json
```

The arguments select the checked study (`plume`, `strata`, or `both`), samples per lane, width and height. Append `--pixels` to time one explicit RGBA readback for each study. Use the same executable profile, adapter/backend, viewport, sample count and workload ID for paired trials. The report includes the checker, shader fingerprints, grid ID, dataset metadata, exact Float32 levels and their bits, complete camera and clip schedule, and raw timings. It identifies the adapter and driver, and records whether the executable was built with debug assertions.

## What the timings cover

- **Start and upload** measures native volume creation, ray pipeline setup, resource allocation and the initial texture upload through queue completion. These operations share the runtime’s entry point. Native driver caches may affect the first invocation.
- **First ray draw** measures one submission on the first resident volume. **First surface draw** also includes lazy surface pipeline creation, allocation, extraction and the indirect draw. The second surface instance reports its setup separately.
- **Warm draws** alternate which lane runs first in each pair. Both lanes follow the same camera and clip schedule and discard four warm-up pairs per mode. The fixed lane holds the lower level. The changing lane alternates between the higher and lower levels, including on the first timed sample. Each sample ends after wgpu queue completion. The report gives nearest-rank p50 and p95 together with the raw samples.
- **Explicit inspection** runs after the warm measurements. It compares a fresh CPU count of crossings between adjacent stored samples against the GPU quad count at both levels. It also checks the exact Float32 bits of one original voxel. Each query reads four bytes. Optional RGBA export reports the unpadded payload, padded staging allocation and raw-byte SHA-256. Its timing covers readback and excludes hashing.

The ray-mode receipt accounts for one resident texture, uniform buffer and color target. The surface receipt adds dual vertices, edges, indirect arguments and depth. It lists both the per-instance footprint and the combined logical bytes of the two instances held during the paired series. These figures cover logical resident resources. Driver allocations and temporary explicit-readback staging are additional.

The benchmark refuses to report timings if the observed extraction and draw counts, retained storage, settings uploads, automatic-readback budget or independent inspection disagree. Timed draws upload only the 64-byte view settings. They upload no new samples or geometry and perform zero automatic readback. The changing-level lane includes extraction and can also draw a different amount of geometry, so differences between lanes do not isolate extraction time. The comparison makes no throughput claim for another adapter or scene.
