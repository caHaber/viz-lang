use serde_json::json;
use std::process::Command;
use viz_lang_compiler::{emit_scalar_wasm, run, stdlib};

fn check_cases<const N: usize>(module: &str, name: &str, cases: &[([f64; N], Option<f64>)]) {
    let program = stdlib::linked(module, name).unwrap();
    let vector = |value: f64| format!("{:016x}", value.to_bits());
    let mut wasm_cases = Vec::new();
    for &(args, expected) in cases {
        // JSON cannot represent non-finite numbers. The interpreter rejects
        // their null representation while the scalar Wasm ABI receives raw bits.
        let actual = run(
            &program,
            name,
            args.into_iter().map(|arg| json!(arg)).collect(),
        );
        let result = if let Some(expected) = expected {
            let value = actual.unwrap_or_else(|error| panic!("{name}{args:?}: {error:?}"));
            let value = value.as_f64().unwrap();
            assert_eq!(value, expected, "{name}{args:?}");
            Some(vector(value))
        } else {
            let error = actual.expect_err("expected interpreter rejection");
            let code = if args.iter().all(|arg| arg.is_finite()) {
                "E_REQUIRES"
            } else {
                "E_ARG"
            };
            assert_eq!(error.code, code, "{name}{args:?}");
            None
        };
        wasm_cases.push((args.map(vector).to_vec(), result));
    }

    let bytes = emit_scalar_wasm(&program, &[name.into()]).unwrap();
    let module = bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let script = r#"
const module = new WebAssembly.Module(Buffer.from(process.argv[1], "hex"));
const name = process.argv[2];
const fn = new WebAssembly.Instance(module).exports[name];
const data = new DataView(new ArrayBuffer(8));
function decode(hex) {
    data.setBigUint64(0, BigInt("0x" + hex));
    return data.getFloat64(0);
}
for (const [bits, expected] of JSON.parse(process.argv[3])) {
    const args = bits.map(decode);
    let actual = null;
    try {
        data.setFloat64(0, fn(...args));
        actual = data.getBigUint64(0).toString(16).padStart(16, "0");
    } catch (error) {
        if (!(error instanceof WebAssembly.RuntimeError)) throw error;
    }
    if (actual !== expected) throw new Error(`${name}(${bits}) returned ${actual}; expected ${expected}`);
}
"#;
    let output = Command::new("node")
        .args([
            "-e",
            script,
            &module,
            name,
            &serde_json::to_string(&wasm_cases).unwrap(),
        ])
        .output()
        .expect("Node.js is required for WebAssembly parity tests");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn axis_fraction_clamps_before_extreme_subtraction_and_handles_constant_domains() {
    let max = f64::MAX;
    let tiny = f64::from_bits(1);
    check_cases(
        "viz",
        "axis_fraction",
        &[
            ([0.0, 0.0, 10.0], Some(0.0)),
            ([-0.0, 0.0, 10.0], Some(0.0)),
            ([10.0, 0.0, 10.0], Some(1.0)),
            ([2.5, -5.0, 5.0], Some(0.75)),
            ([0.0, -0.0, 0.0], Some(0.5)),
            ([-max, 1.0, 1.0], Some(0.5)),
            ([-max, -max, max], Some(0.0)),
            ([-0.0, -max, max], Some(0.5)),
            ([max, -max, max], Some(1.0)),
            ([max, -max, -1.0], Some(1.0)),
            ([-max, max / 2.0, max], Some(0.0)),
            ([tiny, 0.0, 2.0 * tiny], Some(0.5)),
            ([0.0, 1.0, -1.0], None),
            ([f64::NAN, 0.0, 1.0], None),
            ([0.0, f64::NEG_INFINITY, 1.0], None),
            ([0.0, 0.0, f64::INFINITY], None),
        ],
    );
}

#[test]
fn histogram_slot_counts_closed_endpoints_and_snaps_decimal_boundaries() {
    let max = f64::MAX;
    check_cases(
        "stats",
        "histogram_slot",
        &[
            ([-0.0, 0.0, 1.0, 10.0], Some(0.0)),
            ([1.0, 0.0, 1.0, 10.0], Some(9.0)),
            ([1.0, 0.0, 1.0, 200.0], Some(199.0)),
            ([1.0, 0.0, 1.0, 1.0], Some(0.0)),
            ([0.3f64.next_down(), 0.0, 1.0, 10.0], Some(3.0)),
            ([0.3f64.next_up(), 0.0, 1.0, 10.0], Some(3.0)),
            ([0.3 - 1e-12, 0.0, 1.0, 10.0], Some(2.0)),
            ([0.7, 0.0, 0.8, 8.0], Some(7.0)),
            ([-0.0, -0.0, 0.0, 200.0], Some(0.0)),
            ([1.0, 1.0, 1.0, 10.0], Some(0.0)),
            ([-max, -max, max, 10.0], Some(0.0)),
            ([0.0, -max, max, 10.0], Some(5.0)),
            ([max, -max, max, 10.0], Some(9.0)),
            ([0.0, 1.0, 0.0, 10.0], None),
            ([0.0, 0.0, 1.0, 0.0], None),
            ([0.0, 0.0, 1.0, 201.0], None),
            ([0.0, 0.0, 1.0, 2.5], None),
            ([1.0, 1.0, 1.0, 0.0], None),
            ([0.0, 0.0, 1.0, f64::INFINITY], None),
        ],
    );
}

#[test]
fn spatial_tick_step_uses_ninety_percent_threshold_and_checked_multiplication() {
    let tiny = f64::from_bits(1);
    check_cases(
        "stats",
        "spatial_tick_step",
        &[
            ([10.0, 9.0], Some(9.0)),
            ([10.0, 9.0f64.next_down()], Some(9.0f64.next_down() * 2.0)),
            ([2.2, 1.0], Some(2.0)),
            ([2.5, 1.0], Some(2.5)),
            ([4.0, 1.0], Some(5.0)),
            ([8.0, 1.0], Some(10.0)),
            ([20.0, 1.0], Some(20.0)),
            ([1.0, -0.0], Some(1.0)),
            ([tiny, 0.0], Some(tiny)),
            ([f64::MAX, f64::MAX], Some(f64::MAX)),
            ([f64::MAX, 1e308], Some(0.0)),
            ([0.0, 1.0], None),
            ([-0.0, 1.0], None),
            ([-1.0, 1.0], None),
            ([1.0, -1.0], None),
            ([f64::INFINITY, 1.0], None),
            ([1.0, f64::NAN], None),
        ],
    );
}
