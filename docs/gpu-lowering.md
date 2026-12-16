# Compiling a numeric chart to WGSL

A chart can opt into approximate WebGPU projection with `compute gpu;`. This step calculates coordinates for each row. Rendering, axis layout and aggregation are separate operations. Use CPU projection for ordinary viz-lang `f64` precision.

```viz
fn radius(x: f64, y: f64) -> f64 {
    sqrt(x * x + y * y)
}

pub chart distance(x: f64, y: f64) {
    missing reject;
    compute gpu;
    scatter3d(x, y, radius(x, y)) as "Radius" when x >= 0.0;
}
```

The row `[3, 4]` produces `[3, 4, 5, 1]`. The row `[-3, 4]` produces `[0, 0, 0, 0]`. The guard runs before the coordinates. A disabled branch cannot raise a division or square-root failure.

## Compiler interface

Pass a verified program and a chart name to [`lower_gpu`](../compiler/src/gpu.rs). It returns WGSL source for inspection or dispatch. It can also lower compatible charts without the opt-in flag. The host decides whether to execute the shader.

The compiler accepts `f64` columns and pure helpers with `f64` or `bool` signatures. It supports scalar and row pipelines after expansion, local bindings, conditionals, short-circuit boolean expressions, comparisons, arithmetic, `sqrt`, `fabs`, `floor`, `ceil`, `fmin` and `fmax`. Called helpers are expanded inline. Identifiers in the generated code are independent of source names and labels.

- `E_GPU_SUBSET` means the chart needs CPU evaluation. Unsupported features include grouped summaries, non-floating input columns, integers, `to_float`, strings, `Result`, contracts and Rust imports. Unrelated declarations do not affect eligibility.
- `E_GPU_LIMIT` caps expansion at 4,096 visited expressions, 64 nested expression levels and 256 KiB of generated source. These bounds apply across the marks in one shader.
- GPU results never count as evidence for laws or contracts.

## Dispatch and fallback

The `main` compute entry point uses 64 invocations per workgroup. For `R` complete rows, `C` columns and `M` marks, dispatch `ceil(R / 64)` workgroups in X and one each in Y and Z. Skip dispatch for empty data. Both bindings are in group 0.

| Binding | Layout | Address |
| --- | --- | --- |
| 0, read-only storage | `array<f32>`, exactly `R * C` values in declaration order | `row * C + column` |
| 1, writable storage | `array<vec4f>`, `R * M` slots in mark order | `row * M + mark` |

The shader infers the row count from the bound input length. The host must supply matching buffer sizes. Handle missing values before dispatch or use the CPU. A null cell cannot be encoded as a regular number.

Each output slot stores `[x, y, z, w]` with zero padding for unused coordinates. A status of `1` means a valid point. A status of `0` means the mark was filtered out. A status of `-1` requests CPU fallback. If any mark fails, discard the approximate results and rerun the chart against the original data on the CPU. Only the CPU can distinguish a genuine viz-lang trap from an insufficient GPU numeric range.

## Precision limits

The shader narrows `f64` to `f32`. Rounding can change coordinates and branch choices, particularly near equality thresholds. Use CPU projection when those decisions matter. The host should reject non-finite input conversions and conversions that turn nonzero inputs into zero.

[WGSL permits finite-math assumptions](https://www.w3.org/TR/WGSL/#floating-point-accuracy). An overflow may lose its diagnostic value before a final NaN check. To leave room for multiplication and division, accepted nonzero operand magnitudes lie between 2⁻⁶⁰ and 2⁶⁰ inclusive. Out-of-range calculations, zero divisors and negative square roots set a failure flag that survives later operations in the same mark. Remainder also falls back for quotient magnitudes above 2²⁰ or inconsistent signs or bounds. A valid calculation in viz-lang can therefore request a retry on the CPU.

See the [lowering tests](../compiler/tests/gpu.rs) for the buffer layout, branch order, eligibility checks and expansion budget.
