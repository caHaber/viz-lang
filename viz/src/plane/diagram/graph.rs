//! Project a checked visual graph onto the same edge table consumed by
//! flow_map. Keys stay intact so an agent can relate a label to `viz graph`.
use super::{MAX_EDGES, MAX_NODES, valid_label};
use serde::Serialize;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use viz_lang_compiler::{Diagnostic, VisualGraph, VizResult};

/// Exactly the two fields of a JSON plot input. Positions are stable for the
/// same checked graph and focus. An edge points from dependency to consumer.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GraphFlow {
    pub categories: Vec<String>,
    pub rows: Vec<[usize; 3]>,
}

/// Include local dependency edges only. External definition identities remain
/// available on the original graph. With a focus, keep just incident edges.
pub fn graph_flow(graph: &VisualGraph, focus: Option<&str>) -> VizResult<GraphFlow> {
    let problem = |message: &str| Diagnostic::new("E_GRAPH_FLOW", message).at(&graph.name);
    if let Some(id) = focus
        && !graph.nodes.contains_key(id)
    {
        return Err(problem("Unknown visual node").details(json!({"focus":id})));
    }
    let mut nodes = BTreeSet::new();
    let mut edges = BTreeSet::new();
    for (to, node) in &graph.nodes {
        if focus.is_none() {
            nodes.insert(to.as_str());
        }
        for from in &node.dependencies {
            if !graph.nodes.contains_key(from) || focus.is_some_and(|id| id != from && id != to) {
                continue;
            }
            nodes.insert(from.as_str());
            nodes.insert(to.as_str());
            edges.insert((from.as_str(), to.as_str()));
        }
    }
    if edges.is_empty() {
        return Err(
            problem("This selection has no local dependency edges").details(json!({"focus":focus}))
        );
    }
    if nodes.len() > MAX_NODES || edges.len() > MAX_EDGES {
        return Err(
            problem("This graph exceeds the diagram budget. Focus on an individual node.").details(
                json!({"focus":focus,"nodes":nodes.len(),"edges":edges.len(),
                "max_nodes":MAX_NODES,"max_edges":MAX_EDGES}),
            ),
        );
    }
    for id in &nodes {
        if !valid_label(id) {
            return Err(
                problem("A node ID cannot be represented as a diagram label")
                    .details(json!({"node":id})),
            );
        }
    }
    let index = nodes
        .iter()
        .enumerate()
        .map(|(i, &key)| (key, i))
        .collect::<BTreeMap<_, _>>();
    let rows = edges
        .into_iter()
        .map(|(a, b)| [index[a], index[b], 1])
        .collect();
    Ok(GraphFlow {
        categories: nodes.into_iter().map(str::to_owned).collect(),
        rows,
    })
}
