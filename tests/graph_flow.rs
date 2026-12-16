use serde_json::{Value, json};
use std::process::Command;
use viz_lang_compiler::{VisualGraph, parse, verify, visual_graph};
use viz_runtime::graph_flow;

const RIDGE: &str = "viz/examples/stream-lab.viz";
const CHART: &str = "streamed_ridge";

fn ridge() -> VisualGraph {
    let program = parse(include_str!("../viz/examples/stream-lab.viz")).unwrap();
    let report = verify(&program).unwrap();
    visual_graph(&program, &report.facts, CHART).unwrap()
}

fn cli(extra: &[&str], ok: bool) -> Value {
    let output = Command::new(env!("CARGO_BIN_EXE_viz"))
        .args(["graph", RIDGE, CHART, "--flow"])
        .args(extra)
        .output()
        .unwrap();
    assert_eq!(
        output.status.success(),
        ok,
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(if ok { &output.stdout } else { &output.stderr }).unwrap()
}

#[test]
fn flow_export_is_an_exact_ordered_projection_of_local_dependencies() {
    let mut graph = ridge();
    let full = graph_flow(&graph, None).unwrap();
    assert_eq!(cli(&[], true), json!(full));
    assert_eq!(
        full.categories,
        graph.nodes.keys().cloned().collect::<Vec<_>>()
    );
    assert!(full.rows.windows(2).all(|p| p[0] < p[1]));
    let edges = full
        .rows
        .iter()
        .map(|&[a, b, w]| {
            assert_eq!(w, 1);
            let (from, to) = (&full.categories[a], &full.categories[b]);
            assert!(graph.nodes[to].dependencies.contains(from));
            (from, to)
        })
        .collect::<Vec<_>>();
    for (to, node) in &graph.nodes {
        for from in &node.dependencies {
            if graph.nodes.contains_key(from) {
                assert!(edges.contains(&(from, to)));
            }
        }
    }
    let histogram = graph.nodes.get_mut("links/histogram").unwrap();
    histogram.dependencies.push("links/bin".into());
    histogram.dependencies.push("external:definition".into());
    assert_eq!(graph_flow(&graph, None).unwrap(), full);
}

#[test]
fn focus_keeps_inputs_and_consumers_and_rejects_empty_views() {
    let graph = ridge();
    let id = "links/histogram";
    let view = graph_flow(&graph, Some(id)).unwrap();
    assert_eq!(cli(&[id], true), json!(view));
    assert_eq!(
        view.categories,
        [
            "backend/kernel",
            "links/bin",
            "links/histogram",
            "links/projection",
            "links/selection",
            "marks/0/z"
        ]
    );
    assert_eq!(
        view.rows,
        [[1, 2, 1], [2, 0, 1], [3, 2, 1], [4, 2, 1], [5, 2, 1]]
    );
    for node in ["performance", "no/such/node", ""] {
        let error = cli(&[node], false);
        assert_eq!(error["code"], "E_GRAPH_FLOW");
        assert_eq!(error["details"]["focus"], node);
    }
}

#[test]
fn diagrams_reject_oversize_graphs_without_silently_losing_edges() {
    let mut graph = ridge();
    let leaf = graph.nodes["performance"].clone();
    for i in 0..64 {
        let mut n = leaf.clone();
        n.id = format!("parameter/{i}");
        graph.nodes.insert(n.id.clone(), n);
    }
    let error = graph_flow(&graph, None).unwrap_err();
    assert_eq!(error.details.as_ref().unwrap()["max_nodes"], 64);
    assert!(graph_flow(&graph, Some("links/histogram")).is_ok());
    let mut graph = ridge();
    let keys = graph.nodes.keys().cloned().collect::<Vec<_>>();
    for (i, key) in keys.iter().enumerate() {
        graph.nodes.get_mut(key).unwrap().dependencies = keys[..i].to_vec();
    }
    let mut extra = graph.nodes["schema"].clone();
    extra.id = "extra".into();
    extra.dependencies = keys;
    graph.nodes.insert(extra.id.clone(), extra);
    assert_eq!(
        graph_flow(&graph, None).unwrap_err().details.unwrap()["max_edges"],
        256
    );
}
