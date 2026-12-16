# Native hot path and GPU benchmark

Build and run the same-process benchmark with:

```sh
cargo run --release -p viz-lang --example bench_gpu -- --samples 5
```

It prints one JSON document to stdout. Each metric uses the `unit`, `raw`,
`median`, `p95`, and `max` fields consumed by `bench/native.py`. Errors and
failed correctness guards go to stderr and return a nonzero exit status.

The compiler measurements time parsing the checked-in terrain source, checking
the parsed program, scalar Wasm emission for the `peak` function from the parsed
program, and the public compile path (parse, check, and Rust emit).
The benchmark also opens the real Arrow terrain fixture through
`viz_runtime::input::Frame` and reports its dataset dimensions. GPU work uses the
verified terrain kernel and a deterministic 256 by 256 f32 grid. It uploads
input once, warms pipeline creation, then reuses the same native Runtime,
adapter, device, queue, kernel, and input allocation for each sample. The
dispatch metric includes host encoding/submission and a device completion
wait. Rendering measures offscreen surface setup, encoding, submission, and
completion at 512 by 512. Pixel readback is timed separately; its byte count
is reported as `native.gpu.export_bytes`. Cached view updates on an already
rendered surface are measured as `native.gpu.redraw_completion`.

This is a hot-path microbenchmark, not a process-startup or cold-build test.
Run it on an otherwise idle machine and retain the JSON alongside the source
revision and `rustc --version` output when comparing runs. Adapter metadata
records the wgpu backend (for example Vulkan or Metal), device name, vendor,
and device type. GPU timings depend on the adapter, driver, power state, and
operating system; compare runs on the same host and backend.
