use viz_lang_compiler::{Body, Expr, Program, Type, parse, render, render_def, valid_name};

fn round_trip(input: &str) -> Program {
    let program = parse(input).unwrap_or_else(|error| panic!("{error}\n{input}"));
    let text = render(&program);
    let again = parse(&text).unwrap_or_else(|error| panic!("{error}\n{text}"));
    assert_eq!(program, again, "{text}");
    assert_eq!(render(&again), text);
    program
}

fn rejected(input: &str) {
    let error = parse(input).expect_err(input);
    assert_eq!(error.code, "E_PARSE", "{error}");
}

#[test]
fn declarations_keep_each_obligation_and_capability() {
    let p = round_trip(
        r#"
        // Source order is irrelevant.
        rust fn read(s: String) -> Result<i64, String> needs [IO] = crate::io::read;
        pub fn add(x: i64,) -> i64 needs [Log, Clock,]
            requires x >= 0
            requires x < 1000
            ensures result >= x
            ensures result < 1001
        {
            let y = x + 1;
            y
        }
        law bounded(x: i64 in -3..=4, b: bool,) {
            if b { x >= -3 } else { x <= 4 }
        }
        law always() { true }
    "#,
    );
    let add = &p["add"];
    assert!(add.public);
    assert_eq!(add.requires.len(), 2);
    assert_eq!(add.ensures.len(), 2);
    assert_eq!(
        add.needs.iter().map(String::as_str).collect::<Vec<_>>(),
        ["Clock", "Log"]
    );
    assert_eq!(
        render_def(add),
        concat!(
            "pub fn add(x: i64) -> i64 needs [Clock, Log]\n",
            "    requires x >= 0\n",
            "    requires x < 1000\n",
            "    ensures result >= x\n",
            "    ensures result < 1001\n",
            "{\n    let y = x + 1;\n    y\n}\n"
        )
    );
    assert_eq!(p["read"].body, Body::Rust("crate::io::read".into()));
    assert_eq!(p["read"].ret.to_string(), "Result<i64, String>");
    assert_eq!(p["bounded"].ret, Type::Bool);
    assert_eq!(p["bounded"].params[0].range, Some((-3, 4)));
    assert_eq!(p["bounded"].params[1].range, None);
    assert!(p["always"].params.is_empty());
    assert_eq!(render(&round_trip("// no declarations")), "");
}

#[test]
fn grouping_and_precedence_survive_rendering() {
    for s in [
        "a - (b - c)",
        "(a + b) * c",
        "a + (b + c)",
        "a / (b % c)",
        "a % (b * c)",
        "a * (b / c)",
        "-(a * -b)",
        "a != b && (c || d)",
        "(a < b) == (b > c)",
        "!(a == b) || b <= c && c >= 9",
        "- - -1",
        "-({3})",
        "(if a { b } else { c }) + d",
        "if a { let b = 9; b } else if c { 4 } else { -4 }",
        "{ let a = { let x = 3; x }; let b = a; b }",
        "(foo(a) + bar(b))?",
        "-read(x)??",
        "(-1)?",
        "(if b { Ok(1) } else { Err(2) })?",
    ] {
        round_trip(&format!("fn f() -> i64 {{ {s} }}"));
    }
    let p = round_trip("fn f() -> i64 { 1 + 2 * 3 }");
    assert_eq!(
        p["f"].body,
        Body::Fn(Expr::Binary(
            "+".into(),
            Box::new(Expr::Int(1)),
            Box::new(Expr::Binary(
                "*".into(),
                Box::new(Expr::Int(2)),
                Box::new(Expr::Int(3))
            ))
        ))
    );
}

#[test]
fn contracts_end_before_the_function_body() {
    let p = round_trip(
        r#"
        fn id(x: bool) -> bool requires x ensures result { x }
        fn nested(x: Result<Result<i64, String>, String>) -> Result<i64, String>
            ensures if true { result == Ok(3) } else { false }
        {
            let y = x??;
            if y > 0 { Ok(y) } else { Err("bad") }
        }
    "#,
    );
    assert_eq!(p["id"].requires, [Expr::Var("x".into())]);
    assert_eq!(p["id"].ensures, [Expr::Var("result".into())]);
    assert_eq!(
        p["nested"].params[0].ty.to_string(),
        "Result<Result<i64, String>, String>"
    );
}

