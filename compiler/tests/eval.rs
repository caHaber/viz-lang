use serde_json::{Value, json};
use viz_lang_compiler::{MAX_CASES, Program, check_law, law_cases, parse, run, verify};

fn checked(source: &str) -> Program {
    let p = parse(source).unwrap();
    verify(&p).unwrap();
    p
}

#[test]
fn pure_calls_bind_values_by_scope_and_preserve_strings() {
    let p = checked(
        r#"
        fn select(s: String, flag: bool) -> String {
            if flag { let label = s; label } else { "empty" }
        }
        pub fn echo(s: String) -> String
            ensures result == s
        {
            let flag = s != "";
            let label = select(s, flag);
            if flag && label == s { label } else { s }
        }
    "#,
    );
    for text in ["", "hello", "a\n\"b\0c", "αβ🦀"] {
        assert_eq!(run(&p, "echo", vec![json!(text)]).unwrap(), text);
    }
}

#[test]
fn signed_arithmetic_and_comparisons_follow_rust() {
    let p = checked(
        r#"
        fn numbers(x: i64, y: i64) -> bool {
            let z = -x + y;
            z >= 10 && z <= 10 && x < 0 && y > 0 && !(x == y)
               && x / y == -2 && x % y == -1 && y * 2 - z == -4
        }
        fn min() -> i64 { -9223372036854775808 }
    "#,
    );
    assert_eq!(run(&p, "numbers", vec![json!(-7), json!(3)]).unwrap(), true);
    assert_eq!(run(&p, "min", vec![]).unwrap(), i64::MIN);
}

#[test]
fn integer_failures_never_wrap_or_panic() {
    for (expr, x, expected) in [
        ("x + 1", i64::MAX, "overflow"),
        ("x - 1", i64::MIN, "overflow"),
        ("x * 2", i64::MAX, "overflow"),
        ("-x", i64::MIN, "overflow"),
        ("x / -1", i64::MIN, "overflow"),
        ("x % -1", i64::MIN, "overflow"),
        ("1 / x", 0, "division by zero"),
        ("1 % x", 0, "remainder by zero"),
    ] {
        let p = checked(&format!("fn op(x: i64) -> i64 {{ {expr} }}"));
        let d = run(&p, "op", vec![json!(x)]).unwrap_err();
        assert_eq!(d.code, "E_TRAP", "{expr}");
        assert_eq!(d.definition.as_deref(), Some("op"));
        assert!(d.message.contains(expected), "{d}");
    }
}

#[test]
fn short_circuit_and_if_only_evaluate_selected_expressions() {
    let p = checked(
        r#"
        fn probe(x: i64) -> bool {
            let a = x == 0 || 1 / x > 0;
            let b = x != 0 && 1 / x > 0;
            if x == 0 { a && !b } else { a && b }
        }
        fn choose(b: bool) -> i64 { if b { 42 } else { 1 / 0 } }
    "#,
    );
    assert_eq!(run(&p, "probe", vec![json!(0)]).unwrap(), true);
    assert_eq!(run(&p, "probe", vec![json!(1)]).unwrap(), true);
    assert_eq!(run(&p, "choose", vec![json!(true)]).unwrap(), 42);
    assert_eq!(
        run(&p, "choose", vec![json!(false)]).unwrap_err().code,
        "E_TRAP"
    );
}

#[test]
fn requires_run_before_body_and_ensures_bind_the_returned_value() {
    let p = checked(
        r#"
        fn ratio(n: i64, d: i64) -> i64
            requires n >= 0
            requires d > 0
            ensures result >= 0
            ensures result * d == n
        { n / d }
        fn caller(d: i64) -> i64 { ratio(6, d) }
    "#,
    );
    assert_eq!(run(&p, "caller", vec![json!(3)]).unwrap(), 2);
    for (d, code) in [(0, "E_REQUIRES"), (4, "E_ENSURES")] {
        let error = run(&p, "caller", vec![json!(d)]).unwrap_err();
        assert_eq!(error.code, code);
        assert!(error.message.contains("clause 2"));
        assert_eq!(error.definition.as_deref(), Some("ratio"));
    }
}

