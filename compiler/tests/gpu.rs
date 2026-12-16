use serde_json::json;
use viz_lang_compiler::{Program, lower_gpu, parse, project, verify};

fn checked(src: &str) -> Program {
    let program = parse(src).unwrap();
    verify(&program).unwrap();
    program
}

const SHAPE: &str = r#"
fn radius(x:f64,y:f64)->f64 {sqrt(x*x+y*y)}
fn enabled(x:f64,y:f64)->bool {y==0.0 || (x>0.0 && x/y>0.0)}
spec fn shade(x:f64,y:f64)->f64 {
    let big=x*x;
    if big > 4.0 { 2.0 } else { ceil(fabs(y)) }
}
pub chart shape(active:f64,output:f64) {
    missing reject;
    compute gpu;
    scatter3d(active,output,radius(active,output)) when active>0.0;
    scatter3d(active,output,if enabled(active,output){floor(output)}else{0.0});
    scatter3d(active,sqrt(output),if output==0.0 {0.0}else{fmin(active,output)%output});
    scatter3d(active,shade(active,output),fmax(active,-output));
}
"#;

#[test]
fn emits_one_lane_per_row_and_one_slot_per_mark() {
    let p = checked(SHAPE);
    let shader = lower_gpu(&p, "shape").unwrap();
    assert!(shader.contains("@group(0) @binding(0) var<storage, read> inputs: array<f32>"));
    assert!(shader.contains("@group(0) @binding(1) var<storage, read_write> output: array<vec4f>"));
    assert!(shader.contains("@compute @workgroup_size(64)"));
    assert!(shader.contains("arrayLength(&inputs) / 2u"));
    assert!(shader.contains("base = row * 4u"));
    for i in 0..4 {
        assert!(shader.contains(&format!("fn mark{i}(row: u32)")));
        assert!(shader.contains(&format!("output[base + {i}u]")));
    }
    assert_eq!(shader.matches("failed = false;").count(), 4);
    assert_eq!(shader.matches("-1.0f), failed").count(), 4);
    let points = project(&p, "shape", &[json!([3., 4.]), json!([-2., 0.])]).unwrap();
    assert_eq!(points[0], [Some([3., 4., 5.]), None]);
    assert_eq!(points[1], [Some([3., 4., 4.]), Some([-2., 0., 0.])]);
    assert_eq!(points[2], [Some([3., 2., 3.]), Some([-2., 0., 0.])]);
    assert_eq!(points[3], [Some([3., 2., 3.]), Some([-2., 0., 0.])]);
}

#[test]
fn user_identifiers_labels_and_unrelated_declarations_never_enter_wgsl() {
    let shader = lower_gpu(&checked(SHAPE), "shape").unwrap();
    let renamed = SHAPE
        .replace("active", "v0")
        .replace("output", "main")
        .replace("radius", "bounded")
        .replace("enabled", "mark0")
        .replace(
            "missing reject;",
            r#"missing reject; title "x) // custom";"#,
        )
        .replace("compute gpu;", "");
    let p = checked(&format!(
        "rust fn ignored()->String needs [IO] = crate::ignored; {renamed}"
    ));
    assert_eq!(lower_gpu(&p, "shape").unwrap(), shader);
    assert_eq!(lower_gpu(&p, "ignored").unwrap_err().code, "E_CHART");
    assert_eq!(lower_gpu(&p, "absent").unwrap_err().code, "E_UNKNOWN");
}

#[test]
fn filters_and_conditional_rhs_use_branches_even_with_invalid_math() {
    let p = checked(
        r#"
    chart c(x:f64,y:f64) {
        missing reject;
        rows |> filter(y!=0.0 && x/y>0.0)
             |> mutate(v=if y<0.0 {x}else{sqrt(y)})
             |> line(x,v);
        line(x,if !(x==0.0 || y/x>1.0) {x/y}else{0.0});
    }"#,
    );
    let s = lower_gpu(&p, "c").unwrap();
    let a = s
        .split_once("fn mark0(")
        .unwrap()
        .1
        .split_once("fn mark1(")
        .unwrap()
        .0;
    assert!(a.find("if (").unwrap() < a.find("divide(").unwrap());
    assert!(a.find("return vec4f(0.0f)").unwrap() < a.find("root(").unwrap());
    assert!(a.contains("else {"));
    assert!(a.contains(", 0.0f, 1.0f)"));
    assert!(s.contains("if (y == 0.0f) { return reject_value(); }"));
    assert!(s.contains("if (x < 0.0f) { return reject_value(); }"));
}

#[test]
fn restrictions_fail_explicitly_and_preserve_the_source() {
    for src in [
        "chart c(x:i64){missing reject; line(to_float(x),0.0);}",
        "chart c(x:f64,flag:bool){missing reject;line(x,x) when flag;}",
        "chart c(x:f64){missing reject;line(x,to_float(1));}",
        "chart c(x:f64){missing reject;line(x,x) when \"x\"==\"x\";}",
        "fn g(x:f64)->f64 requires x>=0.0 {x} chart c(x:f64){missing reject;line(x,g(x));}",
        "fn g(x:f64)->f64 ensures result>=0.0 {x} chart c(x:f64){missing reject;line(x,g(x));}",
        "fn g(x:f64)->Result<f64,bool>{Ok(x)} chart c(x:f64){missing reject;line(x,x) when g(x)==Ok(x);}",
        "chart c(x:f64){missing reject; data rows |> summarize(avg=mean(x)); line(group_index,avg);}",
    ] {
        let p = checked(src);
        let snapshot = p.clone();
        let e = lower_gpu(&p, "c").unwrap_err();
        assert_eq!(e.code, "E_GPU_SUBSET", "{src}");
        assert_eq!(e.definition.as_deref(), Some("c"));
        assert_eq!(p, snapshot);
    }
    for prefix in [
        "rust fn g(x:f64)->f64 needs [IO] = crate::g;",
        "fn g(x:f64)->f64 needs [IO] {x}",
    ] {
        let p = parse(&format!(
            "{prefix} chart c(x:f64){{missing reject;line(x,g(x));}}"
        ))
        .unwrap();
        assert_eq!(verify(&p).unwrap_err().code, "E_EFFECT");
        assert_eq!(lower_gpu(&p, "c").unwrap_err().code, "E_GPU_SUBSET");
    }
}

#[test]
fn narrowing_failures_are_observable_only_on_executed_paths() {
    let p = checked("chart c(x:f64){missing reject;line(x,if x>0.0 {1e300}else{1e-300});}");
    let shader = lower_gpu(&p, "c").unwrap();
    let body = shader.split_once("fn mark0(").unwrap().1;
    assert_eq!(body.matches("reject_value()").count(), 2);
    assert!(body.find("if (").unwrap() < body.find("reject_value()").unwrap());
    assert!(!shader.contains("inf"));
}

#[test]
fn exponential_inlining_stops_at_the_shader_budget() {
    let mut source = "fn f0(x:f64)->f64{x}".to_owned();
    for i in 0..14 {
        source.push_str(&format!("fn f{}(x:f64)->f64{{f{i}(x)+f{i}(x)}}", i + 1));
    }
    source.push_str("chart c(x:f64){missing reject;line(x,f14(x));}");
    assert_eq!(
        lower_gpu(&checked(&source), "c").unwrap_err().code,
        "E_GPU_LIMIT"
    );
}
