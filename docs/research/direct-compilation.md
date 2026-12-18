# Direct compilation and compiler independence

The [standing directive](../../ROADMAP.md#6-direct-compilation-and-compiler-independence) makes the installed `viz` executable the boundary for user work. The distribution can be built with Rust. A chart author can select a supported target without a Rust installation. The [current compiler](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#compiler) and [native roadmap](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#targets) are separate, editable viz-lang diagrams.

## The installed path

| Command | Execution and evidence | Runtime requirement |
| --- | --- | --- |
| `viz check`, `fields`, `graph` | Parse, resolve, type-check and report dependencies. The native proof gate applies where required. | The executable and normal OS libraries. Z3 for solver-backed obligations. |
| [`viz session`](../session.md) | Incremental checks, scalar interpretation, direct module emission, graph queries and guarded evidence reuse over JSON lines. | One local process, plus Z3 when a solver obligation applies. |
| `viz run`, `plot` | Interpret supported functions or produce reference geometry. Contracts and finite arithmetic can reject inputs. | No build tool. Rust-only adapters need an opted-in host. |
| `viz wasm` on a pure function | [Direct scalar emission](../../compiler/src/wasm.rs) with checked traps. A Wasm host can instantiate the module without imports. | A Wasm engine to execute the output. |
| `viz wgsl`, `gpu` | [WGSL](../../compiler/src/kernel.rs) and a [launch module](../../compiler/src/webgpu.rs) with a typed host ABI. A chart passed to `wasm` also uses this host ABI. | Emission needs no GPU. Execution needs the declared GPU imports and a compatible adapter. |
| `viz compute`, `render` | Execute supported kernels and resident graphics through native wgpu. | A compatible device and driver. Report adapter, precision, transfers and queue completion. |
| `viz web`, `web-db` | [Export](../../src/web.rs) a portable HTML document with checked source, inputs and the matching browser runtime embedded. | Open the document in a WebGPU browser. Check source inspection and an explicit warning separately when no device is available. |
| [`viz jit`](../native.md) | Execute a checked numeric function through an included generator. | Host CPU and generator runtime dependencies. |
| [`viz object`](../native.md) | Emit a relocatable ELF object for ARM64 or x86-64. | Linking the resulting object is a separate step. |
| `viz emit` | Generate Rust for projects that choose it. | Rust tools are needed to compile that optional output. |

The HTML exporter never starts Cargo. The default image is built into the executable from `docs/viz.wasm`. A developer can supply a trusted `VIZ_WASM` override. Its Wasm structure and the build identity are checked before export. The `viz-lang.runtime` custom section covers the checker, standard library and runtime sources. It detects incompatible builds. It cannot authenticate an artifact from an untrusted source. Rebuild the site and then the native CLI when this identity changes. The optional repository verification harness (`viz bench`) has its own development dependencies.

## Establish a baseline first

From a checkout, pass an already built executable. The Python and Node commands below are test harnesses. The timing loop does not call a compiler build system.

```sh
python3 bench/standalone.py target/release/viz --isolate --samples 31 --scratch /dev/shm --out target/bench/standalone.json
python3 bench/session.py target/release/viz --isolate --samples 501 --out target/bench/session.json
node bench/direct.mjs docs/viz.wasm 501 > target/bench/direct.json
VIZ_BIN=target/release/viz node viz/tests/standalone.mjs
```

The isolation test uses Linux and bubblewrap. It mounts the executable, system library directories, a device directory and a fresh fixture directory, with a new network namespace. Only `viz` is available on PATH. It checks both the successful operations and contract and type failures. On other systems omit `--isolate` and select a local scratch directory. An empty PATH alone is weaker evidence because absolute build-tool paths can still work. Use `--samples 0` for a correctness run. `--core-only` exists for legacy baselines that cannot export HTML without Cargo. Such a run does not pass the full distribution criterion.

Fresh-process timing runs outside the isolation wrapper. Rotate the command order and keep output storage identical across revisions. Linux memory trials use a separate BusyBox or GNU time invocation so the Python controller's peak does not become the child's memory measurement. The in-process experiment checks every changed value, retained independent definition and affected chart. It times cached checks, novel coefficient edits, direct CPU and GPU emission, first scalar invocation and repeated calls. The GPU compilation measurement ends before adapter selection. A chart proof, shader validation, code generation, a physical GPU run and an image comparison are separate observations. See [Pi measurements](../local-performance.md) and the [residency protocol](../linked-density.md).

The [session benchmark](../../bench/session.py) drives one installed executable through two pipes. Its small canonical edits use the same coefficient sequence as the in-process Wasm benchmark. The two measurements have different boundaries. Native requests include Python JSON and binary transfer in base64. Browser emission includes host compilation of the Wasm module. Test a changed callee, an unrelated change, rejection and recovery, eviction, equal semantic IDs under different names and a stale contract before trusting a cache hit.

## Shared representation and reuse

Retain the [visual graph](../../compiler/src/visual_graph.rs) as the agent-facing explanation of a chart. The [first typed numeric representation](../numeric-ir.md) is shared by an evaluator, direct Wasm and eligible WGSL. General functions and other chart stages still use checked expressions. Attach a resolved root and transitive IDs, source spans, argument and result types, explicit checks, effects and result placement. Preserve expression order, branch laziness and which operation raised a diagnostic. Carry finite-domain, overflow, division, missing-data and precision policies. Represent a contract as an obligation or a checked guard with its evidence.

Use the same validated program for every applicable backend. A target-specific lowering can reject an unsupported operation and identify the offending node. Keep f64 portable CPU operations separate from explicit f32 GPU narrowing. Model buffer ownership, workgroup limits, scheduled dispatches, synchronization and readback at the chart boundary. A new CPU backend must not silently materialize resident columns to evaluate a scalar transform.

Key compiled artifacts by transitive semantic identity, representation version, checker, backend version, ABI, target triple, CPU features, optimization and floating-point settings. A proof additionally depends on its statement, domain and solver model. A resident allocation belongs to a particular device and live revision. Retain the last passing revision when a proposal is rejected. Test unrelated edits, direct edits, a changed callee, a weakened contract, an unsupported operation, a stale cache and a return to an earlier source.

## Compare native candidates

[Cranelift](https://cranelift.dev/) supports AArch64 and x86-64. Its [JIT module](https://docs.rs/cranelift-jit/latest/cranelift_jit/) exposes callable code in memory and its [object module](https://docs.rs/cranelift-object/latest/cranelift_object/) emits relocatable objects. For LLVM, evaluate [ORC LLJIT](https://llvm.org/docs/ORCv2.html) and [target-machine object emission](https://llvm.org/docs/tutorial/MyFirstLanguageFrontend/LangImpl08.html). [LLVM floating-point options](https://llvm.org/docs/LangRef.html#fast-math-flags) can change semantics. Start with strict arithmetic and no reassociation or contraction. Document any later opt-in difference. These references establish candidate interfaces. A speed ranking requires measurements.

1. Freeze the checked input, operation list, ABI, expected outputs and allowed tolerances. Begin with [scale, guard and chart](../../bench/fixtures/standalone.viz). Add dependency chains, a branch, ties, negative zero, overflow, invalid types and a failed requirement before claiming broad parity. Compare interpreter diagnostics with explicit native status and Wasm traps. A trap alone provides less diagnostic detail.
2. Build candidate engines once, outside the timing loop. Pin versions and record CPU, target features, ABI, optimization, thermal state and runtime dependencies. Run the same single-function and batch workloads on each physical architecture. Keep cross-target object inspection separate from host execution.
3. Measure initial setup, frontend, lowering, optimization, machine-code generation, relocation, first call and steady execution separately. Include JIT lookup and executable memory. For AOT include object size, link time, startup and execution as distinct measurements. Use an equivalent optimized native implementation as the throughput reference. Alternate candidate order. Report all raw samples, p50, p95 and peak RSS. Compare both throughput and interactive latency.
4. Accept a path only when its outputs and failures match the declared semantics. Record unsupported operations, drift, compile-time regressions and fallback costs. Reject a faster implementation that changes a required result. Select a default only after publishing comparable ARM64 and x86-64 results.

## Native evidence

Both generators in the [isolated lab](../../tools/cpu-lab/README.md) consume checked `NumericPlan` instructions. The [ARM64 results](../local-performance.md#direct-cpu-experiment-on-arm64) include six independent first compilations and 42 subsequent compilations of each kernel. The candidates met the same frozen arithmetic and failure oracle. JIT compilation favored Cranelift on the Pi. AOT execution favored LLVM over Cranelift in all four small workloads. Each x86-64 object passed format, symbol and repeatability checks. Selecting a default remains open pending physical execution on x86-64 and tests beyond the scalar subset.

The same generators are available through [optional distribution features](../native.md). The [native session driver](../../bench/native_session.py) isolates the installed executable for parity checks, then times first compilation and complete warm requests separately. The [cross-object runner](../../bench/cross_object.py) checks actual emitted x86-64 functions against the frozen binary64 and status oracles under emulation. The [disk cache workload](../../bench/session_cache.py) varies function size and compares recomputation with process-local and cross-process scalar Wasm reuse.

The [Architecture page](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#targets) embeds a reviewed [summary](cpu-arm64.json). The build checks its measured source digest. The [extractor](../../bench/cpu_summary.py) checks run coverage, frozen inputs, checksums, target identity, compiler agreement and repeated objects before calculating percentile values from the raw samples.

## Bootstrap sequence

The first [checked routing decision](../compiler-policy.md) selects a candidate WebGPU route in `.viz`. Its bootstrap checks a closed function once and interprets 48 descriptors. Cross-check the same table with direct Wasm and keep a distinct reference for the intended stage and precision. The policy has no device or solver dependency at startup.

The [finite-result decision](../compiler-policy.md#finite-results-in-the-numeric-plan) feeds ordered arithmetic to direct Wasm and both native generators. Its contract covers 36 descriptors, and a third policy with 54 descriptors carries known zero and unit operands through arithmetic. `npm --prefix viz run test:bootstrap` compares all three policy tables and the exact bytes of their standalone modules across native and Wasm compiler builds. A solver proof about the integer descriptors covers neither IEEE-754 arithmetic nor the installed toolchain. Use the independent boundary cases, negative mutations and paired [code generation benchmark](../../bench/numeric_guard.mjs) for those claims.

Move small deterministic compiler passes into checked `.viz` with an independent reference, differential tests and explicit input bounds. Progress from numerical helpers to lowering decisions, typed transforms and code emission. Keep allocation, validation, executable memory and device access small and auditable. A self-hosting claim requires a bootstrapped compiler that can rebuild itself, reproduce checked identities or explain reproducible differences, and pass the same acceptance matrix in the next generation.

## Frozen numeric comparison

The [four functions](../../bench/fixtures/numeric.viz) use three f64 inputs and one f64 result. Affine arithmetic tests rounding between multiplication and addition. A bounded window exercises both ordered choices. Contrast uses a ratio with a checked denominator. The guarded function has a precondition and a postcondition. The [25 boundary cases](../../bench/fixtures/numeric.json) store decimal values as strings so a host can preserve negative zero, subnormals and the largest finite value. Each rejected case names its expected interpreter diagnostic. A Wasm trap confirms rejection. The richer diagnostic comes from the reference interpreter.

```sh
VIZ_BIN=target/release/viz node bench/numeric.mjs docs/viz.wasm 101 >target/bench/numeric.jsonl
node bench/direct.mjs docs/viz.wasm 501 >target/bench/direct.json
```

For each function, the [portable harness](../../bench/numeric.mjs) checks all boundary cases and 4,096 deterministic, finite calls against an independent reference. It then sums those same calls in order eight times for warmup and once per measured sample. SHA-256 identities in the [frozen outputs](../../bench/fixtures/numeric.expected.json) cover the scalar Wasm bytes and the three eligible kernels’ WGSL text. Review any change with disassembly, validation and execution evidence before revising a digest. A guarded CPU function has no device shader in this workload.

### Raspberry Pi 5 before the common IR

Using [the original emitters](https://github.com/caHaber/viz-lang/commit/e98a26c), Node 26.13.1 on Linux ARM64 and 101 samples, JS to Wasm calls plus summation took the times below. Each run used the same local compiler image and input sequence. The CPU throttle flag was clear at each sampling boundary. The harness records the compiler’s Wasm linear memory separately from process RSS.

| Function | Module bytes | p50 µs per 4,096 | p95 µs per 4,096 |
| --- | ---: | ---: | ---: |
| Affine | 144 | 151.887 | 311.478 |
| Window | 130 | 150.220 | 298.848 |
| Contrast | 194 | 152.294 | 282.422 |
| Guarded | 183 | 151.739 | 311.237 |

On the separate small edit workload, 501 iterations measured 0.094 / 0.160 ms for a warm check, 0.518 / 0.814 ms for an edited check, 0.670 / 1.111 ms from edit to scalar module and 0.799 / 1.266 ms from edit to GPU launch module and shader. These measurements exclude GPU pipeline creation. Compare like-for-like before and after lowering changes. A native call inside one Rust process will have a different host boundary.
