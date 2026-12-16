# Sample deviation and standard error

The reference table reducer computes `sd(x)` as sample standard deviation and `se(x)` as sample standard deviation divided by the square root of the group count. Both use the sample denominator `n − 1` and require at least two observations in a group. Rows follow the chart’s checked missing-value policy. Equal finite values, including signed zeros, have zero spread. The reducers share their accumulated state when a chart requests both on the same column.

The common path retains the compensated mean, the original order of the `hypot` fold and the existing SD and SE division order. Extremely small spreads, a norm that overflows, or a spread close to the rounding scale of the center trigger a second calculation. That path selects a power-of-two scale from the largest magnitude, shifts the normalized values by the first observation, and uses a compensated sum of squared centered residuals. It divides by the sample denominator, and by the group count for SE, before taking the square root and applying the scale. The final scale multiply is checked for a finite result. For example, `se([-f64::MAX, f64::MAX])` is representable at `f64::MAX`, while requesting SD for that group yields `E_SUMMARY`. The scaled path also avoids rounding subnormal deviations twice.

The reference graph names the checked `std::stats::sample_sd_from_norm` and `std::stats::sample_se_from_norm` closures and the `viz-lang:reference-deviation@1` accumulation implementation. The ordinary SE closure uses the existing `std::stats::standard_error`. Each reference closure has its own transitive definition identity. A change to `standard_error` changes the SE identity while the SD identity stays the same. Rust and Wasm table preparation call generated implementations with checked IDs. The compiler-only API evaluates the same finalizers through its interpreter. Device reduction uses its own f32 plan and precision contract.

The native tests compare both reference paths and check 7,371 small signed distributions with an exact integer subnormal rounding oracle. They also cover the largest finite inputs, a large offset with adjacent representable values, ordinary output bits, and stale or invalid generated helper results. An error leaves the source table intact.

```sh
cargo test --locked -p viz-runtime --test deviation --test reference_summary --test statistics
cargo build --locked --release -p viz-runtime --example deviation_aggregate
target/release/examples/deviation_aggregate generated sd
target/release/examples/deviation_aggregate generated paired
target/release/examples/deviation_aggregate generated wide
```

The measurement driver also supports the `interpreter` lane. Ordinary inputs use the fixed xorshift seed `0x12345678` and groups of 1,024 × 2 or 64 × 256 observations. Run a baseline and candidate on the same machine, alternating executable order. The driver times the summary stage on decoded rows, with ten warm-ups and 25 samples per workload. It reports a checksum of all ordinary output bits and keeps data construction, input cloning and checksumming outside the timer. The `wide` workload requests only SE for symmetric `f64::MAX` groups. It reports a diagnostic if the implementation rejects the input.

The release comparison used two frozen executables with the same compiler dependencies and data generator. On a Cortex-A76 Raspberry Pi the run was pinned to CPU 2. Three alternating pairs gave 75 samples for each executable and workload. Starting temperatures ranged from 76.55 to 78.2 °C, and the highest recorded end temperature was 81.5 °C. No active throttle flag was reported. The ordinary checksums matched in every pair.

| Backend and workload | Groups × observations | Previous p50 / p95 (ms) | New p50 / p95 (ms) |
| --- | ---: | ---: | ---: |
| Generated SD | 1,024 × 2 | 1.325 / 1.447 | 1.012 / 1.129 |
| Generated SD | 64 × 256 | 4.061 / 4.845 | 4.279 / 4.910 |
| Generated SD + SE | 1,024 × 2 | 1.132 / 1.242 | 1.118 / 1.748 |
| Generated SD + SE | 64 × 256 | 4.456 / 5.052 | 4.006 / 4.640 |
| Interpreter SD | 1,024 × 2 | 1.017 / 1.485 | 2.016 / 2.124 |
| Interpreter SD | 64 × 256 | 5.306 / 6.335 | 4.121 / 4.750 |
| Interpreter SD + SE | 1,024 × 2 | 1.131 / 1.264 | 4.287 / 4.584 |
| Interpreter SD + SE | 64 × 256 | 4.616 / 5.076 | 4.266 / 5.053 |

The generated path had mixed results for a single SD and lower median cost for the paired large groups. The checked interpreter pays for evaluating a library finalizer per requested reducer, which raises cost for many small groups. The wide SE workload previously reported a diagnostic. The generated candidate completed that workload at p50/p95 of 1.039/1.154 ms and 4.032/4.583 ms for the two group sizes.