#[test]
fn literal_values_survive_projection() {
    let p = round_trip(
        r##"
        fn text() -> String { "🛠\n\t\0\r\\\"\u{7f}" }
        fn raw() -> String { r#"foo "}])#" bar"# }
        fn lo() -> i64 { -9223372036854775808 }
        fn hi() -> i64 { 9_223_372_036_854_775_807i64 }
        fn radix() -> i64 { 0b1 + 0o7 + 0x7f }
        law extremes(x: i64 in -9223372036854775808..=9223372036854775807) { true }
    "##,
    );
    assert_eq!(p["lo"].body, Body::Fn(Expr::Int(i64::MIN)));
    assert_eq!(p["hi"].body, Body::Fn(Expr::Int(i64::MAX)));
    assert_eq!(p["extremes"].params[0].range, Some((i64::MIN, i64::MAX)));
    assert_eq!(
        p["text"].body,
        Body::Fn(Expr::Str("🛠\n\t\0\r\\\"\u{7f}".into()))
    );
}

#[test]
fn names_are_safe_for_rust_and_viz_lang() {
    for name in ["zero", "Foo_Bar", "x1", "_unused"] {
        assert!(valid_name(name));
        round_trip(&format!("fn {name}() -> i64 {{ 1 }}"));
    }
    for name in [
        "",
        "_",
        "foo ",
        "1x",
        "bad()",
        "self",
        "gen",
        "type",
        "x::y",
        "r#type",
        "r#good",
        "hey👋",
        "café",
        "rust",
        "law",
        "needs",
        "requires",
        "ensures",
        "result",
        "Ok",
        "Err",
        "x // comment",
        "x\n",
        "x-y",
    ] {
        assert!(!valid_name(name), "{name}");
    }
    for s in [
        "fn café() -> i64 { 1 }",
        "fn r#foo() -> i64 { 1 }",
        "fn gen() -> i64 { 0 }",
        "fn Ok(x: i64) -> i64 { x }",
        "fn f(result: i64) -> i64 { 1 }",
        "fn f() -> bool requires result { true }",
        "fn f() -> i64 { result }",
        "fn f() -> i64 { let result = 1; result }",
        "fn f() -> i64 { r#good }",
        "fn f() -> i64 { r#Ok(1) }",
        "fn f() -> i64 { let Err = 1; 1 }",
    ] {
        rejected(s);
    }
}

#[test]
fn errors_identify_the_definition_and_position() {
    let err = parse("fn one() -> i64 { 1 }\nfn two() -> i64 {\n  x ^ 2\n}").unwrap_err();
    assert_eq!(err.definition.as_deref(), Some("two"));
    assert_eq!(err.location, Some((3, 5)));
    let err = parse("law keep() { true }\nfn keep() -> bool { true }").unwrap_err();
    assert_eq!(err.definition.as_deref(), Some("keep"));
    assert_eq!(err.location, Some((2, 1)));
    assert!(err.message.contains("duplicate"));
}

#[test]
fn reject_lossy_or_unsupported_declarations() {
    for s in [
        "fn dup() -> i64 { 1 } fn dup() -> i64 { 2 }",
        "fn a() -> i64 needs [A, A] { 0 }",
        "fn a() -> i64 needs [A] needs [B] { 0 }",
        "fn f() -> i64 requires true; { 1 }",
        "pub law l() { true }",
        "law l(x: i64) { true }",
        "law l(x: bool in 0..=1) { true }",
        "law l(x: i64 in 0..3) { true }",
        "law l(x: String) { true }",
        "law l() -> bool { true }",
        "law l() needs [IO] { true }",
        "law l() requires true { true }",
        "fn bad(x: i64 in 1..=3) -> i64 { x }",
        "fn bad(x: &str) -> i64 { 0 }",
        "fn bad<T>() -> T { x }",
        "fn bad() -> Result<i64> { 1 }",
        "pub rust fn f() -> i64 needs [IO] = crate::f;",
        "rust fn f() -> i64 requires true = crate::f;",
        "rust fn f() -> i64 = crate::f();",
        "rust fn f() -> i64 = crate::f::<i64>;",
        "rust fn f() -> i64 = ::abc::f;",
        "rust fn f() -> i64 = self::f;",
        "rust fn f() -> i64 = f;",
        "rust fn f() -> i64 = x::crate::f;",
        "rust fn f() -> i64 = r#abc::f;",
        "rust fn f() -> i64 = crate::f",
        "fn f() -> i64 { 1 } dangling",
        "#[cfg(test)] fn f() -> i64 { 1 }",
    ] {
        rejected(s);
    }
}

#[test]
fn reject_lossy_or_unsupported_expressions() {
    for s in [
        "",
        "1;",
        "let x = 1;",
        "x; 1",
        "; 1",
        "2; 1",
        "let mut x = 1; x",
        "let _ = 1; 1",
        "let x: i64 = 1; x",
        "let x; x",
        "let x = 1 else { 0 }; x",
        "let x @ y = 1; x",
        "let ref x = 1; x",
        "let (a,b) = x; a",
        "if true { 1 }",
        "foo.bar()",
        "foo.field",
        "foo::bar()",
        "foo::bar",
        "foo::<i64>(1)",
        "foo!(1)",
        "crate::f()",
        "(foo)(1)",
        "<T as Tr>::f()",
        "self",
        "return 1",
        "x as i64",
        "&x",
        "unsafe { 1 }",
        "async { 1 }",
        "loop { break 1 }",
        "'outer: { 1 }",
        "x = 1",
        "x += 1",
        "x | y",
        "x << 1",
        "x ^ 3",
        "*x",
        "1.25f32",
        "1u32",
        "9223372036854775808",
        "-9223372036854775809",
        "'x'",
        "b\"bytes\"",
        "\"bad\"suffix",
        "#[ignore] 1",
        "#[ignore] let x = 1; x",
        "[1,2]",
        "(1,)",
    ] {
        rejected(&format!("fn bad() -> i64 {{ {s} }}"));
    }
}

#[test]
fn reject_excessive_work_before_recursive_passes() {
    rejected(&" ".repeat((1 << 20) + 1));
    rejected(&format!("fn f() -> bool {{ {}true }}", "!".repeat(30000)));
    rejected(&format!("fn f() -> bool {{ {}true }}", "!".repeat(48)));
    rejected(&format!(
        "fn f() -> i64 {{ {}1{} }}",
        "(".repeat(5000),
        ")".repeat(5000)
    ));
    rejected(&format!("fn f() -> i64 {{ {} }}", "9".repeat(2000)));
    rejected(&format!(
        "fn f() -> {}i64{} {{ x }}",
        "Result<i64,".repeat(17),
        ">".repeat(17)
    ));
    let args = (0..17)
        .map(|i| format!("x{i}: bool"))
        .collect::<Vec<_>>()
        .join(",");
    rejected(&format!("law l({args}) {{ true }}"));
    let args = (0..33)
        .map(|i| format!("x{i}: bool"))
        .collect::<Vec<_>>()
        .join(",");
    rejected(&format!("fn f({args}) -> bool {{ true }}"));
    round_trip(&format!("fn f() -> bool {{ {}true }}", "!".repeat(47)));
}

#[test]
fn malformed_expressions_within_the_token_budget_terminate() {
    for prefix in [
        "!", "&", "return ", "if ", "break ", "||", "<", "while ", "let ", "match ", "yield ",
        "move ",
    ] {
        let n = if prefix.chars().all(|c| c.is_ascii_punctuation()) {
            232 / prefix.len()
        } else {
            232
        };
        rejected(&format!("fn f() -> bool {{ {}true }}", prefix.repeat(n)));
    }
    for infix in [" = ", " + ", " < "] {
        let s = format!("fn f() -> i64 {{ {}x }}", format!("x{infix}").repeat(110));
        rejected(&s);
    }
}
