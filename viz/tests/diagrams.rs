use serde_json::{Value, json};
use viz_runtime::{Scene, bind};

const FLOW: &str = "use std::charts::flow_map;";
const SANKEY: &str = "use std::charts::row_flow;";
const MATRIX: &str = "use std::charts::dependency_matrix;";
const SPARSE_FLOW: &str = "pub chart sparse_flow(source: f64, target: f64, weight: f64) {\n    missing drop;\n    flow(source, target, weight);\n}";

fn labels(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| (*s).to_owned()).collect()
}

fn layout(source: &str, name: &str, rows: &[Value], cats: &[&str], w: f32, h: f32) -> Scene {
    bind(source, name, rows, labels(cats))
        .expect("bind diagram")
        .layout(w, h)
        .expect("layout diagram")
}

fn assert_layout_err(source: &str, name: &str, rows: &[Value], cats: &[&str]) {
    let err = bind(source, name, rows, labels(cats))
        .expect("bind before layout")
        .layout(960., 560.)
        .expect_err("expected E_LAYOUT");
    assert_eq!(err.code, "E_LAYOUT");
}

fn assert_hits_match_edges(scene: &Scene) {
    let diagram = scene.diagram.as_ref().expect("diagram metadata");
    assert_eq!(scene.hits.len(), diagram.edges.len());
    for (hit, edge) in scene.hits.iter().zip(&diagram.edges) {
        assert_eq!(hit.index, edge.slot);
    }
}

#[test]
fn directed_flow_layering_and_slots() {
    let rows = [json!([0, 1, 6.0]), json!([1, 2, 4.0]), json!([0, 2, 2.0])];
    let scene = layout(FLOW, "flow_map", &rows, &["In", "Mid", "Out"], 960., 560.);
    assert_hits_match_edges(&scene);
    let diagram = scene.diagram.as_ref().unwrap();
    assert_eq!(diagram.nodes.len(), 3);
    for (i, expected) in ["In", "Mid", "Out"].iter().enumerate() {
        assert_eq!(diagram.nodes[i].id, i);
        assert_eq!(diagram.nodes[i].label, *expected);
    }
    assert!(diagram.nodes[0].layer < diagram.nodes[1].layer);
    assert!(diagram.nodes[1].layer < diagram.nodes[2].layer);
    assert_eq!(diagram.edges.len(), 3);
    for (slot, edge) in diagram.edges.iter().enumerate() {
        assert_eq!(edge.slot, slot);
        assert!(!edge.feedback);
        assert!(edge.thickness.is_finite() && edge.thickness > 0.0);
    }
    assert_eq!((diagram.edges[0].source, diagram.edges[0].target), (0, 1));
    assert_eq!((diagram.edges[2].source, diagram.edges[2].target), (0, 2));
}

#[test]
fn cycle_allowed_on_flow_but_rejected_on_sankey() {
    let rows = [json!([0, 1, 5.0]), json!([1, 2, 4.0]), json!([2, 0, 1.0])];
    let cats = ["A", "B", "C"];
    let scene = layout(FLOW, "flow_map", &rows, &cats, 960., 560.);
    assert_hits_match_edges(&scene);
    let diagram = scene.diagram.as_ref().unwrap();
    assert!(diagram.edges.iter().any(|edge| edge.feedback));
    assert_layout_err(SANKEY, "row_flow", &rows, &cats);
}

#[test]
fn sankey_width_ratios_and_flow_conservation() {
    let rows = [
        json!([0, 1, 30.0]),
        json!([0, 2, 10.0]),
        json!([1, 3, 30.0]),
        json!([2, 3, 10.0]),
    ];
    let scene = layout(
        SANKEY,
        "row_flow",
        &rows,
        &["Raw", "Keep", "Trim", "Done"],
        960.,
        560.,
    );
    assert_hits_match_edges(&scene);
    let diagram = scene.diagram.as_ref().unwrap();
    assert!(diagram.edges.iter().all(|edge| !edge.feedback));
    let [n0, n1, n2, n3] = diagram.nodes.as_slice() else {
        panic!("expected four Sankey nodes");
    };
    assert!((n0.incoming - 0.0).abs() < 1e-6 && (n0.outgoing - 40.0).abs() < 1e-6);
    assert!((n1.incoming - 30.0).abs() < 1e-6 && (n1.outgoing - 30.0).abs() < 1e-6);
    assert!((n2.incoming - 10.0).abs() < 1e-6 && (n2.outgoing - 10.0).abs() < 1e-6);
    assert!((n3.incoming - 40.0).abs() < 1e-6 && (n3.outgoing - 0.0).abs() < 1e-6);
    let ratio = diagram.edges[0].thickness / diagram.edges[1].thickness;
    assert!((ratio - 3.0).abs() < 0.05);
    assert!((diagram.edges[0].thickness - diagram.edges[2].thickness).abs() < 1e-3);
}

