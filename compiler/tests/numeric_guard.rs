use serde_json::json;
use viz_lang_compiler::{NumericOp, numeric_plan, parse, run, stdlib, verify, visual_graph};

const POLICY: &str = "numeric_guard";
const SYMBOL: &str = "std::compiler::numeric_guard";
const OPS: [&str; 4] = ["+", "-", "*", "/"];

fn required(op: usize, left: usize, right: usize) -> bool {
    match op {
        0 | 1 => left != 1 && right != 1,
        2 => left == 0 && right == 0,
        3 => right != 2,
        _ => unreachable!(),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn check_direct_wasm_guard(program: &viz_lang_compiler::Program, keep: bool) {
    use viz_lang_compiler::emit_scalar_wasm;
    use wasmparser::{Operator, Parser, Payload};

    let wasm = emit_scalar_wasm(program, &["arithmetic".to_owned()]).unwrap();
    let (mut arithmetic, mut finite_checks) = (0, 0);
    for section in Parser::new(0).parse_all(&wasm) {
        if let Payload::CodeSectionEntry(body) = section.unwrap() {
            for operator in body.get_operators_reader().unwrap() {
                match operator.unwrap() {
                    Operator::F64Add | Operator::F64Sub | Operator::F64Mul | Operator::F64Div => {
                        arithmetic += 1;
                    }
                    Operator::F64Abs => finite_checks += 1,
                    _ => {}
                }
            }
        }
    }
    // The current emitter implements each finite check as abs(x) <= MAX.
    // Argument checks remain and the arithmetic instruction cannot fold.
    assert_eq!(arithmetic, 1);
    assert_eq!(finite_checks, 2 + usize::from(keep));
}

#[test]
fn descriptor_contract_and_checked_arithmetic_agree_at_every_entry() {
    let policy = stdlib::linked("compiler", POLICY).unwrap();
    let policy_id = verify(&policy).unwrap().facts[POLICY].id.clone();
    for (op, symbol) in OPS.into_iter().enumerate() {
        for (left, a) in ["x", "-0.0", "-1.0"].into_iter().enumerate() {
            for (right, b) in ["y", "0.0", "1.0"].into_iter().enumerate() {
                let keep = required(op, left, right);
                assert_eq!(
                    run(&policy, POLICY, vec![json!(op), json!(left), json!(right)]).unwrap(),
                    keep
                );
                let program = parse(&format!(
                    "fn arithmetic(x:f64,y:f64)->f64{{ {a} {symbol} {b} }}"
                ))
                .unwrap();
                #[cfg(not(target_arch = "wasm32"))]
                check_direct_wasm_guard(&program, keep);
                let plan = numeric_plan(&program, "arithmetic").unwrap();
                let exported = serde_json::to_value(&plan).unwrap();
                assert_eq!(exported["format"], "viz-lang:numeric-ir@1");
                let slot = plan.result_slot();
                assert!(matches!(plan.steps()[slot].op, NumericOp::Binary { .. }));
                assert_eq!(plan.needs_finite_guard(slot), keep);
                for earlier in 0..slot {
                    assert!(!plan.needs_finite_guard(earlier));
                }
                let metadata = json!({
                    "symbol":SYMBOL,"definition_id":policy_id,
                    "operations":[{"slot":slot,"op":op,"left":left,"right":right,"required":keep}]
                });
                assert_eq!(exported["finite_guards"], metadata);
                let facts = verify(&program).unwrap().facts;
                assert_eq!(
                    visual_graph(&program, &facts, "arithmetic").unwrap().nodes["backend/numeric-guards"].metadata,
                    metadata
                );
                for args in [
                    [f64::MAX, f64::MAX],
                    [f64::MAX, f64::from_bits(1)],
                    [-0.0, 1.0],
                    [0.0, -0.0],
                    [3.0, 2.0],
                ] {
                    match (
                        plan.evaluate(&args),
                        run(&program, "arithmetic", args.map(|v| json!(v)).to_vec()),
                    ) {
                        (Ok(plan), Ok(interpreted)) => {
                            assert_eq!(plan.to_bits(), interpreted.as_f64().unwrap().to_bits());
                        }
                        (Err(plan), Err(interpreted)) => assert_eq!(plan.code, interpreted.code),
                        (plan, interpreted) => {
                            panic!("{a} {symbol} {b}: {plan:?} != {interpreted:?}")
                        }
                    }
                }
            }
        }
    }
    for (axis, max) in [(0, 3), (1, 2), (2, 2)] {
        for bad in [-1, max + 1, i64::MAX] {
            let mut args = vec![json!(0); 3];
            args[axis] = json!(bad);
            assert_eq!(run(&policy, POLICY, args).unwrap_err().code, "E_REQUIRES");
        }
    }
}

#[test]
fn numeric_guard_edits_are_exact_and_unrelated_identity_stays_stable() {
    let ir = |source: &str, name| {
        let program = parse(source).unwrap();
        serde_json::to_value(numeric_plan(&program, name).unwrap()).unwrap()
    };
    let source = "fn edited(x:f64)->f64{x * -1.0} fn unrelated(x:f64)->f64{x}";
    let old = ir(source, "edited");
    let after = source.replace("-1.0", "-2.0");
    let new = ir(&after, "edited");
    assert_eq!(old["finite_guards"]["operations"][0]["right"], 2);
    assert_eq!(old["finite_guards"]["operations"][0]["required"], false);
    assert_eq!(new["finite_guards"]["operations"][0]["right"], 0);
    assert_eq!(new["finite_guards"]["operations"][0]["required"], true);
    assert_eq!(
        old["finite_guards"]["definition_id"],
        new["finite_guards"]["definition_id"]
    );
    assert_ne!(old["definition_id"], new["definition_id"]);
    let unrelated = ir(source, "unrelated");
    assert!(unrelated.get("finite_guards").is_none());
    assert_eq!(unrelated, ir(&after, "unrelated"));

    let disguised = "fn numeric_guard(op:i64,left:i64,right:i64)->bool {false}\n";
    assert_eq!(ir(&format!("{disguised}{after}"), "edited"), new);
}

#[test]
fn finite_parameter_and_first_fault_semantics_survive_omission() {
    let program = parse(
        r#"
        fn zeros(x:f64, unused:f64)->f64 { x * -0.0 }
        fn nested(x:f64)->f64 { (x * 2.0) + -0.0 }
        fn order(a:f64,b:f64)->f64
            requires a + -0.0 >= 0.0
            requires 1.0 / b < 0.0
            ensures result + -0.0 >= 0.0
            ensures result / a > 0.0
        { a / -1.0 }
        "#,
    )
    .unwrap();
    let zeros = numeric_plan(&program, "zeros").unwrap();
    assert_eq!(
        zeros.evaluate(&[1.0, 5.0]).unwrap().to_bits(),
        (-0.0_f64).to_bits()
    );
    assert_eq!(
        zeros.evaluate(&[-1.0, 5.0]).unwrap().to_bits(),
        0.0_f64.to_bits()
    );
    for nonfinite in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let error = zeros.evaluate(&[1.0, nonfinite]).unwrap_err();
        assert_eq!(error, zeros.diagnostic(2).unwrap());
        assert_eq!(error.code, "E_ARG");
    }

    let nested = numeric_plan(&program, "nested").unwrap();
    assert!(!nested.needs_finite_guard(nested.result_slot()));
    let failure = nested.trace(&[f64::MAX]).unwrap().failure.unwrap();
    assert_eq!(failure.code, "E_TRAP");
    assert_eq!(failure.message, "non-finite f64 result in *");
    let slot = failure.details.as_ref().unwrap()["slot"].as_u64().unwrap() as usize;
    assert!(slot < nested.result_slot());
    assert!(nested.needs_finite_guard(slot));

    let order = numeric_plan(&program, "order").unwrap();
    for (args, code, detail) in [
        ([-1.0, -0.0], "E_REQUIRES", "requires clause 1"),
        (
            [1.0, -0.0],
            "E_TRAP",
            "requires clause 2 failed: division by zero",
        ),
        ([1.0, -1.0], "E_ENSURES", "ensures clause 1"),
        (
            [0.0, -1.0],
            "E_TRAP",
            "ensures clause 2 failed: division by zero",
        ),
    ] {
        let failure = order.evaluate(&args).unwrap_err();
        assert_eq!(failure.code, code);
        assert!(failure.message.contains(detail), "{failure:?}");
        let expected = run(&program, "order", args.map(|v| json!(v)).to_vec()).unwrap_err();
        assert_eq!(failure.message, expected.message);
    }
}

#[test]
fn wasm_portability_binds_only_arithmetic_reachable_from_exports() {
    use viz_lang_compiler::{CHECKER, hash, numeric_policy_dependencies};

    let plain = parse("kernel exported(x:f64)->f64{x}").unwrap();
    let unrelated =
        parse("kernel exported(x:f64)->f64{x} fn unrelated(x:f64)->f64{x * -1.0}").unwrap();
    let reachable =
        parse("kernel exported(x:f64)->f64{helper(x)} fn helper(x:f64)->f64{x * -1.0}").unwrap();

    let checked = verify(&plain).unwrap();
    let unrelated = verify(&unrelated).unwrap();
    assert_eq!(
        checked.portability["wasm:exports"],
        unrelated.portability["wasm:exports"]
    );
    let name = "exported";
    let old_key = hash(&("wasm-exports", &*CHECKER, [(name, &checked.facts[name].id)]));
    assert_eq!(checked.portability["wasm:exports"], old_key);

    let checked = verify(&reachable).unwrap();
    let explicit_guard_key = hash(&(
        "wasm-exports",
        &*CHECKER,
        [(name, &checked.facts[name].id)],
        numeric_policy_dependencies(&reachable).unwrap(),
    ));
    assert_eq!(checked.portability["wasm:exports"], explicit_guard_key);
    assert_ne!(checked.portability["wasm:exports"], old_key);
}
