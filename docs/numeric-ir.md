# Inspect an ordered numeric program

[Trace a kernel](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#ir) runs the local compiler in Wasm. Change the three numbers and follow the value on each arrow. Choose **Try division by zero** to stop at the division. The diagram uses the standard `flow_map` chart on an edge table produced by the compiler. Its inspector reports the instruction, canonical location, value and direct neighbors. A rejected source edit leaves the last checked diagram available. Private inputs are excluded from **Download IR**. An exported SVG includes the displayed values.

Try **Trace finite checks** on the diagram to inspect the [checked guard policy](compiler-policy.md#finite-results-in-the-numeric-plan). An arithmetic plan carries per-operation decisions and the [operand class](compiler-policy.md#operand-classes-through-arithmetic) of each slot, each with the identity of its policy. An [optional native build](native.md) can JIT the function or write a Linux object directly from the same plan.

## Use the installed compiler

The [test program](../bench/fixtures/numeric.viz) includes three kernels and one guarded function. Its contrast calculation is `(sample - background) / (sample + background) * gain`.

```sh
viz ir bench/fixtures/numeric.viz contrast
viz ir bench/fixtures/numeric.viz contrast --run '[3,1,2]'
viz ir bench/fixtures/numeric.viz contrast --trace '[3,-3,2]'
viz ir bench/fixtures/numeric.viz guarded --trace '[2,0,1]'
viz ir bench/fixtures/numeric.viz contrast --flow > target/contrast.json
printf 'use std::charts::flow_map;\n' > target/map.viz
viz plot target/map.viz flow_map target/contrast.json
```

The first call returns the plan. The second returns `1.0`. A failed `--run` exits with the original diagnostic code. The trace is a report, so it returns the executed prefix and its failure as data. The zero denominator stops at slot 6 with `E_TRAP` and no result. The guarded example records the failed comparison and stops with `E_REQUIRES` before evaluating the division. An arity error rejects the request before tracing.

The same queries work in a [persistent session](session.md) and through the browser compiler. In JavaScript use `compiler.ir(source, name)`, `compiler.ir(source, name, args)`, `compiler.irTrace(source, name, args)` and `compiler.irFlow(source, name)`. The last query adds a return node gated by the result and every contract check. The drawing budget is 64 nodes including that return. Longer valid plans remain inspectable as JSON.

## What the IR guarantees

- A checked pure function or kernel has 1–16 f64 arguments, an f64 result and at most 256 instructions. The first subset supports finite literals, parameters, unary minus, addition, subtraction, multiplication, division, `fmin`, `fmax` and single-comparison preconditions and postconditions. Each operation consumes earlier slots and preserves left-to-right evaluation. A comparison either continues or stops the execution.
- The `viz-lang:numeric-ir@1` record includes the checker, resolved definition identity, parameters, effects, the canonical source, typed operations, result slot and source locations. Each slot is an index in `steps`. Read its matching location in `locations`. Lines and UTF-8 byte columns start at one in the included source. Clause indices start at zero. Names and whitespace in the original file can have different offsets.
- Only a checked program or an immutable checker checkpoint can create an executable plan. The JSON projection is for review. Invalid source still fails ordinary verification. A valid program outside this subset returns `E_IR_SUBSET` on inspection. Branches, general calls, effects, integers and richer contracts keep their existing backend support.
- The [reference evaluator](../compiler/src/numeric_ir/inspect.rs) rejects non-finite inputs and results, including signed zero denominators. Both ordered choices preserve the first operand on ties. Status zero means success. Codes 1–16 identify a non-finite argument. The first status for slot `i` is `17 + 2*i` and identifies an arithmetic or contract failure. The next code identifies division by zero. The plan can recover the matching diagnostic and location from a valid status.
- [Direct Wasm](../compiler/src/wasm.rs) consumes the instruction order with a stack and emits import-free f64 modules with traps. [WGSL](../compiler/src/gpu.rs) uses the same operations in eligible floating-point helpers, with bounded f32 inputs and fallback guards. The device route still rejects f64 contracts. Table layout, device placement, ownership and synchronization remain in their existing chart plans.

## Verification

```sh
cargo test --locked -p viz-lang-compiler --test numeric_ir
cargo test --locked -p viz-lang-compiler --lib numeric_ir -- --include-ignored
cargo test --locked --test session
VIZ_BIN=target/debug/viz node viz/tests/run.mjs numeric-ir diagram-parity architecture
```

[The baseline](research/direct-compilation.md#frozen-numeric-comparison) fixes 25 cases and four scalar Wasm digests. The three eligible shader digests and all four Wasm digests matched after sharing the lowering. For each function a separate 4,096-call sequence matched the reference sum. These checks do not run the shader on a GPU.

With the same Pi, Node version, sample counts and compiler workloads as the baseline, p50 / p95 times for the four batches were 150.240 / 311.221 µs for affine, 150.944 / 292.296 µs for window, 152.555 / 307.833 µs for contrast and 151.777 / 285.777 µs for guarded. The 501-edit experiment measured 0.095 / 0.173 ms for a warm check, 0.521 / 0.828 ms for an edit, 0.675 / 1.159 ms from edit to CPU Wasm and 0.796 / 1.336 ms from edit to the GPU launch module and shader. The small median differences provide no evidence of a general speed advantage. The primary result is a shared, inspectable instruction sequence.
