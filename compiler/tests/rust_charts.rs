use viz_lang_compiler::compile;

const SOURCE: &str = r#"
pub chart iris_row(sepal: f64, petal: f64) {
    missing reject;
    title "Iris measurements";
    rows |> filter(petal > 0.0) |> line(sepal, petal) as "flowers";
}

pub chart iris_summary(species: String, petal: f64) {
    missing drop;
    data rows |> group_by(species) |> summarize(mean_petal = mean(petal), flowers = count());
    line(group_index, mean_petal) as "mean petal length";
}
"#;

#[test]
fn rust_emits_typed_row_chart_and_bound_summary_chart() {
    let output = compile(SOURCE).unwrap();
    assert!(output.contains("pub fn iris_row("));
    assert!(output.contains("__viz_sepal: ::core::primitive::f64"));
    assert!(output.contains("__viz_petal: ::core::primitive::f64"));
    assert!(output.contains("if (::core::clone::Clone::clone(&__viz_petal))"));
    assert!(output.contains(
        "pub fn iris_summary(rows: &[::viz_runtime::Row]) -> ::viz_runtime::ChartResult"
    ));
    assert!(output.contains("::viz_runtime::bind("));
    assert!(output.contains("missing drop"));
    assert!(output.contains("group_by(species)"));
}

#[test]
fn ordinary_chart_emission_has_no_viz_runtime_dependency() {
    let output =
        compile(r#"pub chart point(x: f64, y: f64) { missing gap; scatter(x, y); }"#).unwrap();
    assert!(output.contains("pub fn point("));
    assert!(output.contains("__viz_x: ::core::primitive::f64"));
    assert!(!output.contains("viz_runtime"));
}
