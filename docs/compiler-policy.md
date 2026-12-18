# Compiler decisions written in viz-lang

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

## Finite results in the numeric plan

The [second policy](../compiler/std/compiler.viz) consumes a descriptor for each binary arithmetic instruction in the [numeric plan](numeric-ir.md). On the [IR page](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#ir), choose **Trace finite checks**. Multiplying a finite value by two may overflow. Dividing the resulting finite intermediate by −1 cannot overflow. Both operations still execute, including any sign change on zero.

The descriptor has three integers. Operations 0–3 mean addition, subtraction, multiplication and division. Operand 0 denotes a general finite value. Class 1 denotes either literal signed zero. Class 2 denotes a literal +1 or −1. Arguments start in the general class, and the [operand-class policy](#operand-classes-through-arithmetic) carries a known zero or unit through earlier arithmetic. The policy returns true when code generation should keep the finite-result test.

| Operation | Omission condition |
| --- | --- |
| Addition or subtraction | Either operand is a literal zero |
| Multiplication | Either operand is literal zero or a unit |
| Division | The divisor is a literal unit |

The [loader](../compiler/src/numeric_ir/guard.rs) resolves the sealed function once, checks its signature, evaluates all 36 cases and compares them with an independent Rust rule. A divergent table fails closed. The integer solver checks that the implementation satisfies the descriptor contract. It makes no proof about floating-point arithmetic. The strict interpreter, Wasm and native differential tests exercise overflow, subnormals, signed zero and first failures separately.

Each `finite_guards.operations` entry in `viz ir` names the slot, the operand classes and the decision. The section also identifies the function and its definition ID. The policy controls a single result test. Operand evaluation, arithmetic, zero-divisor checks, argument validation and contracts retain their order. The WGSL path keeps its own precision and checks. The [native generators](native.md) receive the same immutable plan used for inspection.

```sh
viz prove compiler/std/compiler.viz numeric_guard
cargo test --locked -p viz-lang-compiler --lib numeric_ir::guard -- --include-ignored
cargo test --locked -p viz-lang-compiler --test numeric_guard
VIZ_BIN=target/debug/viz node viz/tests/numeric-guard.mjs
node bench/numeric_guard.mjs --before target/baseline/viz.wasm --after target/viz/viz.wasm --samples 51 --out target/bench/numeric-guard.json
```

Save the earlier image before rebuilding. The [paired benchmark](../bench/numeric_guard.mjs) alternates the two compilers on the same definitions. It records check, emit, fresh compilation and repeated execution separately. Preserve the full timing samples locally. Never infer a general speedup from the number of omitted instructions alone.

## Operand classes through arithmetic

The [third policy](../compiler/std/compiler.viz), `numeric_class`, gives the class of an arithmetic result after the operation succeeds with a finite value. Its descriptor uses the four operations above plus ordered minimum (4) and maximum (5), with the same three operand classes. Multiplying a finite value by a literal zero yields a zero, so a later addition of that result needs no finite-result test. Negation keeps the class of its operand. The classes track exact zero and absolute unit, never their sign.

The [loader](../compiler/src/numeric_ir/class.rs) evaluates all 54 descriptors once and compares them with an independent Rust rule. A divergent table fails closed. `viz ir` reports the class of each slot in `operand_classes`, beside `finite_guards`, with the identity of each policy. Artifact keys include both numeric policies whenever a definition in the closure lowers arithmetic.

```sh
viz prove compiler/std/compiler.viz numeric_class
cargo test --locked -p viz-lang-compiler --lib numeric_ir::class -- --include-ignored
```

## Reproduce all three decisions

The [bootstrap test](../viz/tests/compiler-bootstrap.mjs) asks two builds of the bootstrap compiler to use their own installed policies. It reads the checked source and its canonical form, imports each function from the standard library and emits an independent scalar Wasm module for each. For each policy, all of these inputs must produce identical module bytes across the native executable and the compiler running in Wasm.

The two interpreters and the generated modules must reproduce every entry from independent rules in the harness. Invalid descriptors must fail the precondition or trap. A guarded local draft demonstrates why a user definition cannot replace a sealed decision. The test also checks a stale draft, a type error and unchanged dependent output. The Rust loaders and their independent rules are still trusted. This tests three decisions in the compiler. Rust continues to implement the parser, type checker and code emitters.

Run these commands in the checkout. The test uses the debug executable and the freshly built browser compiler. Set `VIZ_BIN` and `VIZ_WASM` to compare other builds.

```sh
cargo build --locked --bin viz
npm --prefix viz run build
npm --prefix viz run test:bootstrap
```

The reviewed [manifest](../bench/fixtures/compiler-bootstrap.json) records the checker, canonical source digest, semantic identities, descriptor order, exact tables and module hashes. When an intentional change alters the record, write the candidate to a fresh path and inspect the diff. Preserve the failed comparison until you can account for each difference.

```sh
node viz/tests/compiler-bootstrap.mjs --write target/candidate-bootstrap.json
diff -u bench/fixtures/compiler-bootstrap.json target/candidate-bootstrap.json
```
