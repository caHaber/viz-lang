use serde_json::json;
use viz_lang::{
    ChannelEdit, Mode, Patch, Store,
    replay::{manifest, replay},
};
use viz_lang_compiler::{ChangeKind, Diagnostic, hash, visual_graph};

const BASE: &str = r#"
fn independent()->bool { true }
chart trace(x:f64,y:f64) { compute gpu; missing reject; line(x,y) as "Trace"; }
"#;

fn channel(axis: &str, expression: &str) -> ChannelEdit {
    ChannelEdit {
        chart: "trace".into(),
        series: "Trace".into(),
        channel: axis.into(),
        expression: expression.into(),
    }
}

fn chart_title(title: &str) -> String {
    format!(
        r#"chart trace(x:f64,y:f64) {{ compute gpu; missing reject; title "{title}"; line(x,y) as "Trace"; }}"#
    )
}

#[test]
fn graph_groups_name_additions_removals_and_title_only_changes() {
    let mut store = Store::open(":memory:").unwrap();
    let initialized = store.init(BASE).unwrap();
    let groups = &initialized.dependency_group_changes["trace"];
    assert_eq!(groups.len(), 4);
    assert!(
        groups
            .values()
            .all(|group| group["change"] == "added" && group["before"].is_null())
    );
    assert!(
        initialized.visual_changes["trace"]
            .iter()
            .all(|node| node.change == ChangeKind::Added)
    );

    let changed = store.apply(&Patch::put(1, chart_title("Status"))).unwrap();
    let groups = &changed.dependency_group_changes["trace"];
    assert_eq!(groups.len(), 1);
    assert_eq!(groups["presentation"]["change"], "changed");
    assert_ne!(
        groups["presentation"]["before"],
        groups["presentation"]["after"]
    );
    assert!(
        changed.visual_changes["trace"]
            .iter()
            .any(|node| node.id == "backend/kernel" && node.change == ChangeKind::Changed)
    );

    let mut remove = Patch::put(2, "");
    remove.remove.insert("trace".into());
    let removed = store.apply(&remove).unwrap();
    assert!(
        removed.dependency_group_changes["trace"]
            .values()
            .all(|group| group["change"] == "removed" && group["after"].is_null())
    );
    assert!(
        removed.visual_changes["trace"]
            .iter()
            .all(|node| node.change == ChangeKind::Removed)
    );
    assert!(removed.visual_graph_diagnostics.is_empty());
}

#[test]
fn channel_rebase_keeps_disjoint_edits_and_reports_conflicting_hashes() {
    let mut store = Store::open(":memory:").unwrap();
    store.init(BASE).unwrap();
    let mut x = Patch::put(1, "");
    x.channels.push(channel("x", "x+1.0"));
    store.apply(&x).unwrap();
    let mut y = Patch::put(1, "");
    y.channels.push(channel("y", "y+1.0"));
    let receipt = store.apply(&y).unwrap();
    assert_eq!(receipt.committed, Some(3));
    assert_eq!(
        receipt.dependency_group_changes["trace"]
            .keys()
            .collect::<Vec<_>>(),
        ["data", "eligible_device"]
    );

    let before = store.snapshot(Some(1)).unwrap();
    let head = store.snapshot(None).unwrap();
    let error = store.apply(&x).unwrap_err();
    assert_eq!(error.code, "E_STALE");
    let detail = error.details.unwrap();
    let observed = &detail["channel"];
    for (label, snapshot) in [("before", before), ("head", head)] {
        let graph = visual_graph(&snapshot.program, &snapshot.facts, "trace").unwrap();
        assert_eq!(observed[label]["status"], "available");
        assert_eq!(observed[label]["node"]["id"], "marks/0/x");
        assert_eq!(
            observed[label]["node"]["hash"],
            graph.nodes["marks/0/x"].hash
        );
        assert_eq!(
            observed[label]["dependency_groups"]["data"],
            graph.dependency_groups.unwrap().data.key
        );
    }
    assert_ne!(
        observed["before"]["node"]["hash"],
        observed["head"]["node"]["hash"]
    );
    assert_eq!(
        observed["before"]["dependency_groups"]["presentation"],
        observed["head"]["dependency_groups"]["presentation"]
    );
    assert_eq!(store.history().unwrap().len(), 3);

    let mut invalid = Patch::put(3, "");
    invalid.channels.push(channel("y", "true"));
    assert_eq!(store.preview(&invalid).unwrap_err().code, "E_TYPE");
    assert_eq!(store.history().unwrap().len(), 3);
}

