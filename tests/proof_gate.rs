//! Native chart acceptance. Tests using a real solver require --include-ignored.
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};
use viz_lang::{Patch, Store};
use viz_lang_compiler::{compile, parse, prove::chart_gate, verify};

const LATENCY: &str = include_str!("../examples/statistics/latency.viz");
const DATA: &str = include_str!("../examples/statistics/latency.json");

fn command(args: &[&str], input: &str, with_solver: bool, success: bool) -> Value {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_viz"));
    if !with_solver {
        cmd.env("VIZ_Z3", std::env::temp_dir().join("viz-lang-absent-z3"));
    }
    let mut child = cmd
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.success(), success, "{args:?} {out:?}");
    let (primary, other) = if success {
        (out.stdout, out.stderr)
    } else {
        (out.stderr, out.stdout)
    };
    assert!(other.is_empty());
    serde_json::from_slice(&primary).unwrap()
}

#[test]
fn unreferenced_integer_functions_and_float_helpers_require_no_solver() {
    let src = r#"
        fn overflow(x:i64)->i64 { x+1 }
        fn square(x:f64)->f64 { x*x }
        chart c(x:f64){ missing reject; line(x,square(x)); }
    "#;
    let result = command(&["check", "-"], src, false, true);
    assert_eq!(result["proofs"]["proved"], json!({}));
    assert_eq!(result["proofs"]["checked_only"], json!(["square"]));
    assert!(result["proofs"].get("solver").is_none());
}

#[test]
fn unavailable_solver_never_counts_as_proof() {
    for args in [
        vec!["check", "-"],
        vec!["emit", "-"],
        vec!["--db", ":memory:", "init", "-"],
    ] {
        let err = command(&args, LATENCY, false, false);
        assert_eq!(err["code"], "E_SOLVER", "{err}");
        assert_eq!(err["definition"], "capped_ms");
    }
    let err = command(
        &[
            "plot",
            "examples/statistics/latency.viz",
            "latency",
            "-",
            "--json-chart",
        ],
        DATA,
        false,
        false,
    );
    assert_eq!(err["code"], "E_SOLVER");
}

#[test]
fn eligible_integer_helper_cannot_escape_into_float_or_string_logic() {
    for body in ["if to_float(x)>0.0 {x}else{0}", r#"if "a"=="b" {x}else{0}"#] {
        let src = format!(
            "fn k(x:i64)->i64{{{body}}} chart c(x:i64){{missing reject; histogram(to_float(k(x)));}}"
        );
        let err = command(&["check", "-"], &src, false, false);
        assert_eq!(err["code"], "E_PROOF_SUBSET");
        assert_eq!(err["definition"], "k");
    }
}

#[test]
#[ignore = "requires Z3"]
fn latency_chart_proves_the_kernel_and_still_checks_each_row() {
    let result = command(&["check", "-"], LATENCY, true, true);
    let proof = &result["proofs"]["proved"]["capped_ms"];
    assert_eq!(proof["postconditions"], 2);
    assert_eq!(proof["preconditions"], 2);
    assert_eq!(proof["reused"], false);
    assert!(
        result["proofs"]["solver"]
            .as_str()
            .unwrap()
            .starts_with("Z3 version ")
    );
    let args = ["plot", "examples/statistics/latency.viz", "latency", "-"];
    let summary = command(&args, DATA, true, true);
    assert_eq!(summary["proofs"], result["proofs"]);
    assert_eq!(summary["series"][0]["plotted"], 36);
    assert_eq!(summary["evidence"]["floating_point"], "runtime");
    let err = command(&args, "[[1,-1]]", true, false);
    assert_eq!(err["code"], "E_REQUIRES");
    assert_eq!(err["details"]["row"], 0);
    let chart = command(
        &[
            "plot",
            "examples/statistics/latency.viz",
            "latency",
            "-",
            "--json-chart",
        ],
        DATA,
        true,
        true,
    );
    assert_eq!(chart["series"][0]["points"][7], json!([8., 1000., 0.]));
    compile(LATENCY).unwrap();
}