#[test]
fn try_stops_argument_evaluation_and_still_checks_postconditions() {
    let p = checked(
        r#"
        fn source(x: i64) -> Result<i64, String> {
            if x == 0 { Err("zero") } else { Ok(x) }
        }
        fn sum(a: i64, b: i64) -> i64 { a + b }
        fn wrap(x: i64) -> Result<i64, String> {
            Ok(sum(source(x)?, 6 / x))
        }
        fn observe(x: i64) -> bool { wrap(x) == Err("zero") }
        fn guarded(x: i64) -> Result<i64, String>
            ensures result != Err("zero")
        {
            let value = wrap(x)?;
            Ok(value)
        }
    "#,
    );
    assert_eq!(
        run(&p, "wrap", vec![json!(0)]).unwrap(),
        json!({"Err":"zero"})
    );
    assert_eq!(run(&p, "observe", vec![json!(0)]).unwrap(), true);
    assert_eq!(run(&p, "guarded", vec![json!(2)]).unwrap(), json!({"Ok":5}));
    let d = run(&p, "guarded", vec![json!(0)]).unwrap_err();
    assert_eq!(d.code, "E_ENSURES");
    assert_eq!(d.definition.as_deref(), Some("guarded"));
}

#[test]
fn json_requires_exact_result_tags_and_payload_types() {
    let p = checked(
        r#"
        fn identity(x: Result<Result<i64, String>, bool>) -> Result<Result<i64, String>, bool>
            ensures result == x
        { x }
        fn nested() -> Result<Result<i64, String>, bool> { Ok(Err("inner")) }
    "#,
    );
    for good in [
        json!({"Ok":{"Ok":i64::MIN}}),
        json!({"Ok":{"Err":"x"}}),
        json!({"Err":false}),
    ] {
        assert_eq!(run(&p, "identity", vec![good.clone()]).unwrap(), good);
    }
    assert_eq!(
        run(&p, "nested", vec![]).unwrap(),
        json!({"Ok":{"Err":"inner"}})
    );
    for bad in [
        Value::Null,
        json!({}),
        json!({"Error":false}),
        json!({"Ok":true}),
        json!({"Err":"false"}),
        json!({"Ok":{"Ok":1.0}}),
        json!({"Ok":{"Ok":u64::MAX}}),
        json!({"Err":false,"extra":0}),
        json!({"Ok":{"Err":"x"},"Err":false}),
    ] {
        let error = run(&p, "identity", vec![bad]).unwrap_err();
        assert_eq!(error.code, "E_ARG");
        assert!(error.message.contains("Result<Result<i64, String>, bool>"));
    }
    assert_eq!(run(&p, "identity", vec![]).unwrap_err().code, "E_ARG");
    assert_eq!(run(&p, "missing", vec![]).unwrap_err().code, "E_ARG");
}

#[test]
fn rust_and_effectful_functions_never_execute_in_the_interpreter() {
    let p = checked(
        r#"
        rust fn read(x: String) -> Result<i64, String> needs [IO] = crate::read;
        fn read_it(x: String) -> Result<i64, String> needs [IO] { read(x) }
    "#,
    );
    for name in ["read", "read_it"] {
        assert_eq!(
            run(&p, name, vec![json!("file")]).unwrap_err().code,
            "E_EFFECT"
        );
    }
    // Defense in depth when a library caller skipped verification.
    let raw = parse(
        r#"
        rust fn foreign() -> bool = crate::foreign;
        law no_host() { foreign() }
    "#,
    )
    .unwrap();
    let d = check_law(&raw, "no_host").unwrap_err();
    assert_eq!(d.code, "E_EFFECT");
    assert!(d.message.contains("foreign"));
}

#[test]
fn finite_laws_include_both_endpoints_and_all_boolean_combinations() {
    let p = checked(
        r#"
        law unit() { true }
        law all(x: i64 in -3..=4, b: bool, c: bool) { (b || !b) && (c || !c) && x < 5 }
        law top(x: i64 in 9223372036854775806..=9223372036854775807) { x > 0 }
        law bottom(x: i64 in -9223372036854775808..=-9223372036854775807) { x < 0 }
    "#,
    );
    for (name, count) in [("unit", 1), ("all", 32), ("top", 2), ("bottom", 2)] {
        assert_eq!(law_cases(&p[name]).unwrap(), count);
        assert_eq!(check_law(&p, name).unwrap(), count);
    }
    assert_eq!(run(&p, "unit", vec![]).unwrap_err().code, "E_ARG");
    assert_eq!(check_law(&p, "absent").unwrap_err().code, "E_LAW");
}

