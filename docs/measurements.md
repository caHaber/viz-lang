# Performance reference

The first public baseline was measured on 16 December 2026 with an Apple M4, Metal, Chrome 159, a 900 × 550 CSS pixel viewport at device scale 1, Rust 1.100.1 and Z3 5.5.0. The two runs used the same machine and fixture hashes. All 59 metrics were comparable. The [11-sample report](../bench/reference/m4.json) and [7-sample repeat](../bench/reference/m4-repeat.json) include raw samples. Local filesystem paths were removed.

## What an agent waits for

| Task | Median | p95 | Repeat median |
| --- | ---: | ---: | ---: |
| Fresh CLI process, terrain check | 3.73 ms | 3.98 ms | 3.77 ms |
| Fresh CLI process, braid check | 6.21 ms | 6.36 ms | 6.05 ms |
| Fresh CLI, 27 library definitions with solver | 15.42 ms | 15.86 ms | 15.26 ms |
| Fresh CLI, SQLite field preview | 8.35 ms | 8.63 ms | 8.29 ms |
| Warm Wasm, unchanged terrain | 0.060 ms | 0.071 ms | 0.062 ms |
| Warm Wasm, library | 0.243 ms | 0.274 ms | 0.246 ms |
| Warm Wasm, field preview | 0.305 ms | 0.321 ms | 0.308 ms |
| Wasm, distinct braid title edit | 0.727 ms | 0.879 ms | 0.741 ms |

The warm headless Wasm timings use one persistent instance in Node, with ten times the sample count for unchanged programs and previews. The native check includes process startup. Wasm does not invoke Z3. The title edit changes the source each time. It exercises a much smaller invalidation than a data transform.

## Browser scatter with 1,048,576 rows

The input is two generated Float32 columns. The scatter test draws a deterministic parametric curve using the resident density pipeline. It is separate from the braided field and the iterative attractor examples. The benchmark waits for GPU queue completion. It excludes display refresh, input event scheduling and creation of the synthetic array.

| Stage | First run | p95 | Repeat |
| --- | ---: | ---: | ---: |
| First chart compilation to WebGPU module | 3.6 ms | one sample | 3.9 ms |
| Cached compilation, batch average | 0.028 ms | 0.031 ms | 0.028 ms |
| Initial preparation | 9.5 ms | one sample | 8.2 ms |
| Reused-input preparation, median | 0.3 ms | 0.5 ms | 0.4 ms |
| First completed draw per prepared chart, median | 6.5 ms | 18.9 ms | 7.5 ms |
| Warm completed redraw, median | 5.5 ms | 15.9 ms | 6.6 ms |

The p95 of 11 observations is the slowest observation. The variation matters for interactive work. Collect more samples on an idle target machine before imposing a latency budget. The separate native 256 × 256 terrain workload measured 1.35 ms median redraw. It draws a different dataset and should not be ranked against the browser scatter.

## Memory and transfers

| Measure | Bytes | Scope |
| --- | ---: | --- |
| CLI terrain check, median peak RSS | 8,912,896 | Fresh release CLI process in the native runner |
| Native benchmark process peak RSS | 29,605,888 | Whole benchmark process |
| Wasm linear memory | 10,813,440 | Scatter runtime, observed capacity |
| Planned GPU storage | 25,174,016 | Scatter chart data, output and reduction buffers |
| First scatter upload | 8,388,608 | One two-column Float32 input |
| Repeat input upload | 0 | Same immutable table, same device |
| Automatic scatter readback | 0 | No axis header or point download |

These measures overlap and cannot be summed into a total memory footprint. GPU storage is a compiler plan. Driver memory, browser process overhead, framebuffer storage and textures are outside that number. A point inspection, count request or exported PNG has its own transfer cost.

## Reproduce

```sh
target/debug/viz bench --samples 11 --save target/bench/first.json
target/debug/viz bench --samples 7 --baseline target/bench/first.json --save target/bench/repeat.json
```

Read [the suite protocol](performance.md) before using a percentage gate. Compare the same input, browser, adapter and environment. Native and Wasm compiler fingerprints are recorded so a compiler change can be measured without treating the new binary as a new dataset.
