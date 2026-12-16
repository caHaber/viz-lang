# Checked public volume profile performance

A runtime initializes a public profile scene on its first request. It admits the complete immutable grid, hashes its checked samples, and checks the profile chart. Subsequent requests for that scene reuse the checked grid and chart. Each request still checks the expected grid identity, selects a voxel column, binds the chart to the resulting rows, checks the projection and computes the exact profile identity. Local grids keep their existing request path.

The cache holds one entry per public scene per runtime. Plume retains 917,504 bytes of sample values and Strata retains 13,440 bytes, plus metadata and checked charts. A runtime that opens neither profile allocates neither grid. This cache belongs to profile generation. A separate display or upload may also hold its own copies of the grid.

To compare two matched browser compiler builds locally, run:

```sh
node bench/volume-profile.mjs BEFORE.wasm AFTER.wasm 24
```

The script uses Node's CPU Wasm runtime and alternates build order. It compares the complete profile result on every paired request and reports the actual Wasm SHA-256 digests. The first-call samples use fresh runtime instances with instantiation outside the timing interval. Warm requests vary the axis and selected voxel, and include the synchronous Wasm call and returned JSON decoding. Raw samples and p50/p95 are included. This workload does not measure GPU rendering, browser paint or interactive input handling.
