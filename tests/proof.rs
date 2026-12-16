use serde_json::json;
use viz_lang::prove::{prove, smt};
use viz_lang_compiler::parse;

#[test]
fn smt_has_both_queries_and_rejects_opaque_code() {
    let p = parse(include_str!("../examples/direct/volume.viz")).unwrap();
    let script = smt(&p, "pure_volume").unwrap();
    assert_eq!(script.matches("(check-sat)").count(), 2);
    assert!(script.contains("9223372036854775807"));
    assert_eq!(smt(&p, "volume").unwrap_err().code, "E_PROOF_SUBSET");
    let p = parse("fn s()->bool { \"a\" == \"a\" }").unwrap();
    assert_eq!(smt(&p, "s").unwrap_err().code, "E_PROOF_SUBSET");
}

// Run with VIZ_Z3 or z3 on PATH. Plain cargo test stays dependency-free.
#[test]
#[ignore = "requires a local z3 executable"]
fn scalar_contracts_coverage_and_counterexamples() {
    for (src, name) in [
        (include_str!("../examples/direct/volume.viz"), "pure_volume"),
        (
            include_str!("../examples/migration/pricing.viz"),
            "discount",
        ),
        ("fn f(x:i64)->bool ensures result { x==0 || 1/x<=1 }", "f"),
        (
            "fn f(x:i64)->i64 requires x!=0 requires 9/x>=0 ensures result>=0 {9/x}",
            "f",
        ),
        (
            "fn f(x:i64)->i64 requires x>=-100 requires x<=100 ensures result==x { (x / -7)*-7 + x % -7 }",
            "f",
        ),
        (
            "fn f(x:i64)->i64 requires x==-7 ensures result == -2 {x/3}",
            "f",
        ),
        (
            "fn f(x:i64)->i64 requires x==-7 ensures result == -1 {x%3}",
            "f",
        ),
        ("fn f(x:i64)->i64 {if x==0 {0} else { 1/x }}", "f"),
        (
            "fn abs(x:i64)->i64 requires x>=0 {x} fn f(x:i64)->i64 {if x<0 {0} else {abs(x)}}",
            "f",
        ),
        (
            "spec fn expected(n:i64)->i64 {n} fn f(x:i64)->i64 ensures result==expected(x) {let y=x; y}",
            "f",
        ),
    ] {
        let p = parse(src).unwrap();
        let output = prove(&p, name).unwrap_or_else(|e| panic!("{src}: {e}"));
        assert_eq!(output["status"], "proved");
    }
    let p = parse("fn f(x:i64)->i64 requires x>0 requires x<0 {x}").unwrap();
    assert_eq!(prove(&p, "f").unwrap_err().code, "E_VACUOUS");
    for (src, expected) in [
        ("fn f(x:i64)->i64 {x+1}", json!([i64::MAX])),
        ("fn f(x:i64)->i64 {-x}", json!([i64::MIN])),
        ("fn f(x:i64)->i64 {x / -1}", json!([i64::MIN])),
        ("fn f(x:i64)->i64 {x % -1}", json!([i64::MIN])),
        ("fn f(x:i64)->i64 {let y=1/x; x}", json!([0])),
        ("fn f(x:i64)->i64 requires 1/x>=0 {0}", json!([0])),
        ("fn f()->bool ensures result {false}", json!([])),
        ("fn f(b:bool)->bool ensures result {b}", json!([false])),
        (
            "fn f(x:i64,b:bool)->i64 ensures b || result != -7 {x}",
            json!([-7, false]),
        ),
        (
            "fn g(x:i64)->i64 requires x!=0 {x} fn f(x:i64)->i64 {g(x)}",
            json!([0]),
        ),
        (
            "fn g(x:i64)->i64 ensures result!=7 {x} fn f(x:i64)->i64 {g(x)}",
            json!([7]),
        ),
    ] {
        let p = parse(src).unwrap();
        let e = prove(&p, "f").unwrap_err();
        assert_eq!(e.code, "E_COUNTEREXAMPLE", "{src} {e}");
        let d = e.details.unwrap();
        assert_eq!(d["arguments"], expected, "{src}");
        assert!(d["replay"]["code"].is_string());
    }
}
