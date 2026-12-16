use serde_json::json;
use viz_lang_compiler::{NumericPlan, Program, numeric_plan, parse, run};

fn assert_matches_run(plan: &NumericPlan, program: &Program, name: &str, inputs: &[f64]) {
    let args = inputs.iter().map(|&v| json!(v)).collect();
    match (plan.evaluate(inputs), run(program, name, args)) {
        (Ok(actual), Ok(expected)) => {
            let exp = expected.as_f64().expect("run returned f64");
            assert_eq!(actual.to_bits(), exp.to_bits(), "{name}({inputs:?})");
        }
        (Err(actual), Err(expected)) => {
            assert_eq!(actual.code, expected.code, "{name}({inputs:?})");
        }
        (actual, expected) => panic!("{name}({inputs:?}): plan={actual:?} vs run={expected:?}"),
    }
}

fn corpus(arity: usize) -> Vec<Vec<f64>> {
    const VALS: [f64; 10] = [
        -0.0, 0.0, 1.0, -1.0, 0.5, -2.25, 1e-308, -1e-308, 1e150, -1e150,
    ];
    let mut out = Vec::new();
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    for i in 0..32 {
        let mut row = Vec::with_capacity(arity);
        for j in 0..arity {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let idx = if i < VALS.len() {
                (i + j) % VALS.len()
            } else {
                (state >> 32) as usize % VALS.len()
            };
            row.push(VALS[idx]);
        }
        out.push(row);
    }
    out
}

#[test]
fn supported_kernel_and_fn_match_run_bit_for_bit() {
    let src = r#"
kernel k(x:f64, y:f64, z:f64)->f64 { fmax(fmin(-x + y * 2.5, z / 2.0), -(y - x)) }
fn f(a:f64, b:f64)->f64 { (a + b) * (a - b) / (fmax(a, 1.0) + 2.0) }
fn p16(a0:f64,a1:f64,a2:f64,a3:f64,a4:f64,a5:f64,a6:f64,a7:f64,
       a8:f64,a9:f64,a10:f64,a11:f64,a12:f64,a13:f64,a14:f64,a15:f64)->f64 {
    ((((a0+a1)-(a2*a3))+(a4+a5)-(a6+a7))+((a8+a9)+(a10+a11)+(a12+a13)+(a14-a15)))
}
"#;
    let program = parse(src).unwrap();
    for (name, arity) in [("k", 3), ("f", 2), ("p16", 16)] {
        let plan = numeric_plan(&program, name).unwrap();
        for inputs in corpus(arity) {
            assert_matches_run(&plan, &program, name, &inputs);
        }
    }
}

#[test]
fn signed_zero_ties_and_exceptional_traps_match_run() {
    let src = r#"
kernel lo(a:f64, b:f64)->f64 { fmin(a, b) }
kernel hi(a:f64, b:f64)->f64 { fmax(a, b) }
fn div(a:f64, b:f64)->f64 { a / b }
fn mul(a:f64, b:f64)->f64 { a * b }
"#;
    let program = parse(src).unwrap();
    for name in ["lo", "hi"] {
        let plan = numeric_plan(&program, name).unwrap();
        for pair in [[-0.0, 0.0], [0.0, -0.0], [-0.0, -0.0], [0.0, 0.0]] {
            assert_matches_run(&plan, &program, name, &pair);
        }
    }
    let div = numeric_plan(&program, "div").unwrap();
    for pair in [[1.0, 0.0], [1.0, -0.0], [0.0, 0.0], [1e308, 1e-308]] {
        assert_eq!(div.evaluate(&pair).unwrap_err().code, "E_TRAP");
        assert_matches_run(&div, &program, "div", &pair);
    }
    let mul = numeric_plan(&program, "mul").unwrap();
    for pair in [[1e308, 10.0], [-1e308, 10.0]] {
        assert_eq!(mul.evaluate(&pair).unwrap_err().code, "E_TRAP");
        assert_matches_run(&mul, &program, "mul", &pair);
    }
    for bad in [
        [f64::NAN, 1.0],
        [f64::INFINITY, 1.0],
        [1.0, f64::NEG_INFINITY],
    ] {
        assert_eq!(mul.evaluate(&bad).unwrap_err().code, "E_ARG");
    }
    assert!(mul.evaluate(&[1.0]).is_err());
}

