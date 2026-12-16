use serde_json::{Value, json};
use viz_lang::{Mode, Patch, Store, VisualRule};

const SOURCE: &str = r#"
chart trace(x:f64, y:f64) { missing reject; scatter(x, y) as "Signal"; }
"#;

fn fixture(tolerance_one: f64) -> VisualRule {
    serde_json::from_value(json!({
        "chart": "trace",
        "rows": [[0.0, 0.0], [1.0, 1.0]],
        "points": [
            {"series": "Signal", "index": 0, "value": [0.125, 0.0, 0.0], "tolerance": 0.25},
            {"series": "Signal", "index": 1, "value": [1.0, 1.0, 0.0], "tolerance": tolerance_one}
        ]
    }))
    .unwrap()
}

fn requirement(base: i64, name: &str, rule: Option<VisualRule>) -> Patch {
    let mut patch = Patch::put(base, "");
    patch.mode = Mode::Requirements;
    patch.reason = "Update checked visual requirement fixture".into();
    patch.visual_rules.insert(name.into(), rule);
    patch
}

fn assertion_patch(store: &Store, chart: &str, fixture: &str, edits: &[(&str, f64)]) -> Patch {
    let descriptor = store.requirement_fields(chart, fixture).unwrap();
    let fields = descriptor["fields"].as_array().unwrap();
    let mut guard = descriptor["assertion_edits"].clone();
    guard["edits"] = Value::Array(
        edits
            .iter()
            .map(|(id, value)| {
                let field = fields.iter().find(|field| field["id"] == *id).unwrap();
                json!({"id": id, "hash": field["hash"], "value": value})
            })
            .collect(),
    );
    serde_json::from_value(json!({
        "base": descriptor["base"],
        "mode": "requirements",
        "reason": "Adjust checked fixture numeric assertion",
        "assertion_edits": guard,
    }))
    .unwrap()
}

fn setup(tolerance_one: f64) -> Store {
    let mut store = Store::open(":memory:").unwrap();
    store.init(SOURCE).unwrap();
    store
        .apply(&requirement(1, "signal", Some(fixture(tolerance_one))))
        .unwrap();
    store
}

fn assert_blocked(report: &Value) {
    assert_eq!(report["status"], "blocked");
    assert!(report["proposal"].is_null());
    assert!(report["committed"].is_null());
    assert!(
        !report["conflicts"]
            .as_array()
            .expect("conflicts array")
            .is_empty()
    );
}

