use serde_json::{Value, json};
use viz_lang_compiler::{
    DependencyGroups, VisualGraph,
    editor::{FieldEdit, edit, fields},
    gpu_kernel, gpu_lowering_policy_id, parse, verify, visual_graph,
};

const PROJECT: &str = r#"
fn leaf(x:f64)->f64 { x+1.0 }
fn lift(x:f64)->f64 { leaf(x) }
fn unrelated(x:f64)->f64 { x-2.0 }
chart c(x:f64,y:f64) { compute gpu; missing reject; scatter(x,lift(y)); }
"#;

fn groups(graph: &VisualGraph) -> &DependencyGroups {
    graph.dependency_groups.as_ref().unwrap()
}

fn graph(src: &str, name: &str) -> VisualGraph {
    let program = parse(src).unwrap();
    let report = verify(&program).unwrap();
    let graph = visual_graph(&program, &report.facts, name).unwrap();
    assert_eq!(graph.root, report.facts[name].id);
    if let Ok(kernel) = gpu_kernel(&program, &report.facts, name) {
        assert_eq!(
            graph.nodes["backend/kernel"].metadata["kernel_id"],
            kernel.id
        );
    }
    graph
}

fn guarded(src: &str, id: &str, value: Value) -> (VisualGraph, FieldEdit) {
    let program = parse(src).unwrap();
    let report = verify(&program).unwrap();
    let field = fields(&program, &report.facts, "c")
        .unwrap()
        .into_iter()
        .find(|field| field.id == id)
        .unwrap();
    let patch = FieldEdit {
        id: field.id,
        hash: field.hash,
        value,
    };
    let candidate = edit(&program, &report.facts, "c", std::slice::from_ref(&patch)).unwrap();
    let checked = verify(&candidate).unwrap();
    (
        visual_graph(&candidate, &checked.facts, "c").unwrap(),
        patch,
    )
}

#[test]
fn title_change_keeps_direct_device_key_with_legacy_root_bound_kernel_id() {
    let before = graph(PROJECT, "c");
    let (after, mut patch) = guarded(PROJECT, "presentation/title", json!("New title"));
    let a = groups(&before);
    let b = groups(&after);
    assert!(a.eligible_device.eligible);
    assert_eq!(a.data, b.data);
    assert_eq!(a.layout, b.layout);
    assert_eq!(a.eligible_device, b.eligible_device);
    assert_ne!(a.presentation, b.presentation);
    assert_ne!(before.root, after.root);
    assert_ne!(
        before.nodes["backend/kernel"].hash,
        after.nodes["backend/kernel"].hash
    );

    let changed = parse(&PROJECT.replace("scatter(", "title \"Concurrent\"; scatter(")).unwrap();
    let report = verify(&changed).unwrap();
    patch.value = json!("Stale title");
    assert_eq!(
        edit(&changed, &report.facts, "c", &[patch])
            .unwrap_err()
            .code,
        "E_EDIT"
    );
}

#[test]
fn channel_and_transitive_helper_changes_reach_the_device_and_preserve_layout() {
    let before = graph(PROJECT, "c");
    let (after, _) = guarded(PROJECT, "marks/0/y", json!("lift(y) + 2.0"));
    let affected = graph(&PROJECT.replace("x+1.0", "x+2.0"), "c");
    let unrelated = graph(&PROJECT.replace("x-2.0", "x-3.0"), "c");
    let renamed = graph(&PROJECT.replace("leaf", "renamed"), "c");
    let a = groups(&before);
    assert_eq!(before.root, unrelated.root);
    assert_eq!(a, groups(&unrelated));
    assert_eq!(before.root, renamed.root);
    assert_eq!(a.data.key, groups(&renamed).data.key);
    assert_ne!(a.data.definitions, groups(&renamed).data.definitions);
    assert_eq!(a.data.definitions.len(), 2);
    assert!(a.data.definitions.contains_key("leaf"));
    for changed in [&after, &affected] {
        let b = groups(changed);
        assert_ne!(a.data.key, b.data.key);
        assert_ne!(
            a.eligible_device.dependencies.key,
            b.eligible_device.dependencies.key
        );
        assert_eq!(a.layout, b.layout);
        assert_eq!(a.presentation, b.presentation);
        assert_eq!(
            before.nodes["marks/0/geometry"].hash,
            changed.nodes["marks/0/geometry"].hash
        );
    }
    assert!(
        before.nodes["backend/kernel"]
            .input_nodes
            .contains(&"marks/0/y".into())
    );
}

#[test]
fn reference_layout_bins_and_bundled_dependencies_have_a_separate_key() {
    let source = "chart c(x:f64) { missing drop; bins 24; histogram(x); }";
    let before = graph(source, "c");
    let (after, _) = guarded(source, "presentation/bins", json!(31));
    let a = groups(&before);
    let b = groups(&after);
    assert_eq!(a.data, b.data);
    assert_ne!(a.layout.key, b.layout.key);
    assert_eq!(a.presentation, b.presentation);
    assert_eq!(a.eligible_device, b.eligible_device);
    assert!(!a.eligible_device.eligible);
    assert_eq!(a.layout.definitions.len(), 4);
    assert!(
        a.layout
            .definitions
            .contains_key("std::stats::histogram_slot")
    );
    assert!(
        a.layout
            .definitions
            .contains_key("std::viz::cartesian_domain_endpoint")
    );
    assert!(
        before.nodes["backend/layout_ticks"]
            .dependencies
            .contains(&"backend/layout_domain".into())
    );
    assert!(a.layout.upstream_nodes.contains(&"marks/0/geometry".into()));
    assert!(
        before.nodes["backend/histogram_slot"]
            .dependencies
            .contains(&"presentation/bins".into())
    );

    let shadowed = graph(
        &format!("fn histogram_slot(v:f64,l:f64,h:f64,n:f64)->f64 {{ 42.0 }} {source}"),
        "c",
    );
    assert_eq!(a.layout, groups(&shadowed).layout);
}

