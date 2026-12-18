# Native CPU code from a checked function

The default executable runs scalar functions through the interpreter. Distributors can also include Cranelift, LLVM or both. Each generator consumes the same ordered [numeric plan](numeric-ir.md) used by direct Wasm. The optional paths cover a bounded set of scalar f64 functions on GNU/Linux ARM64 and x86-64. Chart rendering requires WebGPU.

## Use an installed build

Save [numeric.viz](../bench/fixtures/numeric.viz) in an empty directory. With the corresponding generators installed, these commands check the input, inspect one plan, execute in memory and write two relocatable objects.

```sh
viz check numeric.viz
viz ir numeric.viz affine
viz jit cranelift numeric.viz affine '[2,3,4]'
viz jit llvm numeric.viz affine '[2,3,4]'
viz object cranelift numeric.viz affine aarch64-unknown-linux-gnu affine-arm64.o
viz object llvm numeric.viz affine x86_64-unknown-linux-gnu affine-x86.o
```

Both calls should return `result` 10 and `bits` `4024000000000000`. Try `viz jit cranelift numeric.viz guarded '[2,0,1]'` for a failed requirement. An unavailable generator returns `E_NATIVE_UNAVAILABLE`. Object emission accepts only the two Linux targets above and creates a new file. A name collision leaves the original file intact.

The commands generate machine code in the process. They require neither generated Rust source nor a build tool. A build with LLVM opens `libLLVM.so.19.1` the first time a process asks for `llvm`. No other command loads it, so the same executable starts quickly and runs Cranelift on a system without LLVM. If the library is missing or reports a major version other than 19, each `llvm` request returns `E_NATIVE_UNAVAILABLE` with the loader's reason and `viz capabilities` omits `llvm`. Listing capabilities loads the library to read its version. An application that links an object separately needs a compatible linker and entry point. The [ABI and runner](../tools/cpu-lab/README.md) describe the two pointers, status codes and output ownership. A callable JIT entry lives only as long as its owner in this process.

## Keep an agent session open

Use [`viz session`](session.md). First send `check` with the source and use its returned program handle in these requests.

```jsonl
{"op":"jit","program":"HANDLE","name":"affine","backend":"cranelift","args":[2,3,4]}
{"op":"jit","program":"HANDLE","name":"affine","backend":"cranelift","args":[-2,3,4]}
{"op":"object","program":"HANDLE","name":"affine","backend":"llvm","target":"x86_64-unknown-linux-gnu"}
```

The second execution can reuse code compiled for the first. Both operations return `cache.key`, `cache.hit`, the definition ID and generator metadata including target, optimization policy, versions, lowering identity and ABI. A miss includes compilation stage times in nanoseconds. A hit returns `compilation: null`. A session object reply includes base64 bytes, byte count and SHA-256. The CLI writes the bytes to a file.

The process keeps separate least-recently-used lists of up to 16 JIT entries and 16 objects. It skips caching objects over 256 KiB. Machine code is generated only from checked programs. There is no API for importing native code or loading it from the scalar Wasm cache. An unrelated edit can reuse a function. A changed checked dependency, checker, relevant compiler policy, generator or target changes the key. Use the normal floating-point environment. Ordered arithmetic preserves signed zeros and diagnostics for failed contracts, zero divisors and non-finite results.

## Build and test a distribution

These are distributor commands. Run them in the checkout with a current Rust toolchain. To include only Cranelift, use `--features native-cranelift` and the corresponding backend in the test client. Building the LLVM feature needs no LLVM files, and the executable records no load-time dependency on libLLVM. To run `llvm`, the target system needs `libLLVM.so.19.1` with X86 and AArch64 target support where the dynamic loader finds it: the executable's run path, `LD_LIBRARY_PATH`, the loader cache or the system library directories.

```sh
cargo build --locked --release --bin viz --features native-cranelift,native-llvm
readelf -d target/release/viz | grep NEEDED
cargo test --locked --release --features native-cranelift,native-llvm --test capabilities --test session_native --test session_disk
python3 bench/native_session.py target/release/viz --isolate --samples 501 --cold-samples 5 --out target/bench/native-session.json
python3 bench/native_session.py target/release/viz --without-llvm
python3 bench/standalone.py target/release/viz --without-llvm --samples 0
python3 bench/cross_object.py --viz target/release/viz --qemu /usr/bin/qemu-x86_64 --out target/bench/cross-object.json
```

[Isolation](../bench/native_session.py) runs the correctness workload in a Linux bubblewrap filesystem with the executable, fixtures and declared runtime dependencies. It exercises ordered f64 results, adapters for rejected inputs, cache invalidation and object validation. Timed runs use the same binary outside the sandbox. `--without-llvm` mounts only the libraries the executable loads at start, minus libLLVM. There, the session harness runs the Cranelift workload and expects every `llvm` request, in a session and on the command line, to fail with `E_NATIVE_UNAVAILABLE` naming the library. The standalone harness checks, compiles and writes a chart page there. An executable linked to libLLVM cannot start in that sandbox. The session test reads the process memory map to check that libLLVM appears only after the first `llvm` request. A warm JSON request measures more work than a single machine-code call. Keep it separate from the [fixed-batch measurements](local-performance.md#direct-cpu-experiment-on-arm64).

The [cross-target check](../bench/cross_object.py) uses Clang 19, an ELF linker and QEMU user-mode emulation to execute x86-64 objects with a freestanding harness. It checks output bits, error status and an untouched destination on failure. It collects no timings. Selecting a default generator still needs comparable measurements on a physical x86-64 host.
