//! Finite floating-point semantics are shared by the evaluator and Rust host.
use serde_json::json;
use std::{fmt::Write as _, fs, path::Path, process::Command};
use viz_lang_compiler::{Body, Expr, Type, compile, parse, render, run, valid_name, verify};

const SOURCE: &str = r#"
    spec fn magnitude(x:f64, y:f64)->f64 {sqrt(x * x + y * y)}
    pub fn distance(x:f64, y:f64)->f64 ensures result >= 0.0 {magnitude(x, y)}
    pub fn scalar(x:f64,y:f64)->f64 {
        let a=to_float(1) + fabs(x);
        let b=fmin(ceil(y), floor(a));
        fmax(a - b, (x % y) / y)
    }
    pub fn div(x:f64,y:f64)->f64 {x / y}
    pub fn rem(x:f64,y:f64)->f64 {x % y}
    pub fn root(x:f64)->f64 {sqrt(x)}
    pub fn flipped(x:f64)->f64 {-x}
    pub fn ignored(x:f64)->bool {true}
    pub fn offset(x:Result<Result<f64,String>, String>)-> Result<f64, String> {
        let v=x??;
        Ok(v - 2.5)
    }
    rust fn external()->Result<String, f64> needs [Data] = crate::external;
    pub fn from_host()->Result<String, f64> needs [Data] {external()}
    pub chart radial(x:f64, y:f64, n:i64) {
    missing gap;
        scatter3d(x, y, distance(x,y) / to_float(n)) as "Scaled radius" when n > 0;
    }
    law triangle() {distance(-3.0,4.0) == 5e0}
    law axes(n:i64 in -10..=10) {distance(to_float(n),0.0)==fabs(to_float(n))}
"#;

#[test]
fn canonical_bits_and_builtin_names_are_stable() {
    for x in [
        0.0,
        -0.0,
        f64::MAX,
        f64::MIN,
        f64::MIN_POSITIVE,
        f64::from_bits(1),
        std::f64::consts::PI,
    ] {
        let p = parse(&format!("fn c()->f64 {{ {x:?} }}")).unwrap();
        assert_eq!(p["c"].ret, Type::F64);
        assert_eq!(p["c"].body, Body::Fn(Expr::Float(x.to_bits())));
        assert_eq!(parse(&render(&p)).unwrap(), p);
        assert_eq!(
            run(&p, "c", vec![]).unwrap().as_f64().unwrap().to_bits(),
            x.to_bits()
        );
    }
    let mut ids = vec![];
    for lit in ["1.0", "1f64", "1.0f64", "10e-1", "1.0e+00", "0.10_0e1"] {
        let p = parse(&format!("fn c()->f64 {{ {lit} }}")).unwrap();
        ids.push(verify(&p).unwrap().facts["c"].id.clone());
    }
    assert!(ids.windows(2).all(|w| w[0] == w[1]));
    for name in ["sqrt", "fabs", "fmin", "fmax", "floor", "ceil", "to_float"] {
        assert!(!valid_name(name));
        assert!(parse(&format!("fn {name}()->f64 {{1.0}}")).is_err());
    }
    let p = parse(SOURCE).unwrap();
    let report = verify(&p).unwrap();
    assert_eq!(report.laws["axes"].cases, 21);
    assert!(report.facts["scalar"].calls.is_empty());
    assert_eq!(
        report.facts["axes"].calls.iter().next().unwrap(),
        "distance"
    );
    assert_eq!(parse(&render(&p)).unwrap(), p);
}

#[test]
fn invalid_literals_types_or_arities_are_rejected() {
    for lit in ["1e999", "-1.0e+999", "1.0f32", "2f32", "0b10f64", "1.0i64"] {
        assert!(parse(&format!("fn f()->f64 {{{lit}}}")).is_err(), "{lit}");
    }
    for (source, code) in [
        ("fn f()->f64 {1}", "E_TYPE"),
        ("fn f()->i64 {1.0}", "E_TYPE"),
        ("fn f()->f64 {1.0 + 2}", "E_TYPE"),
        ("fn f()->bool {1 < 2.0}", "E_TYPE"),
        ("fn f()->bool {1 == 1.0}", "E_TYPE"),
        ("fn f()->f64 {to_float(1.0)}", "E_TYPE"),
        ("fn f()->f64 {fabs(1)}", "E_TYPE"),
        ("fn f()->f64 {fmax(1.0)}", "E_ARITY"),
        ("fn f()->f64 {sqrt(1.0, 2.0)}", "E_ARITY"),
    ] {
        let p = parse(source).unwrap();
        assert_eq!(verify(&p).unwrap_err().code, code, "{source}");
    }
    assert!(parse("law l(x:f64){true}").is_err());
    assert_eq!(compile("").unwrap_err().code, "E_EMPTY");
}