#[test]
#[ignore = "requires Z3"]
fn transitive_guards_and_contracts_are_part_of_the_proof_graph() {
    for path in [
        "fn y(x:i64)->f64 { to_float(bad(x)) }",
        "fn y(x:i64)->f64 requires bad(x)>=0 { to_float(x) }",
        "fn y(x:i64)->f64 ensures bad(x)>=0 { to_float(x) }",
        "fn y(x:i64)->f64 { if x==0 {to_float(bad(x))} else {1.0} }",
    ] {
        let src = format!(
            "spec fn bad(x:i64)->i64 {{x+1}} {path} chart c(n:i64){{missing reject; histogram(y(n));}}"
        );
        let err = compile(&src).unwrap_err();
        assert_eq!(err.code, "E_COUNTEREXAMPLE", "{err}");
        assert_eq!(err.definition.as_deref(), Some("bad"));
        assert_eq!(err.details.unwrap()["arguments"], json!([i64::MAX]));
    }
    let guard = r#"
        fn bad(x:i64)->i64 requires x>0 requires x<0 { x }
        fn show(x:i64)->bool { bad(x)>0 }
        chart c(x:i64) { missing reject; histogram(to_float(x)) when show(x); }
    "#;
    let p = parse(guard).unwrap();
    let report = verify(&p).unwrap();
    assert_eq!(
        chart_gate(&p, &report.facts, &()).unwrap_err().code,
        "E_VACUOUS"
    );
}

#[test]
#[ignore = "requires Z3"]
fn proof_cache_is_transitive_and_atomically_published() {
    let src = r#"
        fn first(x:i64)->i64 { x }
        fn second(x:i64)->i64 { first(x) }
        fn constant(x:i64)->i64 { 42 }
        chart c(x:i64){missing reject; line(to_float(constant(x)),to_float(second(x)));}
    "#;
    let mut store = Store::open(":memory:").unwrap();
    let initial = store.init(src).unwrap().proofs;
    assert_eq!(initial.proved.len(), 3);
    assert!(initial.proved.values().all(|v| !v.reused));
    let loaded = store.proofs(&store.snapshot(None).unwrap()).unwrap();
    assert!(loaded.proved.values().all(|v| v.reused));

    // Public visibility changes the dependency id without changing the SMT
    // query. Query-only reuse would silently attach evidence to a new closure.
    let edit = Patch::put(1, "pub fn first(x:i64)->i64 { x }");
    for report in [store.preview(&edit).unwrap(), store.apply(&edit).unwrap()] {
        for n in ["first", "second"] {
            let changed = &report.proofs.proved[n];
            assert_eq!(changed.query, initial.proved[n].query);
            assert_ne!(changed.id, initial.proved[n].id);
            assert_ne!(changed.key, initial.proved[n].key);
            assert!(!changed.reused);
        }
        assert!(report.proofs.proved["constant"].reused);
    }
    let bad = Patch::put(2, "pub fn first(x:i64)->i64{x+1}");
    assert_eq!(store.preview(&bad).unwrap_err().code, "E_COUNTEREXAMPLE");
    assert_eq!(store.apply(&bad).unwrap_err().code, "E_COUNTEREXAMPLE");
    assert_eq!(store.snapshot(None).unwrap().revision, 2);
    let fresh = store.proofs(&store.snapshot(None).unwrap()).unwrap();
    assert!(fresh.proved.values().all(|proof| proof.reused));
}

#[test]
#[ignore = "requires Z3"]
fn a_cached_kernel_is_reused_only_under_an_identified_solver() {
    let dir = std::env::temp_dir().join(format!("viz-proof-test-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("store.sqlite");
    let db = path.to_str().unwrap();
    let init = command(&["--db", db, "init", "-"], LATENCY, true, true);
    let plot = ["--db", db, "plot-db", "latency", "-"];
    assert_eq!(
        command(&plot, DATA, true, true)["proofs"]["proved"]["capped_ms"]["reused"],
        true
    );
    assert_eq!(command(&plot, DATA, false, false)["code"], "E_SOLVER");
    let checked = command(&["--db", db, "verify"], "", true, true);
    assert_eq!(checked["proofs"]["proved"]["capped_ms"]["reused"], false);
    // A stale key left by a different solver or model is never a hit.
    let key = init["proofs"]["proved"]["capped_ms"]["key"]
        .as_str()
        .unwrap();
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute(
            "UPDATE evidence SET key='previous-proof' WHERE key=?1",
            [key],
        )
        .unwrap();
    assert_eq!(
        command(&plot, DATA, true, true)["proofs"]["proved"]["capped_ms"]["reused"],
        false
    );
    std::fs::remove_dir_all(dir).unwrap();
}
