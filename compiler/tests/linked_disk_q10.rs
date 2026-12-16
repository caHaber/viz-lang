use serde_json::json;
use std::process::Command;
use viz_lang_compiler::{emit_scalar_wasm, parse, prove::prove, run, stdlib};

const NAME: &str = "linked_unit_disk_q10";

fn oracle(u: i64, v: i64) -> bool {
    let (u, v) = (i128::from(u), i128::from(v));
    u.pow(2) + v.pow(2) <= 1024i128.pow(2)
}

#[test]
fn dyadic_float_predecessor_agrees_with_integer_oracle_entire_q10_lattice() {
    for u in -1024..=1024 {
        let x32 = u as f32 / 1024.0;
        let x64 = u as f64 / 1024.0;
        for v in -1024..=1024 {
            let y32 = v as f32 / 1024.0;
            let y64 = v as f64 / 1024.0;
            let expected = oracle(u, v);
            assert_eq!((x32 * x32 + y32 * y32) <= 1.0, expected, "{u}, {v}");
            assert_eq!((x64 * x64 + y64 * y64) <= 1.0, expected, "{u}, {v}");
        }
    }
}

#[test]
fn production_definition_matches_the_integer_oracle_and_guards_the_domain() {
    let program = stdlib::linked("links", NAME).unwrap();
    let vectors = [
        [0, 0],
        [-1024, 0],
        [1024, 0],
        [0, -1024],
        [0, 1024],
        [1024, 1],
        [-1024, -1024],
        [614, 819],
        [614, 820],
        [-819, 614],
        [-820, 614],
    ];
    let invalid = [[-1025, 0], [0, 1025], [i64::MIN, 0], [0, i64::MAX]];
    let mut wasm_cases = Vec::new();
    for [u, v] in vectors {
        let expected = oracle(u, v);
        assert_eq!(
            run(&program, NAME, vec![json!(u), json!(v)]).unwrap(),
            json!(expected)
        );
        wasm_cases.push(([u.to_string(), v.to_string()], Some(expected)));
    }
    for [u, v] in invalid {
        assert_eq!(
            run(&program, NAME, vec![json!(u), json!(v)])
                .unwrap_err()
                .code,
            "E_REQUIRES"
        );
        wasm_cases.push(([u.to_string(), v.to_string()], None));
    }
    let module = emit_scalar_wasm(&program, &[NAME.into()]).unwrap();
    let hex = module
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let script = r#"
const compiled = new WebAssembly.Module(Buffer.from(process.argv[1], "hex"));
const disk = new WebAssembly.Instance(compiled).exports.linked_unit_disk_q10;
for (const [[x, y], expected] of JSON.parse(process.argv[2])) {
    let actual = null;
    try { actual = disk(BigInt(x), BigInt(y)) === 1; }
    catch (error) {
        if (!(error instanceof WebAssembly.RuntimeError)) throw error;
    }
    if (actual !== expected) throw Error(`${x}, ${y}: expected ${expected}, got ${actual}`);
}
"#;
    let output = Command::new("node")
        .args([
            "-e",
            script,
            &hex,
            &serde_json::to_string(&wasm_cases).unwrap(),
        ])
        .output()
        .expect("Node.js is required for scalar Wasm parity tests");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
#[ignore = "requires a local z3 executable"]
fn z3_proves_the_production_guarded_disk_and_detects_open_boundary() {
    let program = stdlib::linked("links", NAME).unwrap();
    let proof = prove(&program, NAME).unwrap();
    assert_eq!(proof["status"], "proved");
    assert_eq!(proof["postconditions"], 2);
    assert_eq!(proof["preconditions_satisfiable"], true);
    let original = include_str!("../std/links.viz");
    let open = original.replace("<= 1048576", "< 1048576");
    let error = prove(&parse(&open).unwrap(), NAME).unwrap_err();
    assert_eq!(error.code, "E_COUNTEREXAMPLE");
    let [u, v]: [i64; 2] =
        serde_json::from_value(error.details.unwrap()["arguments"].clone()).unwrap();
    assert!(oracle(u, v));
    assert_eq!(i128::from(u).pow(2) + i128::from(v).pow(2), 1024i128.pow(2));
}