#[test]
fn transfers_disjoint_numeric_and_unrelated_fixture_changes() {
    // Disjoint numeric edit on the same fixture.
    let mut store = setup(0.25);
    let original = assertion_patch(&store, "trace", "signal", &[("points/0/tolerance", 0.2)]);
    let concurrent = assertion_patch(&store, "trace", "signal", &[("points/1/tolerance", 0.15)]);
    assert_eq!(store.apply(&concurrent).unwrap().committed, Some(3));

    let history = store.history().unwrap();
    let head = store.snapshot(None).unwrap();
    let head_fields = store.requirement_fields("trace", "signal").unwrap();
    let expected_hash = head_fields["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|field| field["id"] == "points/0/tolerance")
        .unwrap()["hash"]
        .as_str()
        .unwrap()
        .to_owned();

    let report = store.transfer_requirements(&original, "trace").unwrap();
    assert_eq!(report["status"], "ready");
    assert!(report["committed"].is_null());
    assert!(!report["proposal"].is_null());
    assert_eq!(store.history().unwrap(), history);
    assert_eq!(store.snapshot(None).unwrap().revision, 3);
    assert_eq!(store.apply(&original).unwrap_err().code, "E_STALE");

    let transferred: Patch = serde_json::from_value(report["proposal"].clone()).unwrap();
    assert_eq!(transferred.base, 3);
    assert_eq!(report["fields"]["points/1/tolerance"]["head"], 0.15);
    assert_eq!(report["context_changes"], json!({}));
    assert_eq!(report["fields"]["points/0/tolerance"]["draft"], 0.2);
    assert_eq!(report["fixture_changes"]["signal"]["change"], "changed");
    assert_eq!(report["review"]["status"], "passed");
    assert_eq!(report["source_review"]["status"], "passed");
    assert_eq!(transferred.mode, Mode::Requirements);
    assert_eq!(transferred.reason, original.reason);
    let guard = transferred.assertion_edits.as_ref().unwrap();
    assert_eq!(guard.chart, "trace");
    assert_eq!(guard.fixture, "signal");
    assert_eq!(guard.before, head.facts["trace"].id);
    assert_eq!(guard.checker, head.checker);
    assert_eq!(guard.rules, head.chart_rules_id("trace"));
    assert_eq!(guard.rule_id, head.rules["signal"].identity());
    assert_eq!(
        guard.data_id,
        original.assertion_edits.as_ref().unwrap().data_id
    );
    assert_eq!(guard.edits.len(), 1);
    assert_eq!(guard.edits[0].id, "points/0/tolerance");
    assert_eq!(guard.edits[0].hash, expected_hash);
    assert_eq!(guard.edits[0].value.to_bits(), 0.2_f64.to_bits());

    assert_eq!(store.apply(&transferred).unwrap().committed, Some(4));
    let merged = store.snapshot(None).unwrap();
    assert_eq!(merged.rules["signal"].points[0].tolerance, 0.2);
    assert_eq!(merged.rules["signal"].points[1].tolerance, 0.15);

    // Unrelated named fixture added on the same chart.
    let mut store = setup(0.25);
    let original = assertion_patch(&store, "trace", "signal", &[("points/0/tolerance", 0.2)]);
    store
        .apply(&requirement(2, "extra", Some(fixture(0.25))))
        .unwrap();

    let history = store.history().unwrap();
    let head = store.snapshot(None).unwrap();
    let report = store.transfer_requirements(&original, "trace").unwrap();
    assert_eq!(report["status"], "ready");
    assert!(report["committed"].is_null());
    assert_eq!(store.history().unwrap(), history);
    assert_eq!(store.apply(&original).unwrap_err().code, "E_STALE");

    let transferred: Patch = serde_json::from_value(report["proposal"].clone()).unwrap();
    assert_eq!(transferred.base, 3);
    let guard = transferred.assertion_edits.as_ref().unwrap();
    assert_eq!(guard.rules, head.chart_rules_id("trace"));
    assert_eq!(guard.rule_id, head.rules["signal"].identity());
    assert_eq!(store.apply(&transferred).unwrap().committed, Some(4));
    let merged = store.snapshot(None).unwrap();
    assert_eq!(merged.rules["signal"].points[0].tolerance, 0.2);
    assert!(merged.rules.contains_key("extra"));
}

#[test]
fn compares_numeric_fields_by_exact_bits_including_signed_zero() {
    // Disjoint change from -0.0 to 0.0 is eligible and preserves 0.0 bits.
    let mut store = setup(-0.0);
    let original = assertion_patch(&store, "trace", "signal", &[("points/0/tolerance", 0.2)]);
    let flip_zero = assertion_patch(&store, "trace", "signal", &[("points/1/tolerance", 0.0)]);
    assert_eq!(store.apply(&flip_zero).unwrap().committed, Some(3));

    let history = store.history().unwrap();
    let report = store.transfer_requirements(&original, "trace").unwrap();
    assert_eq!(report["status"], "ready");
    assert!(report["committed"].is_null());
    assert_eq!(store.history().unwrap(), history);
    assert_eq!(store.apply(&original).unwrap_err().code, "E_STALE");

    let transferred: Patch = serde_json::from_value(report["proposal"].clone()).unwrap();
    assert_eq!(store.apply(&transferred).unwrap().committed, Some(4));
    let merged = store.snapshot(None).unwrap();
    assert_eq!(merged.rules["signal"].points[0].tolerance, 0.2);
    assert_eq!(
        merged.rules["signal"].points[1].tolerance.to_bits(),
        0.0_f64.to_bits()
    );

    // Overlap on the same numeric field when head flipped -0.0 to 0.0 is blocked.
    let mut store = setup(-0.0);
    let original = assertion_patch(&store, "trace", "signal", &[("points/1/tolerance", 0.2)]);
    let flip_zero = assertion_patch(&store, "trace", "signal", &[("points/1/tolerance", 0.0)]);
    assert_eq!(store.apply(&flip_zero).unwrap().committed, Some(3));

    let history = store.history().unwrap();
    let report = store.transfer_requirements(&original, "trace").unwrap();
    assert_blocked(&report);
    assert_eq!(report["fields"]["points/1/tolerance"]["overlap"], true);
    assert_eq!(store.history().unwrap(), history);
    assert_eq!(store.apply(&original).unwrap_err().code, "E_STALE");
}

#[test]
fn blocks_when_chart_dataset_fixed_assertions_fixture_overlap_or_review_fail() {
    // 1. Changed chart definition.
    let mut store = setup(0.25);
    let original = assertion_patch(&store, "trace", "signal", &[("points/0/tolerance", 0.2)]);
    store
        .apply(&Patch::put(
            2,
            r#"chart trace(x:f64, y:f64) { missing reject; scatter(x + 0.01, y) as "Signal"; }"#,
        ))
        .unwrap();
    let history = store.history().unwrap();
    assert_blocked(&store.transfer_requirements(&original, "trace").unwrap());
    assert_eq!(store.history().unwrap(), history);
    assert_eq!(store.apply(&original).unwrap_err().code, "E_STALE");

    // 2. Changed dataset rows.
    let mut store = setup(0.25);
    let original = assertion_patch(&store, "trace", "signal", &[("points/0/tolerance", 0.2)]);
    let mut changed_data = fixture(0.25);
    changed_data.rows[0][0] = json!(0.01);
    store
        .apply(&requirement(2, "signal", Some(changed_data)))
        .unwrap();
    let history = store.history().unwrap();
    assert_blocked(&store.transfer_requirements(&original, "trace").unwrap());
    assert_eq!(store.history().unwrap(), history);
    assert_eq!(store.apply(&original).unwrap_err().code, "E_STALE");

    // 3. Changed fixed assertions.
    let mut store = setup(0.25);
    let original = assertion_patch(&store, "trace", "signal", &[("points/0/tolerance", 0.2)]);
    let mut changed_fixed = fixture(0.25);
    changed_fixed.dropped_rows = Some(0);
    store
        .apply(&requirement(2, "signal", Some(changed_fixed)))
        .unwrap();
    let history = store.history().unwrap();
    assert_blocked(&store.transfer_requirements(&original, "trace").unwrap());
    assert_eq!(store.history().unwrap(), history);
    assert_eq!(store.apply(&original).unwrap_err().code, "E_STALE");

    // 4. Missing fixture.
    let mut store = setup(0.25);
    let original = assertion_patch(&store, "trace", "signal", &[("points/0/tolerance", 0.2)]);
    store.apply(&requirement(2, "signal", None)).unwrap();
    let history = store.history().unwrap();
    assert_blocked(&store.transfer_requirements(&original, "trace").unwrap());
    assert_eq!(store.history().unwrap(), history);
    assert_eq!(store.apply(&original).unwrap_err().code, "E_STALE");

    // 5. Overlapping numeric field edit.
    let mut store = setup(0.25);
    let original = assertion_patch(&store, "trace", "signal", &[("points/0/tolerance", 0.2)]);
    let overlap = assertion_patch(&store, "trace", "signal", &[("points/0/tolerance", 0.18)]);
    store.apply(&overlap).unwrap();
    let history = store.history().unwrap();
    assert_blocked(&store.transfer_requirements(&original, "trace").unwrap());
    assert_eq!(store.history().unwrap(), history);
    assert_eq!(store.apply(&original).unwrap_err().code, "E_STALE");

    // 6. A failed source review must block the transfer.
    let mut store = setup(0.25);
    let failing = assertion_patch(&store, "trace", "signal", &[("points/0/tolerance", 0.05)]);
    store
        .apply(&requirement(2, "extra", Some(fixture(0.25))))
        .unwrap();
    let history = store.history().unwrap();
    assert_blocked(&store.transfer_requirements(&failing, "trace").unwrap());
    assert_eq!(store.history().unwrap(), history);
    assert_eq!(store.apply(&failing).unwrap_err().code, "E_STALE");
}

#[test]
fn requires_newer_revision_and_rejects_malformed_historical_guards() {
    let mut store = setup(0.25);
    let original = assertion_patch(&store, "trace", "signal", &[("points/0/tolerance", 0.2)]);

    // Current head is not newer than patch.base.
    assert_blocked(&store.transfer_requirements(&original, "trace").unwrap());

    store
        .apply(&requirement(2, "extra", Some(fixture(0.25))))
        .unwrap();
    let history = store.history().unwrap();

    let mut bad_checker = original.clone();
    bad_checker.assertion_edits.as_mut().unwrap().checker = "old-checker".into();
    let mut bad_before = original.clone();
    bad_before.assertion_edits.as_mut().unwrap().before = "wrong-chart-id".into();
    let mut bad_rules = original.clone();
    bad_rules.assertion_edits.as_mut().unwrap().rules = "wrong-rules-id".into();
    let mut bad_rule_id = original.clone();
    bad_rule_id.assertion_edits.as_mut().unwrap().rule_id = "wrong-rule-id".into();
    let mut bad_data_id = original.clone();
    bad_data_id.assertion_edits.as_mut().unwrap().data_id = "wrong-data-id".into();
    let mut bad_field_hash = original.clone();
    bad_field_hash.assertion_edits.as_mut().unwrap().edits[0].hash = "wrong-field-hash".into();

    for malformed in [
        bad_checker,
        bad_before,
        bad_rules,
        bad_rule_id,
        bad_data_id,
        bad_field_hash,
    ] {
        assert_eq!(
            store
                .transfer_requirements(&malformed, "trace")
                .unwrap_err()
                .code,
            "E_STALE"
        );
    }

    assert_eq!(store.history().unwrap(), history);
    assert_eq!(store.apply(&original).unwrap_err().code, "E_STALE");
}

#[test]
fn explains_signed_zero_and_native_only_changes_separately_from_drafts() {
    // 1. Concurrent head changes a noneditable point coordinate (0.0 -> -0.0),
    //    adds a native-only assertion (dropped_rows: None -> Some(0)),
    //    and also changes an editable tolerance (points/1/tolerance: 0.25 -> 0.15).
    let mut store = setup(0.25);
    let original = assertion_patch(&store, "trace", "signal", &[("points/0/tolerance", 0.2)]);

    let mut updated = fixture(0.15);
    updated.points[0].value[2] = -0.0;
    updated.dropped_rows = Some(0);
    assert_eq!(
        store
            .apply(&requirement(2, "signal", Some(updated)))
            .unwrap()
            .committed,
        Some(3)
    );

    let history = store.history().unwrap();
    let report = store.transfer_requirements(&original, "trace").unwrap();
    assert_blocked(&report);
    assert!(
        report["conflicts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["reason"] == "context_changed")
    );

    let context_changes = report["context_changes"]
        .as_object()
        .expect("context_changes object");

    // Exact signed-zero change on noneditable point coordinate (RFC 6901 pointer).
    let z = &context_changes["/points/0/value/2"];
    assert_eq!(z["change"], "changed");
    assert_eq!(z["before"].as_f64().unwrap().to_bits(), 0.0_f64.to_bits());
    assert_eq!(z["after"].as_f64().unwrap().to_bits(), (-0.0_f64).to_bits());

    // Native-only assertion added.
    assert_eq!(
        context_changes["/dropped_rows"],
        json!({"change": "added", "before": null, "after": 0})
    );

    // Editable tolerance is reported in `fields`, never in `context_changes`.
    assert!(!context_changes.contains_key("/points/1/tolerance"));
    assert_eq!(context_changes.len(), 2);
    assert_eq!(report["fields"]["points/1/tolerance"]["head"], 0.15);

    assert_eq!(store.history().unwrap(), history);
    assert_eq!(store.apply(&original).unwrap_err().code, "E_STALE");

    // 2. Removing a native-only assertion blocks transfer and reports "removed".
    let mut store = Store::open(":memory:").unwrap();
    store.init(SOURCE).unwrap();
    let mut with_native = fixture(0.25);
    with_native.dropped_rows = Some(0);
    assert_eq!(
        store
            .apply(&requirement(1, "signal", Some(with_native)))
            .unwrap()
            .committed,
        Some(2)
    );
    let original = assertion_patch(&store, "trace", "signal", &[("points/0/tolerance", 0.2)]);
    assert_eq!(
        store
            .apply(&requirement(2, "signal", Some(fixture(0.25))))
            .unwrap()
            .committed,
        Some(3)
    );

    let report = store.transfer_requirements(&original, "trace").unwrap();
    assert_blocked(&report);
    assert_eq!(
        report["context_changes"],
        json!({
            "/dropped_rows": {"change": "removed", "before": 0, "after": null}
        })
    );
}
