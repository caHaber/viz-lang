use serde_json::json;
use viz_lang_compiler::{
    editor::{FieldEdit, edit, fields},
    minmax_sample_band_indices, parse, render, verify, visual_graph,
};

const CHART: &str = r#"
chart trace(x:f64,y:f64,lo:f64,hi:f64) {
    missing gap;
    axes "Time", "Voltage";
    units "s", "mV";
    sample minmax(21);
    uncertainty(lo,hi);
    line(x,y);
}"#;

#[test]
fn budget_reserves_line_and_band_extrema_in_each_run_and_bucket() {
    let mut points = vec![None; 27];
    let mut band = vec![None; 27];
    for offset in [0, 14] {
        for i in offset..offset + 13 {
            let [center, low, high] = match i - offset {
                1 => [-50.0, -51.0, 1.0],
                2 => [50.0, -1.0, 51.0],
                3 => [0.0, -120.0, 1.0],
                4 => [0.0, -1.0, 120.0],
                6 => [-10.0, -11.0, 1.0],
                7 => [10.0, -1.0, 11.0],
                8 => [0.0, -35.0, 1.0],
                9 => [0.0, -1.0, 35.0],
                _ => [0.0, -1.0, 1.0],
            };
            points[i] = Some([i as f64, center, 0.0]);
            band[i] = Some([low, high]);
        }
    }
    let expected = [
        0, 1, 2, 3, 4, 6, 7, 8, 9, 12, 13, 14, 15, 16, 17, 18, 20, 21, 22, 23, 26,
    ];
    assert_eq!(
        minmax_sample_band_indices(&points, &band, 21).unwrap(),
        expected
    );
    let error = minmax_sample_band_indices(&points, &band, 12).unwrap_err();
    assert_eq!(error.code, "E_SAMPLE_BUDGET");
    assert_eq!(error.details.unwrap()["minimum_slots"], 13);
    assert_eq!(
        minmax_sample_band_indices(&points, &band, 27).unwrap(),
        (0..27).collect::<Vec<_>>()
    );
}

#[test]
fn matching_gaps_finite_bounds_and_order_are_checked_before_sampling() {
    let points = [Some([-0.0, -0.0, 0.0]); 10];
    let mut band = [Some([-0.0, 0.0]); 10];
    band[2] = Some([0.0, -0.0]);
    assert_eq!(
        minmax_sample_band_indices(&points, &band, 6).unwrap(),
        [0, 1, 9]
    );
    assert_eq!(
        minmax_sample_band_indices(&[None; 10], &[None; 10], 2).unwrap(),
        [0, 9]
    );
    assert_eq!(
        minmax_sample_band_indices(&points, &band[..9], 10)
            .unwrap_err()
            .code,
        "E_UNCERTAINTY"
    );
    for invalid in [
        None,
        Some([f64::NEG_INFINITY, 1.0]),
        Some([f64::NAN, 1.0]),
        Some([1.0, 0.0]),
    ] {
        band[4] = invalid;
        let err = minmax_sample_band_indices(&points, &band, 10).unwrap_err();
        assert_eq!(err.code, "E_UNCERTAINTY");
        assert_eq!(err.details.unwrap()["slot"], 4);
    }
}

#[test]
fn checked_graph_and_field_edits_bind_uncertainty_and_preserve_units() {
    let program = parse(CHART).unwrap();
    let report = verify(&program).unwrap();
    assert_eq!(parse(&render(&program)).unwrap(), program);
    let graph = visual_graph(&program, &report.facts, "trace").unwrap();
    assert_eq!(
        graph.nodes["sampling"].metadata["extrema"],
        json!(["min_y", "max_y", "min_lower", "max_upper"])
    );
    assert_eq!(
        graph.nodes["sampling"].metadata["buckets"],
        "per_visible_run"
    );
    assert!(
        graph.nodes["sampling"]
            .input_nodes
            .contains(&"uncertainty".into())
    );
    assert_eq!(
        graph.nodes["presentation/units"].metadata["units"],
        json!(["s", "mV", ""])
    );
    assert_eq!(graph.nodes["marks/0/geometry"].input_nodes, ["sampling"]);

    let without_band = parse(&CHART.replace("uncertainty(lo,hi);", "")).unwrap();
    let prior = verify(&without_band).unwrap();
    let available = fields(&without_band, &prior.facts, "trace").unwrap();
    let field = available
        .iter()
        .find(|f| f.id == "uncertainty/bounds")
        .unwrap();
    assert!(available.iter().any(|f| f.id == "sampling/budget"));
    assert!(!available.iter().any(|f| f.id == "facet/column"));
    let patch = FieldEdit {
        id: field.id.clone(),
        hash: field.hash.clone(),
        value: json!("lo, hi"),
    };
    let next = edit(
        &without_band,
        &prior.facts,
        "trace",
        std::slice::from_ref(&patch),
    )
    .unwrap();
    assert_eq!(next, program);
    assert!(edit(&program, &report.facts, "trace", &[patch]).is_err());
    for invalid in [
        CHART.replace("uncertainty(lo,hi)", "uncertainty(true,hi)"),
        CHART.replace("missing gap;", "missing gap; compute gpu;"),
        CHART
            .replace("x:f64,", "station:String,x:f64,")
            .replace("missing gap;", "missing gap; facet by(station);"),
        CHART.replace("line(x,y);", "line(x,y); line(x,lo);"),
    ] {
        assert!(verify(&parse(&invalid).unwrap()).is_err(), "{invalid}");
    }
}
