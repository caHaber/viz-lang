//! Agent-facing view of the checked compute graph. IDs name semantic operations;
//! hashes describe only the inputs that can change each operation.
use crate::*;
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct VisualNode {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub hash: String,
    pub dependencies: Vec<String>,
    pub input_nodes: Vec<String>,
    pub types: Vec<String>,
    pub expression: Option<String>,
    pub metadata: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct VisualGraph {
    pub name: String,
    pub root: String,
    pub nodes: BTreeMap<String, VisualNode>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    Removed,
    Changed,
    Unchanged,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct NodeChange {
    pub id: String,
    pub change: ChangeKind,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// Compare node hashes so an agent can scope a patch to the operations it invalidates.
pub fn classify_changes(before: &VisualGraph, after: &VisualGraph) -> Vec<NodeChange> {
    let ids = before
        .nodes
        .keys()
        .chain(after.nodes.keys())
        .cloned()
        .collect::<BTreeSet<_>>();
    ids.into_iter()
        .map(|id| {
            let a = before.nodes.get(&id).map(|x| x.hash.clone());
            let b = after.nodes.get(&id).map(|x| x.hash.clone());
            let change = match (&a, &b) {
                (None, Some(_)) => ChangeKind::Added,
                (Some(_), None) => ChangeKind::Removed,
                (Some(x), Some(y)) if x != y => ChangeKind::Changed,
                _ => ChangeKind::Unchanged,
            };
            NodeChange {
                id,
                change,
                before: a,
                after: b,
            }
        })
        .collect()
}

fn canon_expr(e: &Expr, p: &Program, facts: &BTreeMap<String, Fact>) -> Expr {
    let mut e = e.clone();
    fn go(e: &mut Expr, p: &Program, facts: &BTreeMap<String, Fact>) {
        match e {
            Expr::Call(n, xs) => {
                if let (Some(d), Some(f)) = (p.get(n), facts.get(n)) {
                    *n = format!("{}:{}", d.kind(), f.id);
                }
                for x in xs {
                    go(x, p, facts);
                }
            }
            Expr::Binary(_, a, b) | Expr::Let(_, a, b) => {
                go(a, p, facts);
                go(b, p, facts)
            }
            Expr::Unary(_, x) | Expr::Try(x) => go(x, p, facts),
            Expr::If(a, b, c) => {
                go(a, p, facts);
                go(b, p, facts);
                go(c, p, facts)
            }
            _ => (),
        }
    }
    go(&mut e, p, facts);
    e
}
// Keep the node construction aligned with the serialized VisualNode fields.
#[allow(clippy::too_many_arguments)]
fn node(
    id: &str,
    kind: &str,
    label: &str,
    value: impl Serialize,
    deps: Vec<String>,
    inputs: Vec<String>,
    types: Vec<String>,
    expr: Option<String>,
    metadata: Value,
) -> VisualNode {
    VisualNode {
        id: id.into(),
        kind: kind.into(),
        label: label.into(),
        hash: crate::graph::hash(&value),
        dependencies: deps,
        input_nodes: inputs,
        types,
        expression: expr,
        metadata,
    }
}

pub fn visual_graph(
    p: &Program,
    facts: &BTreeMap<String, Fact>,
    name: &str,
) -> VizResult<VisualGraph> {
    let d = p
        .get(name)
        .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such definition").at(name))?;
    let fact = facts
        .get(name)
        .ok_or_else(|| Diagnostic::new("E_FACT", "missing checked definition fact").at(name))?;
    let mut nodes = BTreeMap::new();
    if let Body::Chart(plot) = &d.body {
        let schema = "schema".to_string();
        nodes.insert(schema.clone(),node(&schema,"schema","Input schema",&d.params,vec![],vec![],d.params.iter().map(|x|x.ty.to_string()).collect(),None,serde_json::json!({"columns":d.params.iter().map(|x|(&x.name,&x.ty)).collect::<Vec<_>>()})));
        let missing = "missing".to_string();
        nodes.insert(
            missing.clone(),
            node(
                &missing,
                "missing_policy",
                "Missing-value policy",
                plot.missing,
                vec![schema.clone()],
                vec![schema.clone()],
                vec![],
                None,
                serde_json::json!({"policy":plot.missing}),
            ),
        );
        for (id, kind, label, value) in [
            (
                "backend/compute",
                "compute",
                "Compute request",
                serde_json::json!(if plot.gpu { "gpu" } else { "auto" }),
            ),
            (
                "performance",
                "requirement",
                "Device requirements",
                serde_json::json!(plot.performance),
            ),
            (
                "presentation/kind",
                "mark",
                "Chart mark",
                serde_json::json!(plot.kind),
            ),
            (
                "presentation/bins",
                "bins",
                "Histogram bins",
                serde_json::json!(plot.bins),
            ),
        ] {
            if (id == "performance" && plot.performance.is_none())
                || (id == "presentation/bins" && plot.kind != Kind::Histogram)
            {
                continue;
            }
            nodes.insert(
                id.into(),
                node(
                    id,
                    kind,
                    label,
                    &value,
                    vec![],
                    vec![],
                    vec![],
                    None,
                    value.clone(),
                ),
            );
        }
        if let Some(l) = &plot.links {
            let id = "links/projection";
            let deps = l
                .projection
                .map(|a| format!("marks/0/{}", a.name()))
                .to_vec();
            nodes.insert(
                id.into(),
                node(
                    id,
                    "linked_projection",
                    "Brushable projection",
                    l.projection,
                    deps.clone(),
                    deps,
                    vec![],
                    None,
                    serde_json::json!(l.projection),
                ),
            );
            let id = "links/histogram";
            let deps = vec![
                format!("marks/0/{}", l.histogram.name()),
                "links/projection".into(),
            ];
            nodes.insert(
                id.into(),
                node(
                    id,
                    "linked_histogram",
                    "Linked distribution",
                    (l.histogram, l.bins),
                    deps.clone(),
                    deps,
                    vec![],
                    None,
                    serde_json::json!({"channel":l.histogram,"bins":l.bins}),
                ),
            );
        }
        let mut input_cols = Vec::new();
        for param in &d.params {
            let id = format!("columns/{}", param.name);
            input_cols.push(id.clone());
            nodes.insert(
                id.clone(),
                node(
                    &id,
                    "column",
                    &param.name,
                    (&param.name, &param.ty, param.range),
                    vec![schema.clone(), missing.clone()],
                    vec![schema.clone()],
                    vec![param.ty.to_string()],
                    None,
                    serde_json::json!({"name":param.name,"type":param.ty,"range":param.range}),
                ),
            );
        }
        let mut data_input = input_cols.clone();
        if let Some(s) = &plot.summary {
            let part = "summary/partition".to_string();
            let group_input = s
                .group
                .as_ref()
                .map(|g| format!("columns/{g}"))
                .into_iter()
                .collect::<Vec<_>>();
            nodes.insert(
                part.clone(),
                node(
                    &part,
                    "group_partition",
                    "Group partition",
                    (&s.group, plot.missing),
                    group_input.clone(),
                    group_input,
                    vec![],
                    None,
                    serde_json::json!({"group":s.group}),
                ),
            );
            data_input = vec![part.clone()];
            for a in &s.aggregates {
                let id = format!("summary/reducers/{}", a.alias);
                let ins = a
                    .column
                    .as_ref()
                    .map(|c| vec![format!("columns/{c}"), part.clone()])
                    .unwrap_or_else(|| vec![part.clone()]);
                nodes.insert(
                    id.clone(),
                    node(
                        &id,
                        "summary_reducer",
                        &a.alias,
                        (&a.alias, a.kind, &a.column),
                        ins.clone(),
                        ins,
                        vec!["f64".into()],
                        None,
                        serde_json::json!({"alias":a.alias,"statistic":a.kind,"column":a.column}),
                    ),
                );
                data_input.push(id);
            }
            if let Some(sort) = &s.sort {
                let id = "summary/arrange".to_string();
                nodes.insert(
                    id.clone(),
                    node(
                        &id,
                        "arrange",
                        "Arrange summary",
                        sort,
                        vec![format!("summary/reducers/{sort}")],
                        vec![format!("summary/reducers/{sort}")],
                        vec![],
                        None,
                        serde_json::json!({"by":sort}),
                    ),
                );
                data_input.push(id);
            }
        }
        for (i, m) in plot.marks.iter().enumerate() {
            let prefix = format!("marks/{i}");
            if let Some(w) = &m.when {
                let id = format!("{prefix}/when");
                let ce = canon_expr(w, p, facts);
                let dep = expr_calls(&ce);
                nodes.insert(
                    id.clone(),
                    node(
                        &id,
                        "mark_filter",
                        &m.name,
                        (&ce, &dep),
                        data_input.clone().into_iter().chain(dep.clone()).collect(),
                        data_input.clone(),
                        vec!["bool".into()],
                        Some(render_expr(w)),
                        serde_json::json!({"mark":m.name,"channel":"when"}),
                    ),
                );
            }
            for (j, e) in m.coordinates.iter().enumerate() {
                let c = ["x", "y", "z"].get(j).copied().unwrap_or("coordinate");
                let id = format!("{prefix}/{c}");
                let ce = canon_expr(e, p, facts);
                let calls = expr_calls(&ce);
                let deps = data_input
                    .iter()
                    .cloned()
                    .chain(calls.clone())
                    .collect::<Vec<_>>();
                nodes.insert(
                    id.clone(),
                    node(
                        &id,
                        "channel",
                        &format!("{} {c}", m.name),
                        (&ce, deps.clone()),
                        deps,
                        data_input.clone(),
                        vec![],
                        Some(render_expr(e)),
                        serde_json::json!({"mark":m.name,"channel":c}),
                    ),
                );
            }
            let id = format!("{prefix}/geometry");
            let mut projection = (0..m.coordinates.len())
                .map(|j| {
                    format!(
                        "{prefix}/{}",
                        ["x", "y", "z"].get(j).copied().unwrap_or("coordinate")
                    )
                })
                .collect::<Vec<_>>();
            if m.when.is_some() {
                projection.push(format!("{prefix}/when"));
            }
            nodes.insert(
                id.clone(),
                node(
                    &id,
                    "geometry",
                    &m.name,
                    (plot.kind, &m.name, projection.clone()),
                    projection.clone(),
                    projection,
                    vec![],
                    None,
                    serde_json::json!({"kind":plot.kind,"mark":m.name}),
                ),
            );
        }
        let id = "presentation/title".to_string();
        nodes.insert(
            id.clone(),
            node(
                &id,
                "label",
                "Chart title",
                &plot.title,
                vec![],
                vec![],
                vec![],
                None,
                serde_json::json!({"title":plot.title}),
            ),
        );
        let id = "presentation/axes".to_string();
        nodes.insert(
            id.clone(),
            node(
                &id,
                "axes",
                "Axis labels",
                &plot.axes,
                vec![],
                vec![],
                vec![],
                None,
                serde_json::json!({"axes":plot.axes}),
            ),
        );
        if let Ok(k) = gpu_kernel(p, facts, name) {
            let id = "backend/kernel".to_string();
            nodes.insert(id.clone(),node(&id,"kernel_plan","Eligible GPU kernel",(&k.id,k.stage,k.precision,k.columns,k.marks),vec![],vec![],vec![],None,serde_json::json!({"kernel_id":k.id,"stage":k.stage,"precision":k.precision,"columns":k.columns,"marks":k.marks,"buffers":{"input":format!("{:?}",k.precision),"output":format!("{:?}",k.precision)},"transfers":["upload input if needed","read output if needed"],"runtime_residency":"determined at runtime"})));
        }
        let _ = data_input;
    } else if let Body::Kernel(e) = &d.body {
        let ce = canon_expr(e, p, facts);
        let calls = expr_calls(&ce);
        let id = "kernel/body".to_string();
        nodes.insert(id.clone(),node(&id,"kernel","Kernel body",(&ce,&calls),calls.clone(),vec![],vec![d.ret.to_string()],Some(render_expr(e)),serde_json::json!({"parameters":d.params.iter().map(|x|(&x.name,&x.ty)).collect::<Vec<_>>()})));
        if let Ok(k) = gpu_kernel(p, facts, name) {
            let id = "backend/kernel".to_string();
            nodes.insert(id.clone(),node(&id,"kernel_plan","Eligible GPU kernel",(&k.id,k.stage,k.precision,k.columns,k.marks),vec!["kernel/body".into()],vec!["kernel/body".into()],vec![],None,serde_json::json!({"kernel_id":k.id,"stage":k.stage,"precision":k.precision,"buffers":{"input":format!("{:?}",k.precision),"output":format!("{:?}",k.precision)},"transfers":["upload input if needed","read output if needed"],"runtime_residency":"determined at runtime"})));
        }
    } else {
        return Err(Diagnostic::new("E_GRAPH", "visual graph expects a chart or kernel").at(name));
    }
    Ok(VisualGraph {
        name: name.into(),
        root: fact.id.clone(),
        nodes,
    })
}
fn expr_calls(e: &Expr) -> Vec<String> {
    let mut out = BTreeSet::new();
    fn go(e: &Expr, o: &mut BTreeSet<String>) {
        match e {
            Expr::Call(n, xs) => {
                o.insert(n.clone());
                for x in xs {
                    go(x, o)
                }
            }
            Expr::Binary(_, a, b) | Expr::Let(_, a, b) => {
                go(a, o);
                go(b, o)
            }
            Expr::Unary(_, x) | Expr::Try(x) => go(x, o),
            Expr::If(a, b, c) => {
                go(a, o);
                go(b, o);
                go(c, o)
            }
            _ => (),
        }
    }
    go(e, &mut out);
    out.into_iter().collect()
}
