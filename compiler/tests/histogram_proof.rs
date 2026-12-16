use viz_lang_compiler::{
    Precision, Stage, gpu_kernel, parse,
    prove::{chart_gate, prove},
    verify,
    webgpu::validate_wgsl,
};

const BIN: &str = "histogram_bin_i64";

#[test]
#[ignore = "requires a local z3 executable"]
fn integer_histogram_proof_rejects_wrong_upper_endpoint() {
    let program = parse("use std::stats::histogram_bin_i64;").unwrap();
    let checked = verify(&program).unwrap();
    let evidence = chart_gate(&program, &checked.facts, &()).unwrap();
    let kernel = gpu_kernel(&program, &checked.facts, BIN).unwrap();
    assert_eq!(kernel.stage, Stage::Map);
    assert_eq!(kernel.precision, Precision::I32);
    validate_wgsl(&kernel).unwrap();
    let receipt = kernel
        .receipt(&program, &checked.facts, &evidence)
        .unwrap()
        .unwrap();
    assert!(receipt.proved.contains_key(BIN));
    assert!(kernel.accepts(&program, &checked.facts, &receipt));

    let std = include_str!("../std/stats.viz");
    let broken = std.replace("(high - low - 1) / width", "(high - low) / width");
    assert_ne!(broken, std, "mutation must change the implementation");
    let broken = parse(&broken).unwrap();
    let error = prove(&broken, BIN).unwrap_err();
    assert_eq!(error.code, "E_COUNTEREXAMPLE");
    let args: [i64; 4] =
        serde_json::from_value(error.details.unwrap()["arguments"].clone()).unwrap();
    let [x, low, high, width] = args;
    assert_eq!(x, high);
    assert!(high > low);
    assert_eq!((high - low) % width, 0);
}
