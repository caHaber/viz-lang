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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dependency_groups: Option<DependencyGroups>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DependencyGroups {
    pub data: DependencyGroup,
    pub layout: DependencyGroup,
    pub eligible_device: DeviceDependencyGroup,
    pub presentation: DependencyGroup,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DependencyGroup {
    pub key: String,
    pub nodes: Vec<String>,
    pub upstream_nodes: Vec<String>,
    pub definitions: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeviceDependencyGroup {
    #[serde(flatten)]
    pub dependencies: DependencyGroup,
    pub eligible: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostic_code: Option<String>,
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

fn named_definitions(
    roots: impl IntoIterator<Item = String>,
    facts: &BTreeMap<String, Fact>,
) -> BTreeMap<String, String> {
    let mut pending = roots.into_iter().collect::<Vec<_>>();
    let mut found = BTreeMap::new();
    while let Some(name) = pending.pop() {
        if let Some(fact) = facts.get(&name)
            && !found.contains_key(&name)
        {
            pending.extend(fact.calls.iter().cloned());
            found.insert(name, fact.id.clone());
        }
    }
    found
}

fn group(
    name: &str,
    keys: &BTreeMap<String, VisualNode>,
    nodes: Vec<String>,
    upstream_nodes: Vec<String>,
    definitions: BTreeMap<String, String>,
    extra: impl Serialize,
) -> DependencyGroup {
    let local = nodes
        .iter()
        .filter(|id| *id != "backend/kernel")
        .map(|id| (id, &keys[id].hash))
        .collect::<Vec<_>>();
    let key = hash(&(
        "viz-visual-dependency-group-1",
        name,
        local,
        &upstream_nodes,
        definitions.values().collect::<BTreeSet<_>>(),
        extra,
    ));
    DependencyGroup {
        key,
        nodes,
        upstream_nodes,
        definitions,
    }
}

fn chart_data_node(node: &VisualNode) -> bool {
    matches!(
        node.kind.as_str(),
        "schema"
            | "missing_policy"
            | "column"
            | "group_partition"
            | "summary_reducer"
            | "summary_sort"
            | "summary_interpolation"
            | "summary_deviation_finalizer"
            | "summary_extremum"
            | "arrange"
            | "mark_filter"
            | "channel"
            | "facet_partition"
            | "uncertainty_band"
            | "line_sampling"
            | "link_helper"
            | "linked_projection"
            | "linked_histogram"
    )
}

fn kernel_inputs(nodes: &BTreeMap<String, VisualNode>, stage: Stage) -> Vec<String> {
    nodes
        .values()
        .filter(|node| match stage {
            Stage::Map => node.kind == "kernel",
            Stage::Project => matches!(
                node.kind.as_str(),
                "schema"
                    | "missing_policy"
                    | "channel"
                    | "mark_filter"
                    | "linked_projection"
                    | "linked_histogram"
            ),
            Stage::Reduce => matches!(
                node.kind.as_str(),
                "schema"
                    | "missing_policy"
                    | "group_partition"
                    | "summary_reducer"
                    | "summary_extremum"
            ),
        })
        .map(|node| node.id.clone())
        .collect()
}

fn dependency_groups(
    p: &Program,
    facts: &BTreeMap<String, Fact>,
    def: &Def,
    fact: &Fact,
    nodes: &BTreeMap<String, VisualNode>,
    kernel: &VizResult<GpuKernel>,
    data_helpers: BTreeMap<String, String>,
) -> VizResult<DependencyGroups> {
    let collect = |predicate: fn(&VisualNode) -> bool| {
        nodes
            .values()
            .filter(|n| predicate(n))
            .map(|n| n.id.clone())
            .collect::<Vec<_>>()
    };
    let chart = match &def.body {
        Body::Chart(plot) => Some(plot),
        _ => None,
    };
    let data_nodes =
        collect(|n| chart_data_node(n) || matches!(n.kind.as_str(), "function" | "kernel"));
    let contracts = [&def.requires, &def.ensures].map(|exprs| {
        exprs
            .iter()
            .map(|expr| canon_expr(expr, p, facts))
            .collect::<Vec<_>>()
    });
    let summary_order = chart.and_then(|c| c.summary.as_ref()).map(|summary| {
        summary
            .aggregates
            .iter()
            .map(|a| &a.alias)
            .collect::<Vec<_>>()
    });
    let mut data_definitions = named_definitions(fact.calls.clone(), facts);
    data_definitions.extend(data_helpers);
    if let Some(link) = chart.and_then(|plot| plot.links.as_ref()) {
        data_definitions.insert(
            link.normalization
                .as_deref()
                .unwrap_or(LINKED_NORMALIZATION)
                .into(),
            link.normalization(p)?.definition_id().into(),
        );
    }
    let data = group(
        "data",
        nodes,
        data_nodes,
        vec![],
        data_definitions,
        (
            chart.is_none().then_some(&fact.id),
            contracts,
            &def.needs,
            summary_order,
        ),
    );
    let layout_definitions = chart
        .into_iter()
        .flat_map(|plot| stdlib::LayoutOp::for_mark(plot.kind))
        .map(|op| Ok((op.qualified(), op.fact()?.id.clone())))
        .collect::<VizResult<BTreeMap<_, _>>>()?;
    let layout = group(
        "layout",
        nodes,
        collect(|n| {
            n.kind == "reference_layout"
                || n.id == "presentation/kind"
                || n.id == "presentation/bins"
        }),
        collect(|n| n.kind == "geometry"),
        layout_definitions,
        (),
    );
    let animation_definitions = [
        "interaction/animation",
        "interaction/update",
        "interaction/timeline",
    ]
    .into_iter()
    .filter_map(|id| nodes.get(id))
    .filter_map(|node| {
        Some((
            node.metadata["symbol"].as_str()?,
            node.metadata["definition_id"].as_str()?,
        ))
    })
    .map(|(symbol, id)| (symbol.to_owned(), id.to_owned()))
    .collect();
    let callout_inputs = nodes
        .values()
        .filter(|node| node.id.starts_with("interaction/"))
        .flat_map(|node| node.input_nodes.iter().cloned())
        .filter(|id| !id.starts_with("interaction/"))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let presentation = group(
        "presentation",
        nodes,
        collect(|n| {
            matches!(
                n.id.as_str(),
                "presentation/title" | "presentation/axes" | "presentation/units"
            ) || n.id.starts_with("interaction/")
        }),
        callout_inputs,
        animation_definitions,
        chart.map(|plot| plot.marks.iter().map(|mark| &mark.name).collect::<Vec<_>>()),
    );
    let policy = matches!(def.body, Body::Chart(_) | Body::Kernel(_))
        .then(gpu_lowering_policy_id)
        .transpose()?;
    let policy_definitions = || {
        policy
            .into_iter()
            .map(|id| {
                (
                    format!("std::compiler::{GPU_LOWERING_SYMBOL}"),
                    id.to_owned(),
                )
            })
            .collect::<BTreeMap<_, _>>()
    };
    let device_nodes = collect(|n| {
        matches!(
            n.id.as_str(),
            "backend/compute" | "backend/kernel" | "performance"
        )
    });
    let (dependencies, diagnostic_code) = match kernel {
        Ok(k) => {
            let upstream = &nodes["backend/kernel"].input_nodes;
            let source_inputs = upstream
                .iter()
                .map(|id| (id, &nodes[id].hash))
                .collect::<Vec<_>>();
            let mut roots = k.obligations.clone();
            if let Some(plot) = chart
                && let Some(link) = &plot.links
            {
                roots.extend([link.bin.clone(), link.selection.clone()]);
            }
            // Project and scalar map use source definitions embedded in the
            // shader. Reduction consumes the reductions, not the chart's
            // separately executed mark expressions.
            if k.stage != Stage::Reduce {
                roots.extend(fact.calls.iter().cloned());
            }
            let mut definitions = named_definitions(roots, facts);
            definitions.extend(policy_definitions());
            if k.stage == Stage::Reduce
                && let Some(summary) = chart.and_then(|plot| plot.summary.as_ref())
            {
                definitions.extend(stdlib::reduction_helpers(summary)?);
            }
            if let Some(link) = chart.and_then(|plot| plot.links.as_ref()) {
                definitions.insert(
                    link.normalization
                        .as_deref()
                        .unwrap_or(LINKED_NORMALIZATION)
                        .into(),
                    link.normalization(p)?.definition_id().into(),
                );
            }
            let local_definition = chart.is_none().then_some(&fact.id);
            (
                group(
                    "eligible_device",
                    nodes,
                    device_nodes,
                    upstream.clone(),
                    definitions,
                    (
                        &k.shader_hash,
                        &k.linked_program,
                        k.stage,
                        k.precision,
                        k.columns,
                        k.marks,
                        k.workgroup,
                        source_inputs,
                        local_definition,
                    ),
                ),
                None,
            )
        }
        Err(error) => (
            group(
                "eligible_device",
                nodes,
                device_nodes,
                vec![],
                policy_definitions(),
                &error.code,
            ),
            Some(error.code.clone()),
        ),
    };
    Ok(DependencyGroups {
        data,
        layout,
        eligible_device: DeviceDependencyGroup {
            dependencies,
            eligible: kernel.is_ok(),
            diagnostic_code,
        },
        presentation,
    })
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
    if let Body::Chart(plot) = &d.body {
        plot.check_interaction_with_params(&d.params)
            .map_err(|error| error.at(name))?;
    }
    let kernel = gpu_kernel(p, facts, name);
    let mut nodes = BTreeMap::new();
    let mut data_helpers = BTreeMap::new();
    if let Body::Chart(plot) = &d.body {
        data_helpers = stdlib::reference_data_helpers(plot)?;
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
            for (id, helper) in [("links/bin", &l.bin), ("links/selection", &l.selection)] {
                let fact = facts
                    .get(helper)
                    .ok_or_else(|| Diagnostic::new("E_FACT", "missing linked helper").at(helper))?;
                nodes.insert(
                    id.into(),
                    node(
                        id,
                        "link_helper",
                        helper,
                        &fact.id,
                        vec![],
                        vec![],
                        vec![fact.signature.clone()],
                        Some(render_def(&p[helper])),
                        serde_json::json!({"name":helper,"id":fact.id,"precision":"f32"}),
                    ),
                );
            }
            let normalization = l.normalization(p)?;
            let normalization_name = l.normalization.as_deref().unwrap_or(LINKED_NORMALIZATION);
            let normalization_def = if let Some(name) = &l.normalization {
                p.get(name).cloned()
            } else {
                stdlib::linked("links", "linked_unit_fraction")?.remove("linked_unit_fraction")
            };
            let id = "links/normalization";
            nodes.insert(
                id.into(),
                node(
                    id,
                    "link_helper",
                    normalization_name,
                    normalization.definition_id(),
                    vec![],
                    vec![],
                    vec!["(f64, f64) -> f64".into()],
                    normalization_def.as_ref().map(render_def),
                    serde_json::json!({"name":normalization_name,"id":normalization.definition_id(),"precision":"f32"}),
                ),
            );
            // Both coordinated plots use the same three normalized channels,
            // including the slice channel even when it is not projected.
            // As with geometry nodes, hash local wiring and keep expression
            // changes on the channel nodes themselves.
            let mut selected_inputs = l
                .projection
                .map(|a| format!("marks/0/{}", a.name()))
                .to_vec();
            let slice = format!("marks/0/{}", l.histogram.name());
            if !selected_inputs.contains(&slice) {
                selected_inputs.push(slice.clone());
            }
            if plot.marks.first().is_some_and(|m| m.when.is_some()) {
                selected_inputs.push("marks/0/when".into());
            }
            let id = "links/projection";
            let selection = (
                l.projection,
                l.histogram,
                &facts[&l.selection].id,
                normalization.definition_id(),
                &selected_inputs,
            );
            nodes.insert(
                id.into(),
                node(
                    id,
                    "linked_projection",
                    "Brushable projection",
                    selection,
                    [
                        selected_inputs.clone(),
                        vec!["links/selection".into(), "links/normalization".into()],
                    ]
                    .concat(),
                    selected_inputs.clone(),
                    vec![],
                    None,
                    serde_json::json!(l.projection),
                ),
            );
            let id = "links/histogram";
            let deps = vec![slice, "links/projection".into()];
            nodes.insert(
                id.into(),
                node(
                    id,
                    "linked_histogram",
                    "Linked distribution",
                    (selection, l.bins, &facts[&l.bin].id),
                    [
                        deps.clone(),
                        vec!["links/bin".into(), "links/selection".into()],
                    ]
                    .concat(),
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
            const INTERPOLATION: &str = "summary/type7_interpolate";
            const SAMPLE_SD: &str = "summary/sample_sd_from_norm";
            const SAMPLE_SE: &str = "summary/sample_se_from_norm";
            if let Some(helper) = data_helpers.get(stdlib::TYPE7_QUALIFIED) {
                nodes.insert(
                    INTERPOLATION.into(),
                    node(
                        INTERPOLATION,
                        "summary_interpolation",
                        "Type-7 interpolation",
                        helper,
                        vec![],
                        vec![],
                        vec!["f64".into()],
                        None,
                        serde_json::json!({
                            "symbol":stdlib::TYPE7_QUALIFIED, "definition_id":helper,
                            "placement":"cpu",
                            "implementations":["checked_interpreter","generated_rust"],
                        }),
                    ),
                );
            }
            for (id, symbol, label) in [
                (
                    SAMPLE_SD,
                    stdlib::SD_QUALIFIED,
                    "Sample SD from centered norm",
                ),
                (
                    SAMPLE_SE,
                    stdlib::SE_QUALIFIED,
                    "Sample SE from centered norm",
                ),
            ] {
                if let Some(helper) = data_helpers.get(symbol) {
                    nodes.insert(
                        id.into(),
                        node(
                            id,
                            "summary_deviation_finalizer",
                            label,
                            (helper, stdlib::DEVIATION_IMPLEMENTATION),
                            vec![],
                            vec![],
                            vec!["f64".into()],
                            None,
                            serde_json::json!({
                                "symbol":symbol,"definition_id":helper,"placement":"cpu",
                                "implementation":stdlib::DEVIATION_IMPLEMENTATION,
                                "implementations":["checked_interpreter","generated_rust"],
                            }),
                        ),
                    );
                }
            }
            for (kind, symbol, id) in stdlib::EXTREMA {
                if let Some(helper) = data_helpers.get(symbol) {
                    let label = if kind == Statistic::Min {
                        "Minimum of two measures"
                    } else {
                        "Maximum of two measures"
                    };
                    nodes.insert(id.into(), node(
                        id, "summary_extremum", label, (helper, stdlib::EXTREMA_IMPLEMENTATION),
                        vec![], vec![], vec!["f64".into()], None,
                        serde_json::json!({
                            "symbol":symbol, "definition_id":helper, "implementation":stdlib::EXTREMA_IMPLEMENTATION,
                            "implementations":["checked_interpreter","generated_rust","generated_wgsl"],
                            "reference_precision":"f64","device_precision":"f32",
                            "reference_order":"first retained value, then source order",
                            "device_order":"segmented tree"
                        }),
                    ));
                }
            }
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
                let mut ins = a
                    .column
                    .as_ref()
                    .map(|c| vec![format!("columns/{c}"), part.clone()])
                    .unwrap_or_else(|| vec![part.clone()]);
                let mut metadata =
                    serde_json::json!({"alias":a.alias,"statistic":a.kind,"column":a.column});
                let probability = a.kind.probability();
                if let Some(probability) = probability {
                    if matches!(a.kind, Statistic::Quantile(_)) {
                        metadata["statistic"] = serde_json::json!("quantile");
                    }
                    metadata["probability"] = serde_json::json!(probability);
                    metadata["method"] = serde_json::json!("type7");
                    metadata["placement"] = serde_json::json!("cpu");
                    if let Some(column) = &a.column {
                        let sorted = format!("summary/sorted/{column}");
                        nodes.entry(sorted.clone()).or_insert_with(|| {
                            node(
                                &sorted,
                                "summary_sort",
                                &format!("Order {column} within each group"),
                                column,
                                ins.clone(),
                                ins.clone(),
                                vec!["f64".into()],
                                None,
                                serde_json::json!({"column": column, "placement": "cpu"}),
                            )
                        });
                        ins = vec![sorted];
                    }
                }
                let mut dependencies = ins.clone();
                if probability.is_some() {
                    dependencies.push(INTERPOLATION.into());
                }
                if let Some((_, _, step)) =
                    stdlib::EXTREMA.iter().find(|(kind, _, _)| *kind == a.kind)
                {
                    dependencies.push((*step).into());
                    metadata["reference_implementation"] =
                        serde_json::json!(stdlib::EXTREMA_IMPLEMENTATION);
                }
                let deviation = match a.kind {
                    Statistic::Sd => Some(SAMPLE_SD),
                    Statistic::Se => Some(SAMPLE_SE),
                    _ => None,
                };
                if let Some(finalizer) = deviation {
                    dependencies.push(finalizer.into());
                    metadata["reference_implementation"] =
                        serde_json::json!(stdlib::DEVIATION_IMPLEMENTATION);
                }
                nodes.insert(
                    id.clone(),
                    node(
                        &id,
                        "summary_reducer",
                        &a.alias,
                        (&a.alias, a.kind, &a.column),
                        dependencies,
                        ins,
                        vec!["f64".into()],
                        None,
                        metadata,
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
                        &format!("{} {}", m.name, plot.kind.channels()[j]),
                        (&ce, deps.clone()),
                        deps,
                        data_input.clone(),
                        vec![],
                        Some(render_expr(e)),
                        serde_json::json!({"mark":m.name,"channel":plot.kind.channels()[j]}),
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
            if let Some(key) = &plot.facet {
                let facet = "facet".to_string();
                let input = format!("columns/{key}");
                let deps = projection
                    .iter()
                    .cloned()
                    .chain([input])
                    .collect::<Vec<_>>();
                nodes.insert(facet.clone(), node(
                    &facet, "facet_partition", "Line facets",
                    (key, &deps), deps.clone(), deps.clone(), vec!["String".into()], None,
                    serde_json::json!({"column":key,"max_panels":MAX_FACETS,"placement":"cpu","domains":"shared","source_indices":true}),
                ));
                projection.push(facet);
            }
            if let Some([lower, upper]) = &plot.uncertainty {
                let id = "uncertainty".to_string();
                let bounds = [canon_expr(lower, p, facts), canon_expr(upper, p, facts)];
                let mut deps = projection.clone();
                deps.extend(data_input.clone());
                deps.extend(bounds.iter().flat_map(expr_calls));
                deps.sort();
                deps.dedup();
                nodes.insert(id.clone(), node(
                    &id, "uncertainty_band", "Line uncertainty",
                    (&bounds, &deps), deps.clone(), deps.clone(), vec!["f64".into()],
                    Some(format!("{}, {}", render_expr(lower), render_expr(upper))),
                    serde_json::json!({"placement":"cpu","guard":"finite lower ≤ center ≤ upper","domains":"shared","gaps":"follow_center"}),
                ));
                projection.push(id);
            }
            if let Some(sampling) = plot.sampling {
                let sample = "sampling".to_string();
                let mut policy = serde_json::json!({
                    "algorithm":"minmax",
                    "budget":sampling.budget,
                    "placement":"cpu",
                    "max_input_rows":MAX_SAMPLING_INPUT,
                    "source_indices":true,
                });
                if plot.uncertainty.is_some() {
                    policy["extrema"] =
                        serde_json::json!(["min_y", "max_y", "min_lower", "max_upper"]);
                    policy["buckets"] = serde_json::json!("per_visible_run");
                }
                nodes.insert(
                    sample.clone(),
                    node(
                        &sample,
                        "line_sampling",
                        "Line extrema envelope",
                        (sampling, projection.clone()),
                        projection.clone(),
                        projection,
                        vec![],
                        None,
                        policy,
                    ),
                );
                projection = vec![sample];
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
        for op in stdlib::LayoutOp::for_mark(plot.kind) {
            let id = op.node_id();
            let helper = op.fact()?;
            let inputs = nodes
                .iter()
                .filter(|(_, node)| node.kind == "geometry")
                .map(|(id, _)| id.clone())
                .collect::<Vec<_>>();
            let mut dependencies = inputs.clone();
            dependencies.push("presentation/kind".into());
            if op == stdlib::LayoutOp::HistogramSlot {
                dependencies.push("presentation/bins".into());
            }
            if matches!(
                op,
                stdlib::LayoutOp::AxisFraction
                    | stdlib::LayoutOp::CartesianStep
                    | stdlib::LayoutOp::SpatialStep
            ) && (plot.kind.uses_cartesian_ticks() || plot.kind.spatial())
            {
                dependencies.push("backend/layout_domain".into());
            }
            dependencies.extend(
                stdlib::LayoutOp::for_mark(plot.kind)
                    .filter(|other| helper.calls.contains(other.name()))
                    .map(|other| other.node_id().to_string()),
            );
            let label = match op {
                stdlib::LayoutOp::CartesianStep => "Cartesian tick spacing",
                stdlib::LayoutOp::SpatialStep => "Spatial tick spacing",
                stdlib::LayoutOp::AxisFraction => "Clipped numeric scale",
                stdlib::LayoutOp::HistogramSlot => "Histogram bin membership",
                stdlib::LayoutOp::CartesianDomain => "Cartesian reference domain",
                stdlib::LayoutOp::SpatialDomain => "Spatial reference domain",
            };
            nodes.insert(
                id.to_string(),
                node(
                    id,
                    "reference_layout",
                    label,
                    (&helper.id, plot.kind),
                    dependencies,
                    inputs,
                    vec!["f64".into()],
                    None,
                    serde_json::json!({
                        "placement":"cpu",
                        "execution":"generated_rust",
                        "symbol":op.qualified(),
                        "definition_id":helper.id,
                        "calls":helper.calls,
                    }),
                ),
            );
        }
        if let Some(interaction) = &plot.interaction {
            if interaction.select {
                let id = "interaction/selection";
                let marks = (0..plot.marks.len())
                    .map(|i| format!("marks/{i}/geometry"))
                    .collect::<Vec<_>>();
                let selection = if let Some((column, param)) = interaction.key_column(&d.params)? {
                    let key = serde_json::json!({
                        "column": column,
                        "name": param.name,
                        "type": param.ty,
                    });
                    let mut inputs = marks.clone();
                    inputs.push("schema".into());
                    node(
                        id,
                        "interaction",
                        "Select by input key",
                        (&marks, &key),
                        inputs.clone(),
                        inputs,
                        vec![param.ty.to_string()],
                        None,
                        serde_json::json!({"mode":"select","key":key}),
                    )
                } else {
                    node(
                        id,
                        "interaction",
                        "Select a mark",
                        &marks,
                        marks.clone(),
                        marks.clone(),
                        vec![],
                        None,
                        serde_json::json!({"mode":"select"}),
                    )
                };
                nodes.insert(id.into(), selection);
            }
            for (order, callout) in interaction.callouts.iter().enumerate() {
                let (id, anchor) = match callout.anchor {
                    CalloutAnchor::Mark { series, index } => (
                        format!("interaction/callout/mark/{series}/{index}"),
                        format!("marks/{series}/geometry"),
                    ),
                    CalloutAnchor::Selection => (
                        "interaction/callout/selection".into(),
                        "interaction/selection".into(),
                    ),
                };
                nodes.insert(id.clone(), node(&id, "callout", &callout.label, (callout, order),
                    vec![anchor.clone()], vec![anchor], vec![], None,
                    serde_json::json!({"label":callout.label,"anchor":callout.anchor,"order":order})));
            }
            for (id, label, animation) in [
                (
                    "interaction/animation",
                    "Animate selection",
                    interaction.animation,
                ),
                (
                    "interaction/update",
                    "Animate data updates",
                    interaction.update,
                ),
            ] {
                let Some(animation) = animation else { continue };
                let name = animation.easing.symbol();
                let easing = stdlib::linked("geometry", name)?;
                let checked = verify(&easing)?;
                let definition = &checked.facts[name].id;
                let input = "interaction/selection".to_owned();
                nodes.insert(id.into(), node(id, "animation", label,
                    (animation, definition), vec![input.clone()], vec![input], vec![], None,
                    serde_json::json!({"duration_ms":animation.duration_ms, "easing":animation.easing,
                        "symbol":format!("std::geometry::{name}"), "definition_id":definition})));
            }
            if let Some((timeline, (column, param))) = interaction
                .timeline
                .as_ref()
                .zip(interaction.timeline_column(&d.params)?)
            {
                let clock = stdlib::linked("geometry", Timeline::SYMBOL)?;
                let checked = verify(&clock)?;
                let definition = &checked.facts[Timeline::SYMBOL].id;
                let id = "interaction/timeline";
                let inputs = vec![
                    "interaction/selection".into(),
                    "schema".into(),
                    "marks/0/geometry".into(),
                ];
                nodes.insert(id.into(), node(
                    id, "animation", "Play the timeline", (timeline, definition, column),
                    inputs.clone(), inputs, vec![param.ty.to_string()], None,
                    serde_json::json!({"column":timeline.column,"input_index":column,
                        "period_ms":timeline.period_ms,"symbol":format!("std::geometry::{}", Timeline::SYMBOL),
                        "definition_id":definition}),
                ));
            }
            for (index, guide) in interaction.guides.iter().enumerate() {
                let id = format!("interaction/guide/{index}");
                nodes.insert(
                    id.clone(),
                    node(
                        &id,
                        "guide",
                        &guide.label,
                        guide,
                        vec![],
                        vec![],
                        vec!["f64".into()],
                        None,
                        serde_json::json!(guide),
                    ),
                );
            }
            if let Some(brush) = &interaction.brush {
                let region = interaction.brush_region().expect("checked brush region");
                let index = interaction
                    .guides
                    .iter()
                    .position(|guide| guide.label == brush.label)
                    .expect("checked brush region index");
                let id = "interaction/brush";
                let input = format!("interaction/guide/{index}");
                nodes.insert(
                    id.into(),
                    node(
                        id,
                        "brush",
                        &brush.label,
                        (brush, region, index),
                        vec![input.clone()],
                        vec![input.clone()],
                        vec!["f64".into()],
                        None,
                        serde_json::json!({"label":brush.label,"step":brush.step,
                            "guide":input,"start":region.start,"end":region.end}),
                    ),
                );
            }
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
        if let Some(units) = &plot.units {
            let id = "presentation/units";
            nodes.insert(
                id.into(),
                node(
                    id,
                    "axis_units",
                    "Declared axis units",
                    units,
                    vec![],
                    vec![],
                    vec![],
                    None,
                    serde_json::json!({"units": units}),
                ),
            );
        }
        if let Ok(k) = &kernel {
            let id = "backend/kernel".to_string();
            let inputs = kernel_inputs(&nodes, k.stage);
            nodes.insert(id.clone(),node(&id,"kernel_plan","Eligible GPU kernel",(&k.id,k.stage,k.precision,k.columns,k.marks),inputs.clone(),inputs,vec![],None,serde_json::json!({"kernel_id":k.id,"lowering_policy_id":gpu_lowering_policy_id()?,"stage":k.stage,"precision":k.precision,"columns":k.columns,"marks":k.marks,"buffers":{"input":format!("{:?}",k.precision),"output":format!("{:?}",k.precision)},"transfers":["upload input if needed","read output if needed"],"runtime_residency":"determined at runtime"})));
        }
        let _ = data_input;
    } else if let Body::Kernel(e) | Body::Fn(e) = &d.body {
        let ce = canon_expr(e, p, facts);
        let calls = expr_calls(&ce);
        let (id, kind, label) = if matches!(d.body, Body::Fn(_)) {
            ("function/body".to_string(), "function", "Function body")
        } else {
            ("kernel/body".to_string(), "kernel", "Kernel body")
        };
        nodes.insert(id.clone(),node(&id,kind,label,(&ce,&calls),calls.clone(),vec![],vec![d.ret.to_string()],Some(render_expr(e)),serde_json::json!({"parameters":d.params.iter().map(|x|(&x.name,&x.ty)).collect::<Vec<_>>()})));
        if let Some(code) = numeric_ir::NumericCode::lower(d)
            && let Some(guards) = code.finite_guards()?
        {
            let classes = "backend/numeric-classes";
            nodes.insert(
                classes.into(),
                node(
                    classes,
                    "numeric_classes",
                    "Known zero and unit operands",
                    &guards.operand_classes,
                    vec![id.clone()],
                    vec![id],
                    vec![],
                    None,
                    serde_json::json!(guards.operand_classes),
                ),
            );
            let name = "backend/numeric-guards";
            let metadata = serde_json::json!(guards);
            nodes.insert(
                name.into(),
                node(
                    name,
                    "numeric_guards",
                    "Scalar finite-result checks",
                    (&guards, &guards.operand_classes),
                    vec![classes.into()],
                    vec![classes.into()],
                    vec![],
                    None,
                    metadata,
                ),
            );
        }
        if let Ok(k) = &kernel {
            let id = "backend/kernel".to_string();
            nodes.insert(id.clone(),node(&id,"kernel_plan","Eligible GPU kernel",(&k.id,k.stage,k.precision,k.columns,k.marks),vec!["kernel/body".into()],vec!["kernel/body".into()],vec![],None,serde_json::json!({"kernel_id":k.id,"lowering_policy_id":gpu_lowering_policy_id()?,"stage":k.stage,"precision":k.precision,"buffers":{"input":format!("{:?}",k.precision),"output":format!("{:?}",k.precision)},"transfers":["upload input if needed","read output if needed"],"runtime_residency":"determined at runtime"})));
        }
    } else {
        return Err(Diagnostic::new(
            "E_GRAPH",
            "visual graph expects a chart, function or kernel",
        )
        .at(name));
    }
    Ok(VisualGraph {
        name: name.into(),
        root: fact.id.clone(),
        dependency_groups: Some(dependency_groups(
            p,
            facts,
            d,
            fact,
            &nodes,
            &kernel,
            data_helpers,
        )?),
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
