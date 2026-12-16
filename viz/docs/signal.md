# Measure a signal delay

**A delayed sensor pulse** compares two synthetic voltage channels. The lag curve gives Pearson's signed correlation coefficient and the number of observed pairs at each delay. Use the delay slider, or inspect the curve with arrows and press Enter. Zero delay keeps both time axes in place. **Strongest match** selects the largest valid coefficient.

A positive lag of `k` samples pairs reference row `i` with recording row `i+k`. The aligned plot moves the recording earlier by exactly `k × step_ms`. Strong line segments show observed pairs. The pale context shows existing values outside those pairs. The paired-observation slider shows both original timestamps, voltages and zero-based row ordinals. Missing observations break each relevant trace. The computation excludes pairs outside the clock span and pairs with a missing value.

Both plots hold their axes fixed while the delay changes. The reference layout accepts explicit domains for plain numeric line plots and single-series numeric scatters. Every visible point must lie inside the supplied finite, increasing domains.

## Fixture and precision

[delayed.json](../examples/signal/delayed.json) contains 241 samples at 10 Hz. The reference combines four smooth pulses and a small sawtooth baseline. A pulse centred at `c`, with half-width `w` and amplitude `a`, uses `t = max(0, 1 - |i - c| / w)` and value `a × t² × (3 - 2t)`. The pulse parameters are `(52,16,2.8)`, `(106,11,-2.5)`, `(161,23,1.95)` and `(184,8,-1.2)`. The baseline is `0.014 × ((i mod 47) - 23)` mV.

The recording uses the same template at `i-8`, gain 0.82 and offset 0.38 mV. Deterministic perturbations have the form `0.003 × (((p × i + 7) mod m) - (m-1)/2)` with `(p,m) = (31,19)` for the reference and `(53,23)` for the recording. The file rounds to four decimal places. Reference rows 91–100 and recording rows 142–153 are missing. The expected strongest match is +0.8 s.

The native and Wasm recipe pairs samples by integer clock index and accumulates shifted, scaled and centred products in f64. The checked `std::stats::pearson_from_centered` finalizes the coefficient. A constant paired channel or a pair count below the requested minimum produces a gap and an explicit reason. The best coefficient uses signed correlation. Delays within `1e-12` of that maximum are reported as numerical ties. The default selects the tied lag nearest zero, choosing the smaller signed lag when distances match. The curves come from the checked [chart definitions](../examples/signal/study.viz). The browser draws them with WebGPU. The Wasm results supply the curve values and pair membership, while a WebGPU device is required to see the plots.

## Native replay

```sh
viz signal-lag viz/examples/signal/delayed.json viz/examples/signal/request.json
viz signal-lag delayed.json signal-request.json
```

The second command uses **Save synthetic samples** and **Save request**. Saved requests pin both the original input identity and the checked receipt. A view link contains the public input identity, lag and optional paired reference ordinal. The browser rejects stale or malformed links and displays the public fixture. The input contract accepts 3–4,096 rows, a positive integer clock step in milliseconds, and finite readings in mV or null. A request can compare up to 128 samples of delay in either direction with at least three observed pairs. The implementation computes correlations directly over this bounded delay range.
