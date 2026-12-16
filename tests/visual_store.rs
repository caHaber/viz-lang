use viz_lang::{Mode, Patch, Store, VisualRule};
use viz_lang_compiler::render;

const CHART: &str = r#"pub chart latency(sample: i64, ms: i64) {
 title "Capped latency"; axes "Observation", "Latency (ms)"; missing reject;
 line(to_float(sample), to_float(ms)) as "Latency";
}"#;

#[test]
fn requirements_are_checked_persisted_and_removed_by_revision() {
    let mut store = Store::open(":memory:").unwrap();
    store.init(CHART).unwrap();
    let rule:VisualRule=serde_json::from_value(serde_json::json!({"chart":"latency","rows":[{"sample":0,"ms":10}],"series_counts":{"Latency":1}})).unwrap();
    let mut p = Patch::put(1, "");
    p.mode = Mode::Requirements;
    p.reason = "fix dataset contract".into();
    p.visual_rules.insert("latency_rows".into(), Some(rule));
    let receipt = store.apply(&p).unwrap();
    assert_eq!(receipt.committed, Some(2));
    assert!(receipt.visual_evidence.contains_key("latency_rows"));
    assert!(store.snapshot(Some(1)).unwrap().rules.is_empty());
    assert_eq!(store.snapshot(None).unwrap().rules.len(), 1);
    let mut bad = Patch::put(2, "");
    bad.mode = Mode::Requirements;
    bad.reason = "bad assertion".into();
    let mut wrong = store.snapshot(None).unwrap().rules["latency_rows"].clone();
    wrong.series_counts.insert("Latency".into(), 7);
    bad.visual_rules.insert("latency_rows".into(), Some(wrong));
    assert_eq!(store.apply(&bad).unwrap_err().code, "E_VISUAL");
}

#[test]
fn semantic_channel_edits_are_renderable_and_report_graph_changes() {
    let mut store = Store::open(":memory:").unwrap();
    store.init(CHART).unwrap();
    let mut p = Patch::put(1, "");
    p.channels.push(viz_lang::ChannelEdit {
        chart: "latency".into(),
        series: "Latency".into(),
        channel: "x".into(),
        expression: "to_float(sample) + 1.0".into(),
    });
    let r = store.apply(&p).unwrap();
    assert_eq!(r.committed, Some(2));
    assert!(
        r.visual_changes["latency"]
            .iter()
            .any(|c| c.id == "marks/0/x" && c.change == viz_lang_compiler::ChangeKind::Changed)
    );
    let snap = store.snapshot(None).unwrap();
    let text = render(&snap.program);
    assert!(text.contains("to_float(sample) + 1.0"));
}

#[test]
fn stale_channel_write_is_rejected_but_independent_channel_rebases() {
    let mut store = Store::open(":memory:").unwrap();
    store.init(CHART).unwrap();
    let edit = |channel: &str, expression: &str| viz_lang::ChannelEdit {
        chart: "latency".into(),
        series: "Latency".into(),
        channel: channel.into(),
        expression: expression.into(),
    };
    let mut x = Patch::put(1, "");
    x.channels.push(edit("x", "to_float(sample) + 1.0"));
    store.apply(&x).unwrap();
    let mut y = Patch::put(1, "");
    y.channels.push(edit("y", "to_float(ms) + 2.0"));
    assert_eq!(store.apply(&y).unwrap().committed, Some(3));
    let mut stale = Patch::put(1, "");
    stale.channels.push(edit("x", "to_float(sample) + 4.0"));
    assert_eq!(store.apply(&stale).unwrap_err().code, "E_STALE");
}