#[test]
fn first_counterexample_names_the_law_inputs_and_failing_function() {
    for (body, code, detail) in [
        ("x != 1 || !b", "E_LAW", "predicate was false"),
        ("x != 1 || !b || reject(x)", "E_REQUIRES", "reject"),
        ("x != 1 || !b || broken(x)", "E_ENSURES", "broken"),
        ("x != 1 || !b || trap(x)", "E_TRAP", "trap"),
    ] {
        let p = parse(&format!(
            r#"
            fn reject(x: i64) -> bool requires x < 1 {{ true }}
            fn broken(x: i64) -> bool ensures result {{ false }}
            fn trap(x: i64) -> bool {{ 1 / (x - 1) == 0 }}
            law safety(x: i64 in -1..=2, b: bool) {{ {body} }}
        "#
        ))
        .unwrap();
        let error = verify(&p).unwrap_err();
        assert_eq!(error.code, code);
        assert_eq!(error.definition.as_deref(), Some("safety"));
        for needle in ["case 6", "\"x\":1", "\"b\":true", detail] {
            assert!(error.message.contains(needle), "{error}");
        }
    }
}

#[test]
fn invalid_or_excessive_domains_never_pass_vacuously() {
    for (params, code) in [
        ("x: i64 in 2..=1", "E_LAW"),
        (
            "x: i64 in -9223372036854775808..=9223372036854775807",
            "E_LIMIT",
        ),
        ("x: i64 in 0..=50000, y: bool", "E_LIMIT"),
        ("x: i64 in 0..=100000", "E_LIMIT"),
    ] {
        let p = parse(&format!("law bounded({params}) {{ true }}")).unwrap();
        assert_eq!(verify(&p).unwrap_err().code, code);
    }
    let p = parse(&format!("law full(x: i64 in 1..={MAX_CASES}) {{ x >= 1 }}")).unwrap();
    assert_eq!(check_law(&p, "full").unwrap(), MAX_CASES);
}

#[test]
fn nested_acyclic_calls_share_a_depth_limit() {
    let mut src = String::from("fn f0() -> i64 { 1 }\n");
    for n in 1..=35 {
        src.push_str(&format!(
            "fn f{n}() -> i64 {{ f{}() + 0 + 0 + 0 }}\n",
            n - 1
        ));
    }
    let p = checked(&src);
    assert_eq!(run(&p, "f1", vec![]).unwrap(), 1);
    assert_eq!(run(&p, "f35", vec![]).unwrap_err().code, "E_LIMIT");
}

#[test]
fn traps_inside_contracts_identify_the_failed_clause() {
    let p = parse(
        r#"
        fn exact(x: i64) -> bool ensures 8 / x == 2 { true }
        law always_defined(x: i64 in 0..=1) { exact(x) }
    "#,
    )
    .unwrap();
    let d = verify(&p).unwrap_err();
    assert_eq!(d.code, "E_TRAP");
    assert_eq!(d.definition.as_deref(), Some("always_defined"));
    for part in ["\"x\":0", "exact", "ensures clause 1", "division by zero"] {
        assert!(d.message.contains(part), "{d}");
    }
}

#[test]
fn deeply_nested_argument_evaluation_fails_with_a_diagnostic() {
    let mut source = String::from("fn id(x: i64) -> i64 { x } fn f0() -> i64 { 1 } ");
    for i in 1..=6 {
        let nested = format!("{}f{}(){}", "id(".repeat(20), i - 1, ")".repeat(20));
        source.push_str(&format!("fn f{i}() -> i64 {{ {nested} }} "));
    }
    let p = checked(&source);
    assert_eq!(run(&p, "f6", vec![]).unwrap_err().code, "E_LIMIT");
}
