use serde_json::Value;
use viz_runtime::bind;

#[test]
fn summary_iris_means_and_interval_layout() {
    let rows: Vec<Value> = serde_json::from_str(include_str!("../examples/iris.json")).unwrap();
    assert_eq!(rows.len(), 150);
    let source = r#"pub chart stats(species:String, petal:f64) {
      missing reject; data rows |> group_by(species) |> summarize(avg=mean(petal), spread=sd(petal)) |> arrange(avg);
      interval(group_index,avg,spread) as "Mean ± SD";
    }"#;
    let chart = bind(source, "stats", &rows, vec![]).unwrap();
    assert_eq!(chart.categories, vec!["setosa", "versicolor", "virginica"]);
    let points = &chart.series[0].points;
    assert_eq!(points.len(), 3);
    let expected = [1.462, 4.26, 5.552];
    for (point, mean) in points.iter().zip(expected) {
        let point = point.unwrap();
        assert!((point[1] - mean).abs() < 1e-12);
        assert!(point[2] > 0.0);
    }
    let scene = chart.layout(800., 500.).unwrap();
    assert!(!scene.lines.is_empty() || !scene.triangles.is_empty());
    assert_eq!(scene.hits.len(), 3);
}

#[test]
fn summary_rejects_empty_groups_with_sample_sd() {
    let source = r#"pub chart stats(g:String,x:f64) { missing reject; data rows |> group_by(g) |> summarize(s=sd(x)); line(group_index,s) as "sd"; }"#;
    let e = bind(source, "stats", &[serde_json::json!(["a", 1.])], vec![]).unwrap_err();
    assert_eq!(e.code, "E_SUMMARY");
}
