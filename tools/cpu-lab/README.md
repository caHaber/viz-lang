# Direct CPU code generation experiment

This isolated Cargo workspace compares two generators for the [checked numeric plan](../../docs/numeric-ir.md). The default `viz` distribution has no dependency on either generator. [Optional distribution features](../../docs/native.md) link these same generators into the CLI and JSON session. The lab accepts source files, runs the ordinary parser and checker, and emits code only for a supported plan. It has no facility to execute caller-supplied machine code.

## Build and exercise the lab

Run from the repository root on GNU/Linux ARM64 or x86-64. The comparison requires the Rust bootstrap toolchain, the LLVM 19 shared library `libLLVM.so.19.1` with both AArch64 and X86 targets, `llvm-config`, a C compiler, Python 3.11 or later and GNU readelf. Building needs no LLVM headers or libraries: the `llvm` feature opens `libLLVM.so.19.1` through the dynamic loader at the first `llvm` request, checks that it reports LLVM 19 and keeps it open for the rest of the process. Without the library, `llvm` requests fail with the loader's reason and `cranelift` still works. Adjust the driver's `--llvm-config` to match the installation.

```sh
export CARGO_TARGET_DIR="$PWD/target/cpu-lab"
cargo build --release --locked --manifest-path tools/cpu-lab/Cargo.toml
cargo test --release --locked --manifest-path tools/cpu-lab/Cargo.toml
python3 -m unittest discover -s bench/tests
lab=target/cpu-lab/release/viz-cpu-lab
"$lab" run cranelift bench/fixtures/numeric.viz affine '[2,3,4]'
"$lab" run llvm bench/fixtures/numeric.viz affine '[2,3,4]'
"$lab" object llvm bench/fixtures/numeric.viz window x86_64-unknown-linux-gnu target/window.o 5
python3 bench/cpu_lab.py --rounds 6 --samples 31 --compiles 7 --out target/bench/cpu-native.json
python3 bench/cpu_summary.py target/bench/cpu-native.json --out target/bench/summary.json
```

The two `run` examples must return 10 with bits `4024000000000000`. For a negative check, run `guarded` with `[2,0,4]` on both engines and expect `E_REQUIRES`. An object path must be new. The last argument requests repeated compilations to check deterministic bytes in the same process. Objects are relocatable ELF files, each exporting a single entry named `viz_entry`. The AOT measurement links each object separately with the same precompiled [C runner](runner.c). A normal JIT invocation of the prebuilt lab requires neither the C compiler nor an external build.

## Numerics and ownership

The native ABI is `uint32_t viz_entry(const double *input, double *output)`. The caller supplies exactly the plan's argument count in contiguous finite-capable IEEE binary64 slots and a separate writable result. Status zero writes the result. On a nonzero status the result must remain untouched. The producing plan maps statuses to invalid parameters, arithmetic failures or failed guards, including the particular clause. Ordered operations preserve the left operand on a min/max tie, signed zero, subnormal values and the first failure. Multiplication and addition round separately.

The lab keeps the JIT owner alive for the entire call. The small unsafe boundary consists of the code generator interfaces, including the [table of LLVM C functions](src/libllvm.rs) resolved from the loaded library, the generated entry address and the typed invocation. Validation, argument counts and diagnostics remain in Rust. The experiment assumes the normal host floating-point environment.

## Measurement boundaries

- Both generators target the generic baseline of the named architecture. Cranelift uses its speed policy. LLVM verifies the lowered module, runs its O2 pipeline and emits an object. LLJIT links that object in memory. Compare end-to-end compile times because the internal stage boundaries differ.
- The driver alternates generator order and rotates a [handwritten C control](baseline.c) through the three AOT positions. The control uses identical guards and status codes. It checks the frozen results, error codes, non-finite inputs, sentinel outputs, workloads and object identities before accepting a report. The repeated compile lane constructs fresh generator state in an already running process. An object hash match is a reproducibility check for that toolchain and target.
- The first invocation is separate from repeated batches. Each sample includes 4,096 scalar calls, status accumulation and checksum work. JIT uses an indirect Rust call. AOT uses a direct call from C. Compare engines within each call mode.
- Process peak memory includes loaded libraries. Review the in-process VmHWM samples separately from the launcher’s wait4 peak, which can include memory inherited before exec. Both JIT engines are present in the same executable, but a process maps libLLVM only after its first `llvm` request, so a Cranelift process's peak excludes the library. The [checked summary](../../docs/research/cpu-arm64.json) was recorded while libLLVM was linked at load time, so its Cranelift peaks include it. The recorded compiler, link and runner processes have different lifetimes. Keep the binary, lockfile and fixture hashes with results.
- Foreign objects are inspected for ELF class, machine and symbols. Only host objects are linked and executed. Repeat the entire experiment on physical machines of both architectures before selecting a native backend.

See [direct compilation](../../docs/research/direct-compilation.md) for the acceptance criteria and [the frozen fixtures](../../bench/fixtures/numeric.viz) for the exact arithmetic.
