use viz_lang::{ChannelEdit, Patch, Store};

const BASE: &str = r#"
fn axis(v: i64) -> f64 { to_float(v) }
pub chart latency(sample: i64, ms: i64) {
 title "Latency"; axes "Observation", "Latency"; missing reject;
 line(axis(sample), axis(ms)) as "Latency";
}
"#;

fn edit(channel: &str, expression: &str) -> ChannelEdit {
    ChannelEdit {
        chart: "latency".into(),
        series: "Latency".into(),
        channel: channel.into(),
        expression: expression.into(),
    }
}

#[test]
fn explicit_read_and_new_expression_dependencies_are_checked() {
    let mut store = Store::open(":memory:").unwrap();
    store.init(BASE).unwrap();
    store
        .apply(&Patch::put(1, "fn axis(v:i64)->f64 {to_float(v)+1.0}"))
        .unwrap();
    let mut p = Patch::put(1, "fn other()->bool {true}");
    p.read.insert("axis".into());
    assert_eq!(store.apply(&p).unwrap_err().code, "E_STALE");
    let mut p = Patch::put(1, "");
    p.channels.push(edit("x", "axis(sample)"));
    assert_eq!(store.apply(&p).unwrap_err().code, "E_STALE");
}

#[test]
fn filter_change_stales_channel_rebase_but_axes_are_independent() {
    let mut store = Store::open(":memory:").unwrap();
    store.init(BASE).unwrap();
    let mut x = Patch::put(1, "");
    x.channels.push(edit("x", "to_float(sample)+1.0"));
    store.apply(&x).unwrap();
    let mut y = Patch::put(1, "");
    y.channels.push(edit("y", "to_float(ms)+1.0"));
    assert!(store.apply(&y).is_ok());

    let mut store = Store::open(":memory:").unwrap();
    store.init(BASE).unwrap();
    let mut filter = Patch::put(1, "");
    filter.channels.push(edit("when", "sample > 0"));
    store.apply(&filter).unwrap();
    let mut x = Patch::put(1, "");
    x.channels.push(edit("x", "to_float(sample)+1.0"));
    assert_eq!(store.apply(&x).unwrap_err().code, "E_STALE");
}

#[test]
fn duplicate_channel_and_invalid_input_are_rejected() {
    let mut store = Store::open(":memory:").unwrap();
    store.init(BASE).unwrap();
    let mut p = Patch::put(1, "");
    p.channels = vec![edit("x", "to_float(sample)"), edit("x", "to_float(ms)")];
    assert_eq!(store.apply(&p).unwrap_err().code, "E_PATCH");
    let mut p = Patch::put(1, "");
    p.channels.push(edit("x", "this is not valid !!!"));
    assert_eq!(store.apply(&p).unwrap_err().code, "E_PARSE");
}

#[test]
fn standalone_compute_edit_and_stale_compute_edit() {
    let mut store = Store::open(":memory:").unwrap();
    store.init(BASE).unwrap();
    let p: Patch =
        serde_json::from_value(serde_json::json!({"base":1,"compute":{"latency":"gpu"}})).unwrap();
    store.apply(&p).unwrap();
    let p: Patch =
        serde_json::from_value(serde_json::json!({"base":1,"compute":{"latency":"reference"}}))
            .unwrap();
    assert_eq!(store.apply(&p).unwrap_err().code, "E_STALE");
}

#[test]
fn stale_axis_edit_rejects_changes_to_new_chart_clauses() {
    const CHART: &str = r#"chart latency(sample: f64, ms: f64, station: String) {
        missing reject;
        axes "Observation", "Latency";
        line(sample, ms) as "Latency";
    }"#;
    for clause in [
        "sample minmax(10);",
        "uncertainty(ms - 1.0, ms + 1.0);",
        "facet by(station);",
        "units \"sample\", \"ms\";",
    ] {
        let mut store = Store::open(":memory:").unwrap();
        store.init(CHART).unwrap();
        let changed = CHART.replace("line(sample", &format!("{clause} line(sample"));
        assert_eq!(
            store.apply(&Patch::put(1, changed)).unwrap().committed,
            Some(2)
        );

        let mut stale = Patch::put(1, "");
        stale.channels.push(edit("x", "sample + 1.0"));
        assert_eq!(
            store.preview(&stale).unwrap_err().code,
            "E_STALE",
            "{clause}"
        );
        assert_eq!(store.apply(&stale).unwrap_err().code, "E_STALE", "{clause}");
        assert_eq!(store.snapshot(None).unwrap().revision, 2);
    }
}

#[test]
fn changes_in_a_non_axis_helper_stale_axis_edits() {
    let mut store = Store::open(":memory:").unwrap();
    let source = BASE.replace(
        "line(axis(sample), axis(ms)) as \"Latency\";",
        "line(axis(sample), axis(ms)) as \"Latency\" when visible(sample);",
    );
    store
        .init(&format!(
            "fn visible(sample:i64)->bool {{sample > 0}}\n{source}"
        ))
        .unwrap();
    store
        .apply(&Patch::put(1, "fn visible(sample:i64)->bool {sample > 1}"))
        .unwrap();
    let mut stale = Patch::put(1, "");
    stale.channels.push(edit("x", "to_float(sample) + 1.0"));
    let error = store.apply(&stale).unwrap_err();
    assert_eq!(error.code, "E_STALE");
    assert_eq!(error.definition.as_deref(), Some("visible"));
}
