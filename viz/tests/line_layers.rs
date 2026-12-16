use serde_json::json;
use viz_runtime::bind;

const SOURCE: &str = include_str!("../examples/faceted_bands.viz");

#[test]
fn interleaved_facets_keep_gaps_sources_and_common_numeric_domains_on_mobile() {
    let rows = vec![
        json!(["East", 0.0, 4.0, 2.0, 6.0]),
        json!(["West", 0.0, 7.0, 5.0, 10.0]),
        json!(["East", 1.0, 5.0, null, 6.0]),
        json!(["West", 9.0, 9.0, 7.0, 14.0]),
        json!(["East", 2.0, 5.0, -5.0, 6.0]),
    ];
    let chart = bind(SOURCE, "faceted_bands", &rows, vec![]).unwrap();
    assert_eq!(chart.axes, ["Sample (sample)", "Signal (mV)", ""]);
    assert_eq!(chart.facets[0].label, "East");
    assert_eq!(chart.facets[0].slots, [0, 2, 4]);
    assert_eq!(chart.facets[0].source_rows, [0, 2, 4]);
    assert_eq!(chart.facets[1].label, "West");
    assert_eq!(chart.facets[1].source_rows, [1, 3]);
    assert_eq!(chart.uncertainty.as_ref().unwrap()[2], None);
    assert!(chart.series[0].points[2].is_none());

    let desktop = chart.layout(960., 300.).unwrap();
    assert_eq!(desktop.ranges, [[0.0, 9.0], [-5.0, 14.0], [0.0, 0.0]]);
    assert!(desktop.triangles.len() >= 24);
    assert_eq!(
        desktop.hits.iter().map(|hit| hit.index).collect::<Vec<_>>(),
        [0, 4, 1, 3]
    );
    assert!(desktop.hits[0].pos[0] < desktop.hits[2].pos[0]);
    let mobile = chart.layout(320., 500.).unwrap();
    assert_eq!(mobile.ranges, desktop.ranges);
    assert!(mobile.hits[0].pos[1] < 250. && mobile.hits[2].pos[1] > 250.);
    assert_eq!(mobile.hits[0].pos[0], mobile.hits[2].pos[0]);
    assert_eq!(chart.layout(320., 300.).err().unwrap().code, "E_LAYOUT");
}

#[test]
fn refuses_unassigned_and_overfull_facets_and_invalid_bands() {
    let rows = vec![json!([null, 0.0, 5.0, 4.0, 6.0])];
    let error = bind(SOURCE, "faceted_bands", &rows, vec![]).unwrap_err();
    assert_eq!(error.code, "E_FACET");
    let rows: Vec<_> = (0..5)
        .map(|i| json!([i.to_string(), 0.0, 5.0, 4.0, 6.0]))
        .collect();
    assert_eq!(
        bind(SOURCE, "faceted_bands", &rows, vec![])
            .unwrap_err()
            .code,
        "E_FACET"
    );
    let rows = vec![json!(["East", 0.0, 5.0, 6.0, 7.0])];
    assert_eq!(
        bind(SOURCE, "faceted_bands", &rows, vec![])
            .unwrap_err()
            .code,
        "E_UNCERTAINTY"
    );
    let source = SOURCE.replace(
        "uncertainty(lower, upper)",
        "uncertainty(lower * 1e308, upper)",
    );
    assert!(bind(&source, "faceted_bands", &rows, vec![]).is_err());
}

#[test]
fn drop_policy_uses_original_source_indices() {
    let source = SOURCE.replace("missing gap", "missing drop");
    let rows = vec![
        json!(["East", 0.0, 5.0, 4.0, 6.0]),
        json!(["East", 1.0, 5.0, null, 6.0]),
        json!(["East", 2.0, 5.0, 4.0, 6.0]),
    ];
    let chart = bind(&source, "faceted_bands", &rows, vec![]).unwrap();
    assert_eq!(chart.facets[0].slots, [0, 1]);
    assert_eq!(chart.facets[0].source_rows, [0, 2]);
}

#[test]
fn summary_line_can_layer_typed_quantile_bounds() {
    let source = r#"
pub chart summary_value(region: String, value: f64) {
    missing drop;
    data rows |> group_by(region) |> summarize(estimate = median(value), low = quantile(value, 0.1), high = quantile(value, 0.9));
    uncertainty(low, high);
    line(group_index, estimate) as "Median";
}
"#;
    let rows = vec![
        json!(["East", 1.0]),
        json!(["East", 3.0]),
        json!(["West", 5.0]),
        json!(["West", 7.0]),
    ];
    let chart = bind(source, "summary_value", &rows, vec![]).unwrap();
    assert_eq!(chart.categories, ["East", "West"]);
    let bounds = chart.uncertainty.as_ref().unwrap();
    assert_eq!(bounds[0], Some([1.2, 2.8]));
    assert!(chart.layout(480., 300.).is_ok());
}

#[test]
fn a_filtered_out_panel_keeps_its_label_and_source_slots() {
    let source = SOURCE.replace(
        "line(sample, estimate) as \"Estimate\";",
        "line(sample, estimate) as \"Estimate\" when sample > 0.0;",
    );
    let rows = vec![
        json!(["East", 0.0, 3.0, 2.0, 4.0]),
        json!(["West", 1.0, 4.0, 3.0, 6.0]),
    ];
    let chart = bind(&source, "faceted_bands", &rows, vec![]).unwrap();
    let scene = chart.layout(960., 300.).unwrap();
    assert_eq!(chart.facets[0].label, "East");
    assert_eq!(chart.facets[0].source_rows, [0]);
    assert!(scene.labels.iter().any(|label| label.text == "East"));
    assert_eq!(scene.hits.len(), 1);
    assert_eq!(scene.hits[0].index, 1);
}
