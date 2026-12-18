# Performance verification

Run the repeatable suite from the repository root:

```sh
python3 bench/verify.py
```

The default command runs correctness gates, then measures compiler/build commands, browser chart rendering, warm headless Wasm compilation, and the native GPU benchmark. The browser run includes a one million row (1,048,576 point) interleaved f32 scatter using `use std::charts::scatter;`, a reused `Float32Array`, and a WebGPU view with labels disabled. It reports separate cold and hot chart compile, `prepareTable`, first `view.ready()` draw, and hot `redraw()` plus `ready()` timings. It records input bytes, Wasm linear memory, and upload/readback counters. Input allocation is outside the timed regions, and the same input is reused. The benchmark requests no GPU readback.

`bench/headless.mjs` measures actual CLI checks (including braid, a solver-using library, and SQLite field preview) alongside warm checks and previews in one persistent Wasm compiler. Its edited-braid case changes the linked braid chart title on every sample and verifies the source retains the braid declaration. Run alone, it refuses to start on a busy machine unless `VIZ_BENCH_ALLOW_BUSY=1` and records the machine state with its samples; the website's performance page publishes only a quiet run. The suite combines its raw millisecond samples with the browser benchmark metrics under `browser.headless.*` names.

It writes JSON and Markdown reports to `target/bench/report.json` and `target/bench/report.md`; raw samples and environment/dataset metadata are retained in JSON. Use `--quick` for three samples (warm headless operations still use 30 iterations each), `--samples N` to choose another count, `--cold-build` to include fresh Cargo target builds, `--save PATH` to save an additional report copy, and `--no-tests` for repeat measurements after a successful correctness run. `--cpu-only` runs only native compiler/build benchmarks and skips browser and GPU work, including headless compiler timings.

Before timing, the runner executes `cargo test --workspace --locked --offline`; full mode also runs the ignored `viz-gpu` hardware tests and `npm --prefix viz test`. CPU-only mode omits browser tests and browser benchmarks. It uses `VIZ_Z3` when set, then `target/solver/bin/z3`, then `z3` on `PATH`, and records the solver version. Build and test failures stop the run with captured stdout and stderr.

## Comparing reports

Save a report and use it as the baseline for a later run:

```sh
python3 bench/verify.py --save bench-baseline.json
python3 bench/verify.py --baseline bench-baseline.json --fail-over-percent 10
```

Comparisons require matching OS, architecture, Python, Rust/Cargo/Node, solver, browser version, viewport, renderer, and fixture hashes. The compiled binary hash is deliberately omitted because source changes are what the comparison measures. Per-run telemetry such as GPU execution/cache details is kept out of environment identity so it cannot make same-machine comparisons fail spuriously. Mismatched environments remain visible in the report, but deltas are not qualified. Missing metrics and unit mismatches are listed explicitly and make `--fail-over-percent` fail. The threshold checks median, p95, nested native process peak RSS, and any metric that changes from a zero baseline (which has no meaningful percentage delta). `--save PATH` writes PATH and also refreshes the standard `target/bench/report.json` and `.md` reports. Metric medians and available baseline deltas print to stdout.

## Reading results and limits

Each metric retains raw samples plus median and p95. Timed CLI invocations use fresh processes. Build timings represent the named Cargo build modes; `--cold-build` uses a fresh target directory but Cargo downloads/source and OS caches can remain warm. Browser measurements depend on local Chrome and graphics stack. GPU timing depends on hardware, driver, warmup, and workload. The GPU example is built before timing and invoked as a hot binary. Its process peak RSS appears once as `native.benchmark_process_peak_rss_bytes`, not on every micro-operation. Browser JS heap and Wasm linear memory are separate measurements; neither is GPU VRAM, which this runner cannot read. Upload/readback counters are execution telemetry and do not imply device memory use. Terrain data is generated deterministically by the native benchmark; reports include dataset hashes to prevent comparisons across different fixtures.

The Python comparison logic can be checked with `python3 -m unittest bench/test_verify.py`.
