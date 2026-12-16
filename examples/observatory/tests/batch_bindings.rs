use serde_json::json;
use viz_runtime::{ChartResult, Row};

mod sampled {
    include!(concat!(env!("OUT_DIR"), "/envelope.rs"));
}
mod layered {
    include!(concat!(env!("OUT_DIR"), "/faceted_bands.rs"));
}
mod grouped {
    include!(concat!(env!("OUT_DIR"), "/percentiles.rs"));
}

fn assert_same(
    source: &str,
    name: &str,
    rows: &[Row],
    generated: fn(&[Row]) -> ChartResult,
) -> viz_runtime::Chart {
    let expected = viz_runtime::bind(source, name, rows, vec![]).unwrap();
    let actual = generated(rows).unwrap();
    assert_eq!(
        serde_json::to_value(&actual).unwrap(),
        serde_json::to_value(expected).unwrap(),
    );
    actual
}

#[test]
fn generated_sampling_binding_obeys_the_budget_and_gaps() {
    let rows = (0..2060)
        .map(|i| {
            json!([
                i as f64,
                if i == 1000 {
                    None
                } else {
                    Some((i % 17) as f64)
                }
            ])
        })
        .collect::<Vec<_>>();
    let chart = assert_same(
        include_str!("../../../viz/examples/envelope.viz"),
        "envelope",
        &rows,
        sampled::envelope,
    );
    let points = &chart.series[0].points;
    assert!(points.len() <= 2048);
    assert!(points.contains(&None));
    assert_eq!(points.first().unwrap().unwrap()[0], 0.0);
    assert_eq!(points.last().unwrap().unwrap()[0], 2059.0);
}

#[test]
fn generated_layered_binding_keeps_facets_and_checks_bounds() {
    let mut rows = vec![
        json!(["East", 0.0, 3.0, 2.0, 4.0]),
        json!(["West", 0.0, 5.0, 4.0, 7.0]),
        json!(["East", 1.0, 3.0, null, 4.0]),
        json!(["West", 2.0, 6.0, 4.0, 8.0]),
    ];
    let chart = assert_same(
        include_str!("../../../viz/examples/faceted_bands.viz"),
        "faceted_bands",
        &rows,
        layered::faceted_bands,
    );
    assert_eq!(chart.facets[0].source_rows, [0, 2]);
    assert_eq!(chart.uncertainty.unwrap()[2], None);
    rows[0][3] = json!(4.0);
    assert_eq!(
        layered::faceted_bands(&rows).unwrap_err().code,
        "E_UNCERTAINTY"
    );
}

#[test]
fn generated_grouped_binding_uses_typed_quantiles() {
    let rows = [
        json!(["setosa", 1.0]),
        json!(["setosa", 2.0]),
        json!(["setosa", 3.0]),
        json!(["versicolor", 5.0]),
    ];
    let chart = assert_same(
        include_str!("../../../viz/examples/percentiles.viz"),
        "percentiles",
        &rows,
        grouped::percentiles,
    );
    assert_eq!(chart.categories, ["setosa", "versicolor"]);
    assert_eq!(chart.series[0].points[0].unwrap()[1], 1.2);
    assert_eq!(chart.series[1].points[0].unwrap()[1], 2.0);
    assert_eq!(chart.series[2].points[0].unwrap()[1], 2.8);
}
