use serde_json::json;
use viz_lang_compiler::{
    NumericOp, numeric_class_policy_id, numeric_guard_policy_id, numeric_plan,
    numeric_policy_dependencies, parse, run, stdlib,
};

const NAME: &str = "numeric_class";
const QUALIFIED: &str = "std::compiler::numeric_class";

#[test]
fn all_descriptor_decisions_and_bounds_are_checked() {
    let policy = stdlib::linked("compiler", NAME).unwrap();
    let table = [
        [0, 0, 0, 0, 1, 2, 0, 2, 0],
        [0, 0, 0, 0, 1, 2, 0, 2, 0],
        [0, 1, 0, 1, 1, 1, 0, 1, 2],
        [0, 0, 0, 1, 0, 1, 0, 0, 2],
        [0, 0, 0, 0, 1, 0, 0, 0, 2],
        [0, 0, 0, 0, 1, 0, 0, 0, 2],
    ];
    for (op, row) in table.into_iter().enumerate() {
        for (index, expected) in row.into_iter().enumerate() {
            let args = [op, index / 3, index % 3].map(|x| json!(x));
            assert_eq!(run(&policy, NAME, args.to_vec()).unwrap(), expected);
        }
    }
    for (axis, max) in [(0, 5), (1, 2), (2, 2)] {
        for invalid in [i64::MIN, -1, max + 1, i64::MAX] {
            let mut args = [0i64; 3];
            args[axis] = invalid;
            assert_eq!(
                run(&policy, NAME, args.map(|x| json!(x)).to_vec())
                    .unwrap_err()
                    .code,
                "E_REQUIRES"
            );
        }
    }
}

#[test]
fn inferred_predecessor_classes_reach_guards_and_postconditions() {
    let source = r#"
        fn subject(x:f64)->f64
            ensures result * x <= 0.0
        { -fmin(x * -0.0, x * 0.0) * fmax(-1.0, 1.0) }
        fn division(x:f64,y:f64)->f64 { ((x * -0.0) / y) * x }
        fn uncertain(x:f64,y:f64)->f64 { fmin(x * -0.0, y) * x }
        fn first(x:f64,y:f64)->f64
            requires x > 0.0
        { (x * (1.0 + -0.0)) * (1.0 / (y * 0.0)) }
        fn class_edit(x:f64)->f64 { x * -(0.0 - 1.0) }
        fn plain(x:f64)->f64 { -x }
    "#;
    let program = parse(source).unwrap();
    let subject = numeric_plan(&program, "subject").unwrap();
    let ir = serde_json::to_value(&subject).unwrap();
    let classes = &ir["operand_classes"];
    assert_eq!(classes["symbol"], QUALIFIED);
    assert_eq!(classes["definition_id"], numeric_class_policy_id().unwrap());
    assert_eq!(classes["slots"][subject.result_slot()], 1);
    assert_eq!(
        classes["slots"].as_array().unwrap().len(),
        subject.steps().len()
    );
    assert_eq!(
        classes["slots"].as_array().unwrap().last(),
        Some(&serde_json::Value::Null)
    );
    let operations = ir["finite_guards"]["operations"].as_array().unwrap();
    assert_eq!(operations.len(), 4);
    assert!(operations.iter().all(|step| step["required"] == false));
    assert_eq!(operations.last().unwrap()["left"], 1);
    assert_eq!(operations[2]["right"], 2);
    // fmin preserves the left negative zero on a tie; negation reverses it.
    assert_eq!(
        subject.evaluate(&[f64::MAX]).unwrap().to_bits(),
        0.0_f64.to_bits()
    );
    assert_eq!(
        subject.evaluate(&[-f64::MAX]).unwrap().to_bits(),
        (-0.0_f64).to_bits()
    );
    assert_eq!(
        subject.evaluate(&[f64::INFINITY]).unwrap_err().code,
        "E_ARG"
    );

    let division = numeric_plan(&program, "division").unwrap();
    let divide_slot = division
        .steps()
        .iter()
        .position(|step| {
            matches!(
                step.op,
                NumericOp::Binary {
                    kind: viz_lang_compiler::Arithmetic::Divide,
                    ..
                }
            )
        })
        .unwrap();
    assert!(division.needs_finite_guard(divide_slot));
    assert!(!division.needs_finite_guard(division.result_slot()));
    assert_eq!(
        division
            .evaluate(&[1.0, f64::from_bits(1)])
            .unwrap()
            .to_bits(),
        (-0.0_f64).to_bits()
    );
    for zero in [0.0, -0.0] {
        let failure = division.evaluate(&[1.0, zero]).unwrap_err();
        assert_eq!(failure.message, "division by zero");
        assert_eq!(failure.details.unwrap()["slot"], divide_slot);
    }

    let uncertain = numeric_plan(&program, "uncertain").unwrap();
    assert!(uncertain.needs_finite_guard(uncertain.result_slot()));
    assert_eq!(
        uncertain.evaluate(&[f64::MAX, -f64::MAX]).unwrap_err().code,
        "E_TRAP"
    );
    let first = numeric_plan(&program, "first").unwrap();
    assert_eq!(first.evaluate(&[0.0, 1.0]).unwrap_err().code, "E_REQUIRES");
    assert_eq!(
        first.evaluate(&[1.0, 1.0]).unwrap_err().message,
        "division by zero"
    );

    let original = numeric_plan(&program, "class_edit").unwrap();
    assert!(!original.needs_finite_guard(original.result_slot()));
    let modified = parse(&source.replace("0.0 - 1.0", "0.0 - 2.0")).unwrap();
    let edited = numeric_plan(&modified, "class_edit").unwrap();
    assert!(edited.needs_finite_guard(edited.result_slot()));
    assert_ne!(original.definition_id(), edited.definition_id());
    let shadow = parse(&format!(
        "fn numeric_class(op:i64,left:i64,right:i64)->i64 {{2}}\n{source}"
    ))
    .unwrap();
    let shadow = numeric_plan(&shadow, "class_edit").unwrap();
    assert_eq!(
        serde_json::to_value(shadow).unwrap(),
        serde_json::to_value(original).unwrap()
    );
    let plain = serde_json::to_value(numeric_plan(&program, "plain").unwrap()).unwrap();
    assert!(plain.get("operand_classes").is_none());
}

