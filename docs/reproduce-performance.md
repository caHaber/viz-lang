# Reproduce the matched scatter benchmark

Run the same matched workload, viz-lang beside the same libraries, on each machine, then compare the two reports locally. The comparison tool checks whether the reports describe the same workload, software and measurement protocol. It returns the p50 and p95 observed on each host with the exact sample counts per interval. Use those observations for the named hosts and conditions.

## Capture each report

Follow the build and browser setup in [Matched browser scatter benchmark](benchmark-protocol.md). Use the same revision and exact browser bundle files on both machines. Use the same published browser version, Node version, headful mode and explicit Chrome arguments. Record any additional differences in operating system, hardware, load and thermal conditions when sharing results.

Run this from the workspace root on each host, changing the output filename to identify the run.

```sh
node bench/browser/compare.mjs --systems=viz,vega,echarts,plotly,chartjs \
  --rows=12000 --rounds=4 --samples=24 --warmup=4 --transport=rows --out=target/bench/host-a.json
```

The default transport is `rows`. Both reports must use the same transport and the same `--systems` list. On a busy computer the runner refuses to start; `VIZ_BENCH_ALLOW_BUSY=1` starts it anyway and records the override in the report. For this configuration each system has four cold samples and 96 warm samples per operation. Record the input report and the exact benchmark assets while the measurements are fresh. Use the compact comparison output when you want to omit the input paths, raw browser arguments and host inventory. Review the raw reports separately before sharing them.

## Compare on either machine

```sh
python3 bench/reproduce_performance.py target/bench/host-a.json target/bench/host-b.json \
  --left-machine host-a --right-machine host-b \
  --left-adapter gpu-a --right-adapter gpu-b
```

Use short public labels for each host and rendering configuration. The WebGPU report includes Viz’s adapter information. The compact comparison includes the reported hardware or software class and your adapter label. Use `canvas2d` for historical runs that used Canvas 2D in both lanes. Add `--independent-hosts` if you attest that two physical hosts produced the reports. The result records this as caller attestation and leaves it unverified. A repeated execution on one host can use the same machine label for both reports and omit that flag.

The CLI reads both files and writes a JSON result to stdout. Exit status 0 means the reports matched. Status 1 means the reports cannot be compared and returns reason codes, affected sides and fields. Status 2 indicates CLI usage errors. Current `matched-scatter@2` reports, and historical `matched-canvas-scatter@1` and `webgpu-canvas-scatter@1` reports, are each comparable only with reports of the same protocol. The aggregate reports from `bench/verify.py` use their own regression comparison protocol.

## Evidence checked

- **Workload.** The validator regenerates the fixture to check the recorded SHA-256, row count and brush membership count. It matches the viewport, transport and SHA-256 of the reported harness, workload script and HTML across reports. The WebGPU report must also carry consistent checked chart and adapter identities within each run set.
- **Software.** It matches SHA-256 for the reported Viz JavaScript, Wasm and each library's bundle bytes along with the reported Node, browser and library versions. It also matches headful mode and the exact explicit browser arguments. The toolchain fingerprint hashes those fields together. The browser version is a reported version string. Neither the browser executable bytes nor OS dependencies are hashed.
- **Measurement.** Each run must declare the completion boundary of its protocol, followed by two animation frames, and record valid renderer and frame-ready intervals in order. The current Viz lane waits for WebGPU queue completion. The validator matches round order and warm-up and sample counts, reconstructs aggregate timing from raw samples, and recomputes nearest-rank p50 and p95. The first screenshot timing uses a separate host clock.
- **Parity.** Every round must include every listed system, report the expected final brush membership and pass the recorded numeric and compositor bounds for the initial, recolored and brushed images, with each library compared against viz-lang under the protocol's allowance for it. Changed-frame hashes and compositor metrics are report fields. The validator does not replay the browser, reopen screenshots, certify a display scanout or authenticate the producer.

The resulting fingerprints specify the matched conditions and the observations describe the supplied runs. Host architecture, browser binaries with the same version string, background load and other conditions can differ. A small cold sample gives coarse quantiles. A single-host reproduction establishes repeatability on that host. An independent run requires a second machine.