#[test]
fn linked_bins_and_selection_have_source_and_device_dependencies() {
    let linked = "chart c(a:f64,b:f64,c:f64) { compute gpu; missing reject; link { projection x,y; histogram z, 4; } scatter3d(a,b,c); }";
    let before = graph(linked, "c");
    let after = graph(&linked.replace("projection x,y", "projection y,x"), "c");
    let a = groups(&before);
    let b = groups(&after);
    assert!(a.data.definitions.contains_key("linked_selected"));
    assert!(a.data.definitions.contains_key("linked_bin"));
    assert!(
        a.eligible_device
            .dependencies
            .definitions
            .contains_key("linked_selected")
    );
    assert!(
        a.eligible_device
            .dependencies
            .upstream_nodes
            .contains(&"links/projection".into())
    );
    assert_ne!(a.data.key, b.data.key);
    assert_ne!(
        a.eligible_device.dependencies.key,
        b.eligible_device.dependencies.key
    );
    assert_eq!(a.layout, b.layout);
}

#[test]
fn scalar_kernels_are_queryable_but_cpu_summary_stays_ineligible() {
    let before = graph("kernel c(x:f64)->f64 { x+1.0 }", "c");
    let after = graph("kernel c(x:f64)->f64 { x+2.0 }", "c");
    let a = groups(&before);
    let b = groups(&after);
    assert!(a.eligible_device.eligible);
    assert_ne!(a.data.key, b.data.key);
    assert_ne!(
        a.eligible_device.dependencies.key,
        b.eligible_device.dependencies.key
    );
    assert_eq!(a.layout, b.layout);
    assert_eq!(a.presentation, b.presentation);

    let source = "chart c(g:String,x:f64) { missing drop; data rows |> group_by(g) |> summarize(q=quantile(x,0.25)); scatter(group_index,q); }";
    let cpu = graph(source, "c");
    assert!(!groups(&cpu).eligible_device.eligible);
    assert!(!cpu.nodes.contains_key("backend/kernel"));
    let invalid = parse(&source.replace("missing drop;", "missing drop; compute gpu;")).unwrap();
    assert!(verify(&invalid).is_err());
}

#[test]
fn existing_serialized_graphs_remain_readable() {
    let graph = graph(PROJECT, "c");
    let mut json = serde_json::to_value(&graph).unwrap();
    assert_eq!(
        serde_json::from_value::<VisualGraph>(json.clone()).unwrap(),
        graph
    );
    json.as_object_mut().unwrap().remove("dependency_groups");
    let old = serde_json::from_value::<VisualGraph>(json).unwrap();
    assert_eq!(old.root, graph.root);
    assert_eq!(old.nodes, graph.nodes);
    assert_eq!(old.dependency_groups, None);
}

#[test]
fn changing_a_reducer_invalidates_only_its_checked_data_and_device_dependencies() {
    const SRC: &str = "chart c(g:String,x:f64) { compute gpu; missing reject; data rows |> group_by(g) |> summarize(a=min(x)); scatter(group_index,a); }";
    let before = graph(SRC, "c");
    let id = "summary/reducers/a/statistic";
    let (after, patch) = guarded(SRC, id, json!("max"));
    let (a, b) = (groups(&before), groups(&after));
    assert_ne!(a.data.key, b.data.key);
    assert_ne!(
        a.eligible_device.dependencies.key,
        b.eligible_device.dependencies.key
    );
    assert_eq!(a.presentation, b.presentation);
    for (graph, symbol, other) in [
        (&before, "minimum_pair", "maximum_pair"),
        (&after, "maximum_pair", "minimum_pair"),
    ] {
        let group = groups(graph);
        let node = format!("summary/{symbol}");
        assert!(
            graph.nodes["summary/reducers/a"]
                .dependencies
                .contains(&node)
        );
        assert!(!graph.nodes.contains_key(&format!("summary/{other}")));
        assert!(
            group
                .eligible_device
                .dependencies
                .upstream_nodes
                .contains(&node)
        );
        let mut expected = group.data.definitions.clone();
        expected.insert(
            "std::compiler::gpu_lowering".into(),
            gpu_lowering_policy_id().unwrap().into(),
        );
        assert_eq!(expected, group.eligible_device.dependencies.definitions);
    }
    let (retitled, _) = guarded(SRC, "presentation/title", json!("Lowest temperature"));
    assert_eq!(groups(&retitled).eligible_device, a.eligible_device);
    assert_eq!(groups(&retitled).data, a.data);
    let changed = parse(&SRC.replace("min(x)", "max(x)")).unwrap();
    let report = verify(&changed).unwrap();
    let rejected = edit(&changed, &report.facts, "c", &[patch]).unwrap_err();
    assert_eq!(rejected.code, "E_EDIT");
}
