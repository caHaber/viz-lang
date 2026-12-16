use serde_json::json;
use std::process::Command;
use viz_lang_compiler::{emit_scalar_wasm, parse, run};

const KERNEL: &str = "histogram_bin_i64";

#[test]
fn integer_histogram_runtime_and_wasm_match_reference() {
    let program = parse("use std::stats::histogram_bin_i64;").unwrap();
    let wasm = emit_scalar_wasm(&program, &[KERNEL.to_owned()]).unwrap();
    let mut valid = Vec::new();
    // Enumerate each half-open bin, closing the last bin at the domain maximum.
    for low in -4..=4 {
        for high in low..=4 {
            for width in 1..=10 {
                for x in low..=high {
                    let mut bin = 0;
                    let mut end = low + width;
                    while x >= end && end < high {
                        bin += 1;
                        end += width;
                    }
                    valid.push(([x, low, high, width], bin));
                }
            }
        }
    }
    valid.extend([
        ([-1_000_000_000, -1_000_000_000, 1_000_000_000, 1], 0),
        ([0, -1_000_000_000, 1_000_000_000, 1], 1_000_000_000),
        (
            [1_000_000_000, -1_000_000_000, 1_000_000_000, 1],
            1_999_999_999,
        ),
        (
            [1_000_000_000, -1_000_000_000, 1_000_000_000, 1_000_000_000],
            1,
        ),
    ]);
    let invalid = [
        [0, 1, 0, 1],
        [-1, 0, 4, 1],
        [5, 0, 4, 1],
        [1, 0, 4, 0],
        [1, 0, 4, -1],
        [1, 0, 4, 1_000_000_001],
        [0, i64::MIN, i64::MAX, 1],
        [i64::MIN, 0, 4, 1],
        [i64::MAX, 0, 4, 1],
        [0, 0, 4, i64::MAX],
        [0, -1_000_000_001, 0, 1],
        [0, 0, 1_000_000_001, 1],
    ];

    for (args, bin) in &valid {
        assert_eq!(
            run(&program, KERNEL, args.map(|n| json!(n)).to_vec()).unwrap(),
            json!(bin),
            "{args:?}"
        );
    }
    for args in invalid {
        assert_eq!(
            run(&program, KERNEL, args.map(|n| json!(n)).to_vec())
                .unwrap_err()
                .code,
            "E_REQUIRES",
            "{args:?}"
        );
    }

    let hex = wasm.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let cases = valid
        .iter()
        .map(|(args, bin)| json!([args.map(|n| n.to_string()), bin]))
        .chain(
            invalid
                .iter()
                .map(|args| json!([args.map(|n| n.to_string()), null])),
        )
        .collect::<Vec<_>>();
    let output = Command::new("node")
        .args([
            "-e",
            r#"
const moduleBytes = Buffer.from(process.argv[1], 'hex');
const {histogram_bin_i64} = new WebAssembly.Instance(new WebAssembly.Module(moduleBytes)).exports;
for (const [args, expected] of JSON.parse(process.argv[2])) {
    let actual = null;
    try { actual = Number(histogram_bin_i64(...args.map(BigInt))); }
    catch (err) { if (!(err instanceof WebAssembly.RuntimeError)) throw err; }
    if (actual !== expected) throw new Error(`${args}: ${actual} != ${expected}`);
}
"#,
            &hex,
            &serde_json::to_string(&cases).unwrap(),
        ])
        .output()
        .expect("Node.js is required for WebAssembly parity tests");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