#[test]
fn matrix_allows_reversed_edges_and_rejects_duplicates() {
    let reversed = [json!([0, 1, 5.0]), json!([1, 0, 2.0])];
    let scene = layout(
        MATRIX,
        "dependency_matrix",
        &reversed,
        &["Core", "Ui"],
        960.,
        560.,
    );
    assert_hits_match_edges(&scene);
    let diagram = scene.diagram.as_ref().unwrap();
    assert_eq!(diagram.edges.len(), 2);
    assert_eq!((diagram.edges[0].source, diagram.edges[0].target), (0, 1));
    assert_eq!((diagram.edges[1].source, diagram.edges[1].target), (1, 0));
    assert!((diagram.nodes[0].outgoing - 5.0).abs() < 1e-6);
    assert!((diagram.nodes[0].incoming - 2.0).abs() < 1e-6);

    let duplicate = [json!([0, 1, 5.0]), json!([0, 1, 3.0])];
    assert_layout_err(MATRIX, "dependency_matrix", &duplicate, &["Core", "Ui"]);
}

#[test]
fn missing_drop_preserves_node_dictionary() {
    let rows = [
        json!([0, 1, 4.0]),
        json!([null, 2, 1.0]),
        json!([1, 2, 2.0]),
    ];
    let scene = layout(
        SPARSE_FLOW,
        "sparse_flow",
        &rows,
        &["Alpha", "Beta", "Gamma"],
        960.,
        560.,
    );
    assert_hits_match_edges(&scene);
    let diagram = scene.diagram.as_ref().unwrap();
    assert_eq!(diagram.edges.len(), 2);
    assert_eq!(diagram.nodes.len(), 3);
    assert_eq!(diagram.nodes[0].label, "Alpha");
    assert_eq!(diagram.nodes[1].label, "Beta");
    assert_eq!(diagram.nodes[2].label, "Gamma");
}

#[test]
fn rejects_invalid_endpoints_and_negative_weights() {
    let bad_cases = [
        [json!([-1, 1, 2.0])],
        [json!([0.5, 1, 2.0])],
        [json!([0, 3, 2.0])],
        [json!([0, 1, -1.0])],
    ];
    let charts = [
        (FLOW, "flow_map"),
        (SANKEY, "row_flow"),
        (MATRIX, "dependency_matrix"),
    ];
    for (source, name) in charts {
        for rows in &bad_cases {
            assert_layout_err(source, name, rows, &["A", "B"]);
        }
    }
}

#[test]
fn vertical_fanout_can_spend_spacing_but_preserves_touch_targets() {
    let rows: Vec<_> = (1..=5).map(|n| json!([0, n, 1.0])).collect();
    let chart = bind(
        FLOW,
        "flow_map",
        &rows,
        labels(&["Input", "A", "B", "C", "D", "E"]),
    )
    .unwrap();
    for width in [280., 284., 292., 360.] {
        let scene = chart.layout(width, 424.).unwrap();
        assert_hits_match_edges(&scene);
        let diagram = scene.diagram.unwrap();
        assert!(diagram.vertical);
        let mut row = diagram.nodes[1..]
            .iter()
            .map(|n| n.bounds)
            .collect::<Vec<_>>();
        row.sort_by(|a, b| a[0].total_cmp(&b[0]));
        for [l, t, r, b] in &row {
            assert!(r - l >= 44. && b - t >= 44. && *l >= 12. && *r <= width - 12.);
        }
        assert!(row.windows(2).all(|pair| pair[1][0] - pair[0][2] >= 6.));
    }
    // Six targets need 6 × 44 px, five 8 px allowances and two 12 px margins.
    let mut crowded = rows;
    crowded.push(json!([0, 6, 1.0]));
    let chart = bind(
        FLOW,
        "flow_map",
        &crowded,
        labels(&["Input", "A", "B", "C", "D", "E", "F"]),
    )
    .unwrap();
    assert_hits_match_edges(&chart.layout(328., 424.).unwrap());
    assert_eq!(chart.layout(327., 424.).unwrap_err().code, "E_LAYOUT");
}

#[test]
fn bounded_finite_geometry_on_narrow_viewport() {
    let rows = [json!([0, 1, 8.0]), json!([1, 2, 5.0]), json!([0, 2, 3.0])];
    let charts = [
        (FLOW, "flow_map"),
        (SANKEY, "row_flow"),
        (MATRIX, "dependency_matrix"),
    ];
    for (source, name) in charts {
        let scene = layout(source, name, &rows, &["A", "B", "C"], 360., 640.);
        assert_hits_match_edges(&scene);
        assert!(
            scene
                .triangles
                .iter()
                .chain(&scene.lines)
                .chain(&scene.dots)
                .all(|v| v.is_finite())
        );
        let diagram = scene.diagram.as_ref().unwrap();
        for node in &diagram.nodes {
            let [l, t, r, b] = node.bounds;
            assert!(node.bounds.iter().all(|v| v.is_finite()));
            assert!(0.0 <= l && l < r && r <= 360.0);
            assert!(0.0 <= t && t < b && b <= 640.0);
        }
        for hit in &scene.hits {
            assert!(hit.pos.iter().all(|v| v.is_finite()));
            assert!((0.0..=360.0).contains(&hit.pos[0]) && (0.0..=640.0).contains(&hit.pos[1]));
            if let Some([l, t, r, b]) = hit.bounds {
                assert!([l, t, r, b].iter().all(|v| v.is_finite()));
                assert!(0.0 <= l && l <= r && r <= 360.0 && 0.0 <= t && t <= b && b <= 640.0);
            }
        }
    }
}