#[test]
fn absent_chart_and_graph_failure_are_distinct() {
    let mut store = Store::open(":memory:").unwrap();
    store.init(BASE).unwrap();
    let before = store.snapshot(None).unwrap();
    let mut missing_fact = before.facts.clone();
    missing_fact.remove("trace");
    let view = before.visual_changes(&before.program, &missing_fact, &["trace".into()]);
    assert!(view.nodes.is_empty() && view.groups.is_empty());
    assert_eq!(view.diagnostics["trace"]["before"]["status"], "available");
    assert_eq!(view.diagnostics["trace"]["after"]["status"], "unavailable");
    assert_eq!(
        view.diagnostics["trace"]["after"]["diagnostic"]["code"],
        "E_FACT"
    );

    let mut remove = Patch::put(1, "");
    remove.remove.insert("trace".into());
    store.apply(&remove).unwrap();
    let mut edit = Patch::put(1, "");
    edit.channels.push(channel("x", "x+1.0"));
    let Diagnostic { code, details, .. } = store.apply(&edit).unwrap_err();
    assert_eq!(code, "E_STALE");
    let detail = details.unwrap();
    assert_eq!(detail["channel"]["before"]["status"], "available");
    assert_eq!(detail["channel"]["head"]["status"], "missing");
}

#[test]
fn persisted_fixture_keys_are_independent_of_group_scope_and_replayed_locally() {
    let mut store = Store::open(":memory:").unwrap();
    store.init(BASE).unwrap();
    let mut patch = Patch::put(1, "");
    patch.mode = Mode::Requirements;
    patch.reason = "Check reference mark count".into();
    patch.visual_rules.insert(
        "trace_rows".into(),
        Some(
            serde_json::from_value(json!({
                "chart":"trace","rows":[[1,4],[2,5]],"series_counts":{"Trace":2},
            }))
            .unwrap(),
        ),
    );
    let candidate = store.preview(&patch).unwrap();
    assert_eq!(
        candidate.visual_fixture_key_changes["trace_rows"]["before"],
        serde_json::Value::Null
    );
    assert!(store.visual_fixture_key_changes(1, 1).unwrap().is_empty());

    let published = store.apply(&patch).unwrap();
    let old_key = &published.visual_evidence["trace_rows"].key;
    let after = store
        .apply(&Patch::put(2, chart_title("Changed label")))
        .unwrap();
    assert!(!after.dependency_group_changes["trace"].contains_key("data"));
    assert_ne!(after.visual_evidence["trace_rows"].key, *old_key);
    assert_eq!(
        store.visual_fixture_key_changes(2, 3).unwrap(),
        after.visual_fixture_key_changes
    );
    let current = store.snapshot(None).unwrap();
    let mut receipt = manifest(&current).unwrap();
    assert_eq!(
        receipt.evidence.fixtures["trace_rows"].key,
        after.visual_evidence["trace_rows"].key
    );
    assert!(replay(&current, &receipt).is_ok());

    receipt.evidence.fixtures.get_mut("trace_rows").unwrap().key = old_key.clone();
    receipt.digest = hash(&(
        "viz-evidence-manifest",
        receipt.version,
        receipt.revision,
        &receipt.evidence,
        &receipt.native,
    ));
    let stale = replay(&current, &receipt).unwrap_err();
    assert_eq!(stale.code, "E_REPLAY_STALE");
    assert_eq!(stale.details.unwrap()["section"], "fixtures");
}