#[test]
fn failures_and_signed_zero_follow_value_semantics() {
    let p = parse(SOURCE).unwrap();
    for (name, args) in [
        ("root", vec![json!(-1.0)]),
        ("distance", vec![json!(f64::MAX), json!(1.0)]),
        ("div", vec![json!(1.0), json!(-0.0)]),
        ("div", vec![json!(0.0), json!(0.0)]),
        ("rem", vec![json!(1.0), json!(0.0)]),
    ] {
        assert_eq!(run(&p, name, args).unwrap_err().code, "E_TRAP");
    }
    assert_eq!(
        run(&p, "distance", vec![json!(3), json!(4.0)]).unwrap(),
        json!(5.0)
    );
    assert_eq!(
        run(&p, "ignored", vec![json!("NaN")]).unwrap_err().code,
        "E_ARG"
    );
    assert_eq!(
        run(&p, "offset", vec![json!({"Ok":{"Ok":2.5}})]).unwrap(),
        json!({"Ok":0.0})
    );
    let zero =
        parse("fn lo()->f64 {fmin(-0.0,0.0)} fn hi()->f64 {fmax(0.0,-0.0)} law zero(){lo()==hi()}")
            .unwrap();
    verify(&zero).unwrap();
    assert!(
        run(&zero, "lo", vec![])
            .unwrap()
            .as_f64()
            .unwrap()
            .is_sign_negative()
    );
    assert!(
        run(&zero, "hi", vec![])
            .unwrap()
            .as_f64()
            .unwrap()
            .is_sign_positive()
    );
}

#[test]
fn emitted_arithmetic_matches_interpreter_and_rejects_nonfinite_host_values() {
    let p = parse(SOURCE).unwrap();
    let module = compile(SOURCE).unwrap();
    let mut source = format!("#![forbid(unsafe_code)]\nmod generated {{ {module} }}\n");
    source.push_str(
        r#"
        fn external() -> Result<String,f64> {Err(f64::INFINITY)}
        #[test]
        fn verify_host(){
            use generated::*;
            assert!(std::panic::catch_unwind(|| ignored(f64::NAN)).is_err());
            assert!(std::panic::catch_unwind(|| ignored(f64::INFINITY)).is_err());
            assert!(std::panic::catch_unwind(|| offset(Ok(Ok(f64::NEG_INFINITY)))).is_err());
            assert!(std::panic::catch_unwind(from_host).is_err());
            assert!(std::panic::catch_unwind(|| root(-0.25)).is_err());
            assert_eq!(flipped(0.0).to_bits(),(-0.0f64).to_bits());
            assert_eq!(offset(Ok(Ok(9.0))),Ok(6.5));
            assert_eq!(radial(3.0,4.0,2), [Some([3.0,4.0,2.5])]);
            assert_eq!(radial(3.0,4.0,0), [None]);
            assert!(std::panic::catch_unwind(|| radial(f64::NAN,4.0,0)).is_err());
    "#,
    );
    for name in ["distance", "scalar", "div", "rem"] {
        for (x, y) in [
            (3.0, 4.0f64),
            (-2.5, 1.25),
            (2.0, -0.0),
            (0.0, -1.0),
            (1e-100, 1e-200),
            (f64::MAX, 0.5),
        ] {
            let inputs = format!(
                "f64::from_bits({}),f64::from_bits({})",
                x.to_bits(),
                y.to_bits()
            );
            match run(&p, name, vec![json!(x), json!(y)]) {
                Ok(v) => writeln!(
                    source,
                    "assert_eq!({name}({inputs}).to_bits(),{});",
                    v.as_f64().unwrap().to_bits()
                )
                .unwrap(),
                Err(e) => {
                    assert_eq!(e.code, "E_TRAP");
                    writeln!(
                        source,
                        "assert!(std::panic::catch_unwind(|| {name}({inputs})).is_err());"
                    )
                    .unwrap();
                }
            }
        }
    }
    source.push('}');
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("float-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("host.rs");
    fs::write(&file, source).unwrap();
    for level in ["0", "3"] {
        let binary = dir.join(format!("test{level}{}", std::env::consts::EXE_SUFFIX));
        let out = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "--test", "-Dwarnings"])
            .arg(format!("-Copt-level={level}"))
            .arg(&file)
            .arg("-o")
            .arg(&binary)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let out = Command::new(&binary).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn integer_only_modules_do_not_pay_for_float_helpers() {
    let plain = compile("pub fn twice(x:i64)->i64{x * 2}").unwrap();
    assert!(!plain.contains("__ChFloatOps"));
    for src in [
        "fn neg(x:f64)->f64{-x}",
        "law x(){1.0 + 2.0 == 3.0}",
        "law x(a:i64 in 0..=3){ to_float(a) + to_float(a) == to_float(2 * a) }",
    ] {
        assert!(compile(src).unwrap().contains("__ChFloatOps"));
    }
}

#[test]
fn charts_run_checked_geometry_only_for_selected_rows() {
    let p = parse(SOURCE).unwrap();
    let report = verify(&p).unwrap();
    assert_eq!(
        report.facts["radial"].calls.iter().next().unwrap(),
        "distance"
    );
    let points = viz_lang_compiler::project(
        &p,
        "radial",
        &[
            json!([3, 4.0, 2]),
            json!([3.0, 4.0, 0]),
            json!({"x":null,"y":4.0,"n":1}),
            json!([-5.0, 12.0, 1]),
        ],
    )
    .unwrap();
    assert_eq!(
        points,
        vec![vec![
            Some([3.0, 4.0, 2.5]),
            None,
            None,
            Some([-5.0, 12.0, 13.0])
        ]]
    );
    let trap = viz_lang_compiler::project(&p, "radial", &[json!([f64::MAX, 1.0, 2])]).unwrap_err();
    assert_eq!(trap.code, "E_TRAP");
    assert_eq!(trap.details.unwrap()["series"], "Scaled radius");
}
