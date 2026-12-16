# Native GPU conformance

Runs generated viz-lang WGSL on a real native WebGPU adapter and compares mapped readback with the viz-lang CPU projector. On macOS this requests the Metal backend and rejects non-Metal adapters. No software adapter is accepted. It checks integer status `1` (valid), `0` (filtered), and `-1` (retry) where applicable, including mixed valid and retry lanes. Proof eligible fixtures pass `chart_gate`; kernels with proof obligations also generate and validate a native receipt.

Run from the repository root:

```sh
VIZ_Z3="$PWD/target/solver/bin/z3" CARGO_TARGET_DIR="$PWD/target/conformance" \
  cargo test --manifest-path tools/gpu-conformance/Cargo.toml -- --nocapture
```

The crate owns its Cargo workspace and lockfile, so it stays outside the default workspace. It compares all 60,001 admissible latency inputs exactly in chunks of at most 50,000 rows, and compares representative terrain outputs within `2e-4` absolute error. Selected unbounded arithmetic inputs run through `gpu_kernel` directly to exercise overflow and retry guards; those cases are not treated as proof eligible. GPU output is a projection optimization and does not establish viz-lang contracts. Adapter availability, backend, and device limits vary by machine.

The integer histogram fixture compares representative bin assignments exactly, including shared edges, a partial final bin, a constant domain, and the maximum admissible span. It also checks retry statuses for invalid rows mixed with valid rows.