#[test]
fn dependency_query_is_scoped_to_the_supplied_named_closure() {
    let p = parse("fn plain(x:f64)->f64{x} fn use_helper(x:f64)->f64{helper(x)} fn helper(x:f64)->f64{x*(0.0-1.0)}").unwrap();
    let plain = stdlib::closure(&p, "plain").unwrap();
    assert!(numeric_policy_dependencies(&plain).unwrap().is_empty());
    let affected = stdlib::closure(&p, "use_helper").unwrap();
    let ids = numeric_policy_dependencies(&affected).unwrap();
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[QUALIFIED], numeric_class_policy_id().unwrap());
    assert_eq!(
        ids["std::compiler::numeric_guard"],
        numeric_guard_policy_id().unwrap()
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn wasm_retains_arithmetic_and_divisor_guards_while_using_inferred_classes() {
    use viz_lang_compiler::emit_scalar_wasm;
    use wasmparser::{Operator, Parser, Payload};

    fn counts(source: &str) -> [usize; 2] {
        let program = parse(source).unwrap();
        let module = emit_scalar_wasm(&program, &["subject".into()]).unwrap();
        let mut counts = [0; 2];
        for section in Parser::new(0).parse_all(&module) {
            if let Payload::CodeSectionEntry(body) = section.unwrap() {
                for operator in body.get_operators_reader().unwrap() {
                    match operator.unwrap() {
                        Operator::F64Add
                        | Operator::F64Sub
                        | Operator::F64Mul
                        | Operator::F64Div => counts[0] += 1,
                        Operator::F64Abs => counts[1] += 1,
                        _ => {}
                    }
                }
            }
        }
        counts
    }
    assert_eq!(counts("fn subject(x:f64)->f64{x * (0.0 - 1.0)}"), [2, 1]);
    assert_eq!(counts("fn subject(x:f64)->f64{x * (0.0 - 2.0)}"), [2, 2]);
    assert_eq!(counts("fn subject(x:f64)->f64{x / (0.0 - 1.0)}"), [2, 1]);
    // Wasm's finite-result check traps every result of division by zero.
    assert_eq!(counts("fn subject(x:f64)->f64{x / (x * 0.0)}"), [2, 2]);
}
