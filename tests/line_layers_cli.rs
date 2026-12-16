use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};
use viz_runtime::Chart;

fn run(arguments: &[&str], rows: &[u8]) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_viz"))
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start viz");
    child.stdin.take().unwrap().write_all(rows).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn reference_plan_and_plot_use_checked_facet_and_band_scene() {
    const FILE: &str = "viz/examples/faceted_bands.viz";
    let rows = vec![
        json!(["East", 0.0, 3.0, 1.0, 5.0]),
        json!(["West", 0.0, 5.0, 4.0, 7.0]),
        json!(["East", 1.0, 4.0, null, 5.0]),
        json!(["West", 2.0, 6.0, 4.0, 8.0]),
    ];
    let data = serde_json::to_vec(&rows).unwrap();
    let plan = run(&["plan", FILE, "faceted_bands", "-"], &data);
    let plot = run(&["plot", FILE, "faceted_bands", "-"], &data);
    let from_cli = run(&["plot", FILE, "faceted_bands", "-", "--json-chart"], &data);
    let expected = viz_runtime::bind(
        include_str!("../viz/examples/faceted_bands.viz"),
        "faceted_bands",
        &rows,
        vec![],
    )
    .unwrap();
    assert_eq!(from_cli, serde_json::to_value(expected).unwrap());
    let chart: Chart = serde_json::from_value(from_cli).unwrap();
    let scene = chart.layout(960., 560.).unwrap();
    assert_eq!(plan["target"], "reference");
    assert_eq!(
        plan["plan"]["passes"],
        json!(["reference", "uncertainty", "facet", "layout"])
    );
    assert_eq!(plot["ranges"], json!(scene.ranges));
    assert_eq!(plot["geometry"]["hits"], scene.hits.len());
    assert_eq!(chart.facets[0].source_rows, [0, 2]);
    assert_eq!(chart.facets[1].source_rows, [1, 3]);
}
