# A compiler decision written in viz-lang

The bootstrap compiler calls [`std::compiler::gpu_lowering`](../compiler/std/compiler.viz) to choose a candidate GPU stage and precision. Open [Architecture → Compiler](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#compiler) and expand **Inspect GPU routing**. Choose a checked example to see its input flags, the policy result, and the actual compiler decision. The page executes the policy through the interpreter and a directly emitted scalar Wasm module. The diagram itself requires WebGPU.

The mixed-column example illustrates why both decisions matter. The policy selects a float projection. Shader lowering rejects the expression with `E_GPU_SUBSET`. An exact integer kernel can also have a valid shader while its dispatch still needs proof.

## Try it from the checkout

```sh
src=compiler/std/compiler.viz
viz fields "$src" gpu_lowering
viz run "$src" gpu_lowering '[2,false,true,true,false]'
viz graph bench/fixtures/numeric.viz affine
```

The call returns `7` for a chart with grouped summaries and explicit GPU computation. The graph of the example kernel records the selected policy under `dependency_groups.eligible_device.definitions["std::compiler::gpu_lowering"]`. Eligible kernel plans also give its identity in `nodes["backend/kernel"].metadata.lowering_policy_id`.

## Descriptor contract

The host classifies the body as 0 for another definition, 1 for a kernel or 2 for a chart. The next four arguments indicate an interaction declaration, a summary, an explicit `compute gpu` request and whether every parameter is an integer. The policy defines every combination, including descriptors that current source syntax cannot produce. Within each body class the first matching rule applies.

| Body | Condition | Code | Candidate or diagnostic |
| --- | --- | --- | --- |
| Other | Always | 0 | `E_CHART` |
| Kernel | All integer | 3 | Map in i32 |
| Kernel | Otherwise | 4 | Map in f32 |
| Chart | Interactive | 1 | `E_GPU_PRECISION` for materialized interaction |
| Chart | Explicit GPU and summary | 7 | Reduction in f32 |
| Chart | All integer | 5 | Projection in i32 |
| Chart | Explicit GPU | 6 | Projection in f32 |
| Chart | Otherwise | 2 | `E_GPU_PRECISION` for reference arithmetic |

This policy concerns computation. The browser uses WebGPU for every live plot, including plots with positions computed by Wasm. Without a device the page shows an error and stops drawing.

## Bootstrap and trust

On first use the [Rust loader](../compiler/src/kernel/lowering.rs) resolves a sealed, pure function from the bundled library. It checks the exact signature, excludes callees and external requirements, checks the function, and interprets all 48 inputs once. A process or compiler instance reuses the immutable table. This path needs no solver, generated policy, GPU, Cargo invocation or user-supplied module. Editing an imported copy changes the local function only.

The policy's semantic ID participates in the device group, portable GPU check, kernel ID and WebGPU session artifact key. It does not enter the data, layout or presentation groups. A user function with the same short name cannot substitute for the bundled policy. Rust still extracts descriptors, checks types and supported operations, generates shaders, validates WGSL, gates dispatch and schedules the device.

## Reproduce the table

The [frozen record](../bench/fixtures/gpu-lowering.json) gives the symbol, semantic policy ID, descriptor order and hashes of the emitted scalar Wasm and table. The three 16-byte rows correspond to body classes 0, 1 and 2. Within each row, bit 0 selects interaction, bit 1 summary, bit 2 explicit GPU and bit 3 all-integer parameters.

The test uses the bundled compiler to interpret the policy and emit Wasm. With `VIZ_BIN`, it also asks the native tool for every result and the entire module. Each route must agree before the harness emits any evidence. Compare fresh output with the reviewed fixture as an independent step.

```sh
VIZ_BIN=target/debug/viz node viz/tests/compiler-policy.mjs --emit >target/policy.json
cmp target/policy.json bench/fixtures/gpu-lowering.json
```

Ordinary test runs verify the checked-in evidence and reject stale IDs, reordered flags, a stale module hash and altered output bytes. No production compiler reads the record. This detects drift in one checked compiler function. Rebuilding the complete compiler with itself remains a separate milestone.

## Evidence

- An independent Rust decision tree in the [loader tests](../compiler/src/kernel/lowering.rs) checks all 48 inputs. The [compiler tests](../compiler/tests/gpu_lowering_policy.rs) check real stage, precision, proof and rejection paths. A mutation changes the policy identity even when the output table is equal.
- The [Wasm test](../viz/tests/compiler-policy.mjs) compares all descriptors, rejects invalid body codes, tries a guarded edit and compares the graph with the native compiler when `VIZ_BIN` is set. The [browser test](../viz/tests/policy.mjs) exercises nine presets and checks for unintended compute work and buffer maps.
- With Z3 available, `viz prove compiler/std/compiler.viz gpu_lowering` checks the declared result range. A deliberately invalid replacement of the reduction code must yield a counterexample. Agreement with the intended routing rules is tested independently.

```sh
cargo test --locked -p viz-lang-compiler --lib kernel::lowering
cargo test --locked -p viz-lang-compiler --test gpu_lowering_policy -- --include-ignored
npm --prefix viz run build
cargo build --locked --bin viz
VIZ_BIN=target/debug/viz node viz/tests/compiler-policy.mjs
node viz/tests/policy.mjs
```
