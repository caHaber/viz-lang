//! Pipeline syntax lowers to existing calls, let expressions and mark guards.
use serde_json::json;
use std::{fs, path::Path, process::Command};
use viz_lang_compiler::{Program, compile, parse, project, render, run, valid_name, verify};

fn equivalent(piped: &str, explicit: &str) -> Program {
    let pipeline = parse(piped).unwrap();
    let expanded = parse(explicit).unwrap();
    assert_eq!(pipeline, expanded);
    assert_eq!(
        verify(&pipeline).unwrap().facts,
        verify(&expanded).unwrap().facts
    );
    let canonical = render(&pipeline);
    assert!(!canonical.contains("|>"));
    assert_eq!(parse(&canonical).unwrap(), pipeline);
    assert_eq!(compile(piped).unwrap(), compile(explicit).unwrap());
    pipeline
}

const HELPERS: &str = r#"
    fn sum(x:i64,y:i64)->i64{x+y}
    fn double(x:i64)->i64{x*2}
    fn valid(x:i64)->Result<i64, String>{
        if x >= 0 { Ok(x) } else { Err("negative") }
    }
    fn flip(flag:bool)->bool{!flag}
"#;
#[test]
fn pipes_bind_lowest_and_pass_the_left_value_first() {
    let piped = r#"
        fn f(x:i64)->i64{x + 1 |> sum(2) |> double()}
        fn g(x:i64)->Result<i64, String>{let y=x |> valid()?; y |> double() |> Ok()}
        fn h(x:i64)->bool{x < 0 || x > 5 |> flip()}
        fn j(x:f64)->f64{x |> fabs() |> fmin(1.0) |> sqrt()}
        law ceiling(){j(2.0)==1.0}
    "#;
    let explicit = r#"
        fn f(x:i64)->i64{double(sum(x + 1, 2))}
        fn g(x:i64)->Result<i64, String>{let y=valid(x)?; Ok(double(y))}
        fn h(x:i64)->bool{flip(x < 0 || x > 5)}
        fn j(x:f64)->f64{sqrt(fmin(fabs(x),1.0))}
        law ceiling(){j(2.0)==1.0}
    "#;
    let p = equivalent(
        &format!("{HELPERS}{piped}"),
        &format!("{HELPERS}{explicit}"),
    );
    assert_eq!(run(&p, "f", vec![json!(5)]).unwrap(), 16);
    assert_eq!(
        run(&p, "g", vec![json!(-1)]).unwrap(),
        json!({"Err":"negative"})
    );
    assert_eq!(run(&p, "g", vec![json!(1)]).unwrap(), json!({"Ok":2}));
    assert_eq!(run(&p, "h", vec![json!(-1)]).unwrap(), false);
    assert_eq!(run(&p, "j", vec![json!(-0.25)]).unwrap(), 0.5);
    let p = parse("fn subtract(x:i64, y:i64)->i64{x-y} fn f()->i64{9 |> subtract(2)}").unwrap();
    verify(&p).unwrap();
    assert_eq!(run(&p, "f", vec![]).unwrap(), 7);
}

const PIPED: &str = r#"
    pub chart profile(t:i64,x:f64,active:bool) {
    missing gap;
        rows |> filter(active)
             |> mutate(depth = 4.0 / x)
             |> mutate(distance = depth |> fabs())
             |> line(t |> to_float(), distance) as "Depth";
        rows |> line(to_float(t), x) as "Raw";
    }
"#;
const EXPANDED: &str = r#"
    pub chart profile(t:i64,x:f64,active:bool) {
    missing gap;
        line(
            {let depth=4.0/x; let distance=fabs(depth); to_float(t)},
            {let depth=4.0/x; let distance=fabs(depth); distance}
        ) as "Depth" when active;
        line(to_float(t), x) as "Raw";
    }
