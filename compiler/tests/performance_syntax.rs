use viz_lang_compiler::{Body, parse, render};

#[test]
fn performance_contract_round_trips_and_points_aliases_scatter() {
    let source = r#"
        pub chart point(x: f64, y: f64) {
            compute gpu;
            missing reject;
            performance {
                resident gpu;
                max_readback 0.bytes;
                max_upload 1_234.bytes;
                max_storage 456.bytes;
                max_allocations 3;
                complexity linear;
            };
            points(x, y);
        }
    "#;
    let program = parse(source).unwrap();
    let Body::Chart(plot) = &program["point"].body else {
        panic!("expected chart")
    };
    assert_eq!(plot.kind.name(), "scatter");
    let text = render(&program);
    assert!(text.contains("scatter(x, y)"));
    assert!(text.contains("max_upload 1234.bytes;"));
    assert_eq!(parse(&text).unwrap(), program);
}

#[test]
fn old_plot_json_omits_optional_performance() {
    let program = parse("chart p(x: f64, y: f64) { missing reject; scatter(x, y); }").unwrap();
    let Body::Chart(plot) = &program["p"].body else {
        panic!("expected chart")
    };
    let json = serde_json::to_value(plot).unwrap();
    assert!(json.get("performance").is_none());
    let old: viz_lang_compiler::Plot = serde_json::from_value(json).unwrap();
    assert_eq!(&old, plot);
}

#[test]
fn performance_blocks_reject_empty_duplicate_unknown_and_bad_units() {
    for source in [
        "performance { }",
        "performance { resident gpu; resident gpu; };",
        "performance { wat; }",
        "performance { max_upload 3; }",
        "performance { max_storage 3.kib; }",
        "performance { max_allocations 2.bytes; }",
        "performance { complexity quadratic; }",
    ] {
        let input =
            format!("chart p(x: f64, y: f64) {{ missing reject; {source} scatter(x, y); }}");
        assert!(parse(&input).is_err(), "accepted {input}");
    }
}
