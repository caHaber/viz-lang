# Checked linked normalization

The linked projection, histogram, density reduction and source grid read the same normalized coordinates. The producer finalizes its Float32 bounds, preserving the existing padding for a constant axis. A nonempty finalized domain must have positive finite normal spans. An invalid domain hides the linked result. A valid empty domain stays empty.

Within an accepted domain, the device subtracts the lower bound in Float32, bounds the offset to the span and divides in Float32. It emits positive zero for either signed zero. The generated CPU reference performs the same operations for admitted Float32 projection coordinates. Small differences in GPU floating-point division can still affect a sample at a boundary on a different adapter. Compare device bins and brush membership directly when those counts matter.

The default checked operation is `std::links::linked_unit_fraction`. Existing `using bin, selection;` clauses still select the standard normalization. An explicit third helper is optional:

```viz
use std::links::linked_bin;
use std::links::linked_selected;

fn equivalent(offset: f64, span: f64) -> f64
    requires 0.0 <= offset && offset <= span && 0.0 < span
    ensures 0.0 <= result && result <= 1.0
{
    fmin(1.0, fmax(0.0, offset / span))
}
```

Use `using linked_bin, linked_selected, equivalent;` in the chart's link block. The checked lowering accepts the direct quotient and the compatible clamped quotient under the displayed domain contract. Other division expressions and omitted guards are rejected. `viz fields` exposes the accepted choices under `links/normalization`. Use its field hash for a guarded edit. `viz graph` identifies the actual helper and shows the dependency in the data and eligible-device groups. Bin and selection definitions, layout and presentation remain separately keyed.

The synthetic ridge fraction reference uses the generated Float32 path. Its tests compare projected counts with the independent source fixture and optionally with native GPU counts. The transparent Float64 gallery reference keeps its own Float64 projection and layout precision. Ordinary linked draws and brush updates require no coordinate readback.

Run `cargo test --locked -p viz-lang-compiler --test linked_normalization` for guarded source edits and graph changes. Run the same test target in `viz-runtime` for generated CPU boundaries and in `viz-gpu` with `-- --include-ignored` for device histogram and membership parity. The `viz/tests/fraction-reference.mjs` case checks the Wasm ridge path. For paired device costs, use the same rows, adapter and sample count with `examples/bench_linked.rs` on both builds, and compare warm queue-complete measurements separately from explicit inspection.