"#;
#[test]
fn a_filter_guards_every_derived_column_of_its_own_series() {
    let p = equivalent(PIPED, EXPANDED);
    let rows = [
        json!([1, 0.0, false]),
        json!([2, -2.0, true]),
        json!([3, null, true]),
    ];
    let marks = project(&p, "profile", &rows).unwrap();
    assert_eq!(marks[0], vec![None, Some([2.0, 2.0, 0.0]), None]);
    assert_eq!(
        marks[1],
        vec![Some([1.0, 0.0, 0.0]), Some([2.0, -2.0, 0.0]), None]
    );
    let e = project(&p, "profile", &[json!([1, 0.0, true])]).unwrap_err();
    assert_eq!(e.code, "E_TRAP");
    assert_eq!(e.details.unwrap()["series"], "Depth");
}
#[test]
fn row_stage_words_stay_ordinary_names_elsewhere() {
    for word in ["rows", "filter", "mutate"] {
        assert!(valid_name(word));
    }
    let p =
        parse("fn rows(filter:i64)->i64 { let mutate=filter+1; mutate } fn f()->i64{1 |> rows()}")
            .unwrap();
    verify(&p).unwrap();
    assert_eq!(run(&p, "f", vec![]).unwrap(), 2);
    equivalent(
        "chart c(rows:f64) { missing gap; rows |> line(rows, rows);}",
        "chart c(rows:f64) { missing gap; line(rows, rows);}",
    );
}

#[test]
fn malformed_pipelines_fail_before_publication() {
    for body in [
        "rows |> filter(active) |> filter(active) |> line(t,x);",
        "rows |> mutate(y=x) |> filter(active) |> line(t,y);",
        "rows |> filter(active) |> line(t,x) when active;",
        "rows |> mutate(y=x) |> mutate(y=x) |> line(t,y);",
        "rows |> mutate(y=x,z=x) |> line(t,y);",
        "rows |> mutate(x) |> line(t,x);",
        "rows |> filter(active, active) |> line(t,x);",
        "rows |> filter() |> line(t,x);",
        "rows |> filter(active);",
        "rows |> title \"Title\";",
        "rows |> line(t,x) |> filter(active);",
        "rows |> scatter(t);",
        "rows | > line(t,x);",
    ] {
        let source = format!("chart c(t:f64,x:f64,active:bool){{ missing gap; {body}}}");
        assert!(parse(&source).is_err(), "{body}");
    }
    for (body, code) in [
        ("rows |> mutate(x=t) |> line(t,x);", "E_BIND"),
        ("rows |> mutate(z=unknown) |> line(t,x);", "E_BIND"),
        ("rows |> filter(t) |> line(t,x);", "E_TYPE"),
        ("rows |> mutate(z=x) |> line(t,z); line(t,z);", "E_BIND"),
    ] {
        let p = parse(&format!("chart c(t:f64,x:f64){{ missing gap; {body}}}")).unwrap();
        assert_eq!(verify(&p).unwrap_err().code, code, "{body}");
    }
    for value in [
        "x |> f",
        "x |> crate::f()",
        "x |> (f())",
        "x | > f()",
        "x |> f(,)",
    ] {
        assert!(
            parse(&format!("fn f(x:i64)->i64{{{value}}}")).is_err(),
            "{value}"
        );
    }
}

#[test]
fn expanded_call_trees_obey_projection_limits() {
    let source = |n| {
        format!(
            "fn f(x:i64)->i64{{x}} fn g(x:i64)->i64{{ x {} }}",
            "|> f() ".repeat(n)
        )
    };
    let p = parse(&source(31)).unwrap();
    assert_eq!(parse(&render(&p)).unwrap(), p);
    for n in [32, 48, 1600] {
        assert_eq!(parse(&source(n)).unwrap_err().code, "E_PARSE");
    }
    let mutations = (0..49)
        .map(|i| format!(" |> mutate(x{i}=1.0)"))
        .collect::<String>();
    assert!(
        parse(&format!(
            "chart c(t:f64){{ missing gap;  rows {mutations} |> line(t,t); }}"
        ))
        .is_err()
    );
}

#[test]
fn rust_backend_evaluates_filter_before_mutations() {
    let generated = compile(PIPED).unwrap();
    let tests = r#"
        fn main() {
            assert_eq!(generated::profile(1,0.0,false),[None,Some([1.0,0.0,0.0])]);
            assert_eq!(generated::profile(2,-2.0,true),[Some([2.0,2.0,0.0]),Some([2.0,-2.0,0.0])]);
        }
    "#;
    let source = format!("#![forbid(unsafe_code)]\nmod generated {{ {generated} }}\n{tests}");
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("pipe-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("pipeline.rs");
    fs::write(&file, source).unwrap();
    let binary = dir.join(format!("pipeline{}", std::env::consts::EXE_SUFFIX));
    let out = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
        .args(["--edition=2024", "-O", "-Dwarnings"])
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
        String::from_utf8_lossy(&out.stderr)
    );
    fs::remove_dir_all(dir).unwrap();
}