#[test]
fn rejects_invalid_contract_and_unsupported_forms_with_e_ir_subset() {
    let cases = [
        ("zero", "fn zero()->f64 { 1.0 }"),
        (
            "p17",
            "fn p17(a0:f64,a1:f64,a2:f64,a3:f64,a4:f64,a5:f64,a6:f64,a7:f64,\
             a8:f64,a9:f64,a10:f64,a11:f64,a12:f64,a13:f64,a14:f64,a15:f64,a16:f64)->f64 { a0 }",
        ),
        ("i64_arg", "fn i64_arg(x:i64)->f64 { 1.0 }"),
        ("i64_ret", "fn i64_ret(x:f64)->i64 { 1 }"),
        ("eff", "fn eff(x:f64)->f64 needs [Io] { x }"),
        ("spec_def", "spec fn spec_def(x:f64)->f64 { x }"),
        (
            "chart_def",
            "chart chart_def(x:f64) { missing reject; scatter(x, x); }",
        ),
        (
            "branch",
            "fn branch(x:f64)->f64 { if x > 0.0 { x } else { -x } }",
        ),
        ("binding", "fn binding(x:f64)->f64 { let y = x + 1.0; y }"),
        ("builtin", "fn builtin(x:f64)->f64 { sqrt(x) }"),
        ("rem", "fn rem(x:f64, y:f64)->f64 { x % y }"),
        (
            "call",
            "fn h(x:f64)->f64 { x } fn call(x:f64)->f64 { h(x) }",
        ),
    ];
    for (name, src) in cases {
        let program = parse(src).unwrap();
        let err = numeric_plan(&program, name).unwrap_err();
        assert_eq!(err.code, "E_IR_SUBSET", "expected E_IR_SUBSET for {name}");
    }
    let empty = parse("").unwrap();
    assert_eq!(numeric_plan(&empty, "missing").unwrap_err().code, "E_EMPTY");
}

#[test]
fn guards_and_faults_retain_the_first_failing_operation() {
    let p = parse(
        r#"
        fn gated(x:f64,y:f64) -> f64
            requires x >= 0.0
            requires 2.0 / y > 0.0
            ensures result <= 4.0
            ensures result / x > 0.0
        { x * y }
        fn first(a:f64,b:f64)->f64 { (a * a) + (b / b) }
    "#,
    )
    .unwrap();
    for (name, tests) in [
        (
            "gated",
            vec![
                [1., 2.],
                [-1., 0.],
                [2., -1.],
                [1., -0.],
                [3., 2.],
                [0., 1.],
                [f64::MAX, 3.],
            ],
        ),
        ("first", vec![[1., 1.], [0., 0.], [f64::MAX, 0.]]),
    ] {
        let plan = numeric_plan(&p, name).unwrap();
        assert_eq!(plan.diagnostic(0), None);
        assert_eq!(plan.diagnostic(u32::MAX), None);
        for input in tests {
            assert_matches_run(&plan, &p, name, &input);
            if let Err(error) = plan.evaluate(&input) {
                let reference = run(&p, name, input.map(|x| json!(x)).to_vec()).unwrap_err();
                assert_eq!(error.message, reference.message);
                assert_eq!(error.definition, reference.definition);
                let status = error.details.as_ref().unwrap()["status"].as_u64().unwrap() as u32;
                assert_eq!(plan.diagnostic(status), Some(error));
            }
        }
    }
}

