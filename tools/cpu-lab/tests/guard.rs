use std::rc::Rc;
use viz_cpu_lab::Engine;
use viz_lang_compiler::{NumericOp, numeric_plan, parse};

#[test]
fn finite_guard_omissions_preserve_machine_bits() {
    let subnormal = f64::from_bits(1);
    let cases = [
        ("a + 0.0", -0.0, 0.0),
        ("-0.0 + a", -0.0, -0.0),
        ("a - 0.0", -0.0, -0.0),
        ("-0.0 - a", f64::MAX, -f64::MAX),
        ("a * -0.0", f64::MAX, -0.0),
        ("0.0 * a", -f64::MAX, -0.0),
        ("a * 1.0", subnormal, subnormal),
        ("-1.0 * a", f64::MAX, -f64::MAX),
        ("a / 1.0", f64::MAX, f64::MAX),
        ("a / -1.0", -0.0, 0.0),
        ("a / -1.0", subnormal, -subnormal),
    ];
    for (expr, input, expected) in cases {
        let plan = Rc::new(
            numeric_plan(
                &parse(&format!("pub kernel calc(a: f64) -> f64 {{ {expr} }}")).unwrap(),
                "calc",
            )
            .unwrap(),
        );
        let slot = plan
            .steps()
            .iter()
            .position(|step| matches!(step.op, NumericOp::Binary { .. }))
            .unwrap();
        assert!(!plan.needs_finite_guard(slot), "{expr}");
        assert_eq!(
            plan.evaluate(&[input]).unwrap().to_bits(),
            expected.to_bits()
        );
        for engine in engines() {
            let (jit, _) = engine.jit(Rc::clone(&plan)).unwrap();
            assert_eq!(
                jit.evaluate(&[input]).unwrap().to_bits(),
                expected.to_bits(),
                "{expr}"
            );
            let err = jit.evaluate(&[f64::INFINITY]).unwrap_err();
            assert_eq!(err.code, "E_ARG", "{expr}");
        }
    }
}

#[test]
fn retained_checks_keep_failure_order_and_division_by_signed_zero() {
    let program = parse(
        r#"
        pub fn calc(a: f64, b: f64, c: f64) -> f64
            requires (a * 1.0 + b) > 0.0
            requires a / c > 0.0
            ensures result > 0.0
        { a / -1.0 }
        "#,
    )
    .unwrap();
    let plan = Rc::new(numeric_plan(&program, "calc").unwrap());
    let decisions = plan
        .steps()
        .iter()
        .enumerate()
        .filter(|(_, step)| matches!(step.op, NumericOp::Binary { .. }))
        .map(|(slot, _)| plan.needs_finite_guard(slot))
        .collect::<Vec<_>>();
    assert_eq!(decisions, [false, true, true, false]);

    let cases = [
        ([f64::MAX, f64::MAX, -0.0], "E_TRAP", "non-finite"),
        ([1.0, 0.0, -0.0], "E_TRAP", "division by zero"),
        ([1.0, 0.0, 0.0], "E_TRAP", "division by zero"),
        ([-1.0, 0.0, -0.0], "E_REQUIRES", "clause 1"),
        ([1.0, 0.0, 1.0], "E_ENSURES", "clause 1"),
        ([f64::MAX, f64::MAX, f64::NAN], "E_ARG", "argument c"),
        ([f64::NAN, f64::MAX, f64::INFINITY], "E_ARG", "argument a"),
    ];
    for engine in engines() {
        let (jit, _) = engine.jit(Rc::clone(&plan)).unwrap();
        for (args, code, message) in cases {
            let actual = jit.evaluate(&args).unwrap_err();
            let expected = plan.evaluate(&args).unwrap_err();
            assert_eq!(actual.code, code);
            assert!(actual.message.contains(message), "{actual:?}");
            assert_eq!(actual.message, expected.message);
            assert_eq!(actual.details, expected.details);
        }
    }
}

#[test]
fn nearby_literals_cannot_drop_a_guard() {
    let cases = [
        ("a + 1.0", f64::MAX, None),
        ("a - 1.0", f64::MAX, None),
        ("a * -2.0", f64::MAX, Some("non-finite")),
        ("a / 0.5", f64::MAX, Some("non-finite")),
        ("a / -0.0", 0.0, Some("division by zero")),
        ("0.0 / a", -0.0, Some("division by zero")),
    ];
    for (expr, input, failure) in cases {
        let plan = Rc::new(
            numeric_plan(
                &parse(&format!("pub kernel calc(a: f64) -> f64 {{ {expr} }}")).unwrap(),
                "calc",
            )
            .unwrap(),
        );
        assert!(plan.needs_finite_guard(plan.result_slot()), "{expr}");
        let expected = plan.evaluate(&[input]);
        for engine in engines() {
            let (jit, _) = engine.jit(Rc::clone(&plan)).unwrap();
            let actual = jit.evaluate(&[input]);
            if let Some(message) = failure {
                let actual = actual.unwrap_err();
                assert_eq!(actual.code, "E_TRAP", "{expr}");
                assert!(actual.message.contains(message), "{actual:?}");
                assert_eq!(actual.message, expected.as_ref().unwrap_err().message);
            } else {
                assert_eq!(actual.unwrap().to_bits(), f64::MAX.to_bits(), "{expr}");
            }
        }
    }
}

#[test]
fn derived_zero_and_unit_guards_keep_ordered_failures_and_signed_bits() {
    let code = parse(
        r#"
        pub fn facts(a: f64, b: f64) -> f64 {
            (a * (0.0 / b)) + ((a * 2.0) * fmin(-1.0, 1.0))
        }
    "#,
    )
    .unwrap();
    let plan = Rc::new(numeric_plan(&code, "facts").unwrap());
    let tests = plan
        .steps()
        .iter()
        .enumerate()
        .filter(|(_, step)| matches!(step.op, NumericOp::Binary { .. }))
        .map(|(slot, _)| plan.needs_finite_guard(slot))
        .collect::<Vec<_>>();
    assert_eq!(tests, [true, false, true, false, false]);
    for engine in engines() {
        let (jit, _) = engine.jit(Rc::clone(&plan)).unwrap();
        for args in [
            [-0., 1.],
            [0., -1.],
            [-1., f64::from_bits(1)],
            [-f64::from_bits(1), -1.],
        ] {
            let result = jit.evaluate(&args).unwrap();
            assert_eq!(result.to_bits(), plan.evaluate(&args).unwrap().to_bits());
        }
        for (args, text) in [
            ([f64::MAX, -0.], "division by zero"),
            ([f64::MAX, 1.], "non-finite"),
        ] {
            let expected = plan.evaluate(&args).unwrap_err();
            let actual = jit.evaluate(&args).unwrap_err();
            assert_eq!(actual.message, expected.message);
            assert!(actual.message.contains(text));
            assert_eq!(actual.code, expected.code);
        }
    }
}

fn engines() -> impl IntoIterator<Item = Engine> {
    [
        #[cfg(feature = "cranelift")]
        Engine::new("cranelift").unwrap(),
        #[cfg(feature = "llvm")]
        Engine::new("llvm").unwrap(),
    ]
}