#[test]
fn steps_map_back_to_distinct_canonical_spans() {
    let p =
        parse("pub fn example(f:f64,fff:f64)->f64 { fmax(f,fff) - (fmax(f,fff) - -f) }").unwrap();
    let plan = numeric_plan(&p, "example").unwrap();
    let view = serde_json::to_value(&plan).unwrap();
    let source = view["source"].as_str().unwrap();
    let text: Vec<_> = view["locations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|loc| {
            let row = source
                .lines()
                .nth(loc["line"].as_u64().unwrap() as usize - 1)
                .unwrap();
            let start = loc["column"].as_u64().unwrap() as usize - 1;
            let end = start + loc["bytes"].as_u64().unwrap() as usize;
            &row[start..end]
        })
        .collect();
    assert_eq!(
        text,
        [
            "f",
            "fff",
            "fmax(f, fff)",
            "f",
            "fff",
            "fmax(f, fff)",
            "f",
            "-f",
            "fmax(f, fff) - -f",
            "fmax(f, fff) - (fmax(f, fff) - -f)"
        ]
    );
    assert_ne!(view["locations"][0], view["locations"][3]);
    assert_eq!(plan.result_slot(), plan.steps().len() - 1);
    assert_eq!(plan.name(), "example");
}

#[test]
fn checkpoint_ignores_unrelated_changes_but_an_invalid_program_stays_rejected() {
    use viz_lang_compiler::Checkpoint;
    let p = |c| {
        parse(&format!(
            "fn stable(x:f64)->f64 {{x+2.0}} fn edited(x:f64)->f64 {{x*{c}}}"
        ))
        .unwrap()
    };
    let prev = Checkpoint::check(p("3.0"), &(), None).unwrap();
    let curr = Checkpoint::check(p("4.0"), &(), Some(&prev)).unwrap();
    let id =
        |cp: &Checkpoint, name: &str| cp.numeric_plan(name).unwrap().definition_id().to_owned();
    assert_eq!(id(&prev, "stable"), id(&curr, "stable"));
    assert_ne!(id(&prev, "edited"), id(&curr, "edited"));
    assert_eq!(prev.numeric_plan("missing").unwrap_err().code, "E_UNKNOWN");
    let invalid = p("false");
    assert_eq!(
        numeric_plan(&invalid, "stable").unwrap_err().code,
        viz_lang_compiler::verify(&invalid).unwrap_err().code
    );
}

#[test]
fn an_explicit_trace_stops_before_the_first_bad_result() {
    use viz_lang_compiler::NumericValue::{Condition, Scalar};
    let p =
        parse("fn g(x:f64,y:f64)->f64 requires x >= 0.0 ensures result >= 1.0 { x / y }").unwrap();
    let plan = numeric_plan(&p, "g").unwrap();
    let successful = plan.trace(&[4., 2.]).unwrap();
    assert_eq!(successful.values.len(), plan.steps().len());
    assert_eq!(successful.values[plan.result_slot()], Scalar(2.));
    assert_eq!(successful.result, Some(2.0));
    assert!(successful.failure.is_none());
    for (args, code, n) in [
        ([-1., 0.], "E_REQUIRES", 3),
        ([1., -0.], "E_TRAP", 5),
        ([1., 2.], "E_ENSURES", 9),
    ] {
        let trace = plan.trace(&args).unwrap();
        assert_eq!(trace.result, None);
        assert_eq!(trace.values.len(), n);
        assert_eq!(trace.failure.as_ref().unwrap().code, code);
        assert_eq!(trace.failure, plan.evaluate(&args).err());
        if code != "E_TRAP" {
            assert_eq!(trace.values[n - 1], Condition(false));
        }
    }
    assert_eq!(plan.trace(&[]).unwrap_err().code, "E_ARG");
}

#[test]
fn a_long_expression_still_uses_the_general_wasm_lowering() {
    use viz_lang_compiler::emit_scalar_wasm;
    let mut body = "x".to_owned();
    for _ in 0..8 {
        body = format!("({body} + {body})");
    }
    let p = parse(&format!("fn many(x:f64)->f64 {{ {body} }}")).unwrap();
    assert_eq!(numeric_plan(&p, "many").unwrap_err().code, "E_IR_SUBSET");
    assert!(emit_scalar_wasm(&p, &["many".to_owned()]).is_ok());
    assert_eq!(run(&p, "many", vec![json!(1.)]).unwrap(), json!(256.));
}
