use viz_lang::{
    Mode, Patch, Store,
    replay::{Manifest, NativeComparison, TargetEvidence, manifest, replay},
};
use viz_lang_compiler::hash;

const CHART: &str = r#"
    fn amount(x:f64) -> f64 { identity(x) }
    fn identity(x:f64) -> f64 { x }
    pub chart report(x:f64) {
        compute gpu; missing reject;
        line(x, amount(x)) as "Series";
    }
    law small(x:i64 in 0..=3) { x >= 0 }
    rust fn opaque() -> String needs [IO] = crate::private_module::private_function;
"#;

fn snapshot_store() -> Store {
    let mut store = Store::open(":memory:").unwrap();
    store.init(CHART).unwrap();
    let mut requirement = Patch::put(1, "");
    requirement.mode = Mode::Requirements;
    requirement.reason = "Bind the fixture to the checked chart".into();
    requirement.visual_rules.insert(
        "fixture".into(),
        Some(
            serde_json::from_str(
                r#"{"chart":"report","rows":[[123456789.875]],"series_counts":{"Series":1}}"#,
            )
            .unwrap(),
        ),
    );
    store.apply(&requirement).unwrap();
    store
}

// A transport sender can recompute a checksum at will. Replay still has to
// establish the facts locally using the supplied snapshot.
fn reseal(manifest: &mut Manifest) {
    manifest.digest = hash(&(
        "viz-evidence-manifest",
        manifest.version,
        manifest.revision,
        &manifest.evidence,
        &manifest.native,
    ));
}

#[test]
fn deterministic_manifest_revalidates_read_only_and_retains_scope() {
    let store = snapshot_store();
    let head = store.snapshot(None).unwrap();
    let receipt = manifest(&head).unwrap();
    let encoded = serde_json::to_string(&receipt).unwrap();
    assert_eq!(
        encoded,
        serde_json::to_string(&manifest(&head).unwrap()).unwrap()
    );
    assert!(!encoded.contains("123456789.875"));
    assert!(!encoded.contains("private_module"));
    assert!(!encoded.contains("/proc/self/exe"));
    let decoded: Manifest = serde_json::from_str(&encoded).unwrap();
    assert_eq!(receipt, decoded);
    assert_eq!(decoded.evidence.laws["small"].cases, 4);
    assert!(decoded.evidence.solver.is_none());
    assert!(decoded.evidence.checked_only.contains("amount"));
    assert!(decoded.evidence.definitions["opaque"].opaque);
    assert_eq!(
        decoded.evidence.definitions["amount"].dependencies["identity"],
        decoded.evidence.definitions["identity"].id
    );
    assert!(matches!(
        decoded.evidence.targets["report"],
        TargetEvidence::Validated { .. }
    ));
    assert_eq!(decoded.evidence.fixtures["fixture"].checks, 1);
    assert_eq!(
        replay(&head, &decoded).unwrap().native,
        NativeComparison::SameFingerprint
    );

    let mut remote = decoded;
    remote.revision = 21;
    remote.native.executable_sha256 = "1".repeat(64);
    reseal(&mut remote);
    let replayed = replay(&head, &remote).unwrap();
    assert_eq!(replayed.native, NativeComparison::NotComparable);
    assert_eq!(replayed.native_differences, ["executable_sha256"]);
    assert_eq!(replayed.source_revision, 21);
    assert_eq!(replayed.local_revision, head.revision);
    assert_eq!(store.snapshot(None).unwrap().revision, head.revision);
}

#[test]
fn replay_rejects_altered_transport_and_changed_local_inputs() {
    let mut store = snapshot_store();
    let head = store.snapshot(None).unwrap();
    let receipt = manifest(&head).unwrap();

    let mut edited = receipt.clone();
    edited.evidence.laws.get_mut("small").unwrap().cases += 1;
    assert_eq!(
        replay(&head, &edited).unwrap_err().code,
        "E_REPLAY_MANIFEST"
    );
    reseal(&mut edited);
    let error = replay(&head, &edited).unwrap_err();
    assert_eq!(error.code, "E_REPLAY_STALE");
    assert_eq!(error.details.unwrap()["section"], "finite laws");

    let mut invalid_revision = receipt.clone();
    invalid_revision.revision = 0;
    reseal(&mut invalid_revision);
    assert_eq!(
        replay(&head, &invalid_revision).unwrap_err().code,
        "E_REPLAY_MANIFEST"
    );

    let mut invalid_native = receipt.clone();
    invalid_native.native.executable_sha256 = String::new();
    reseal(&mut invalid_native);
    assert_eq!(
        replay(&head, &invalid_native).unwrap_err().code,
        "E_REPLAY_MANIFEST"
    );

    let mut unchecked = head;
    unchecked.facts.get_mut("report").unwrap().id.clear();
    assert_eq!(
        replay(&unchecked, &receipt).unwrap_err().code,
        "E_REPLAY_STALE"
    );

    let mut rule_patch = Patch::put(2, "");
    rule_patch.mode = Mode::Requirements;
    rule_patch.reason = "Run the same assertion on a new fixture".into();
    let mut rule = unchecked.rules["fixture"].clone();
    rule.rows[0] = serde_json::json!([17.0]);
    rule_patch.visual_rules.insert("fixture".into(), Some(rule));
    store.apply(&rule_patch).unwrap();
    let next = store.snapshot(None).unwrap();
    let error = replay(&next, &receipt).unwrap_err();
    assert_eq!(error.code, "E_REPLAY_STALE");
    assert_eq!(error.details.unwrap()["section"], "fixtures");
    let revised = manifest(&next).unwrap();
    assert_ne!(
        receipt.evidence.fixtures["fixture"].dataset,
        revised.evidence.fixtures["fixture"].dataset
    );

    store
        .apply(&Patch::put(3, "fn identity(x:f64) -> f64 { x + 1.0 }"))
        .unwrap();
    let changed = store.snapshot(None).unwrap();
    let error = replay(&changed, &revised).unwrap_err();
    assert_eq!(error.code, "E_REPLAY_STALE");
    assert_eq!(error.details.unwrap()["section"], "definitions");
    assert_ne!(
        manifest(&changed).unwrap().evidence.definitions["report"].id,
        revised.evidence.definitions["report"].id
    );
}

#[test]
#[ignore = "requires a local z3 executable"]
fn solver_obligations_are_reestablished_locally() {
    let mut store = Store::open(":memory:").unwrap();
    store.init("use std::stats::histogram_bin_i64;").unwrap();
    let head = store.snapshot(None).unwrap();
    let receipt = manifest(&head).unwrap();
    let proof = receipt.evidence.solver.as_ref().unwrap();
    assert!(!proof.model.is_empty());
    assert!(proof.proved.contains_key("histogram_bin_i64"));
    let mut fake_query = receipt.clone();
    fake_query
        .evidence
        .solver
        .as_mut()
        .unwrap()
        .proved
        .get_mut("histogram_bin_i64")
        .unwrap()
        .query
        .clear();
    reseal(&mut fake_query);
    assert_eq!(
        replay(&head, &fake_query).unwrap_err().details.unwrap()["section"],
        "solver"
    );
    assert_eq!(
        replay(&head, &receipt).unwrap().native,
        NativeComparison::SameFingerprint
    );
}

#[test]
fn exact_fixture_inputs_survive_publication_and_invalidate_replay() {
    let mut store = Store::open(":memory:").unwrap();
    store
        .init("chart trace(x:f64,y:f64){missing reject; line(x,y);}")
        .unwrap();
    let mut patch = Patch::put(1, "");
    patch.mode = Mode::Requirements;
    patch.reason = "Record exact signed zero in the fixture".into();

    let initial: viz_lang::VisualRule = serde_json::from_str(
        r#"{"chart":"trace","rows":[{"x":0,"y":0.0},{"x":1,"y":1}],"kind":"line"}"#,
    )
    .unwrap();
    let reordered: viz_lang::VisualRule = serde_json::from_str(
        r#"{"kind":"line","rows":[{"y":0.0,"x":0},{"y":1,"x":1}],"chart":"trace"}"#,
    )
    .unwrap();
    assert_eq!(initial.identity(), reordered.identity());
    patch.visual_rules.insert("trace".into(), Some(initial));
    assert_eq!(store.apply(&patch).unwrap().committed, Some(2));

    let old = manifest(&store.snapshot(None).unwrap()).unwrap();
    let mut signed = reordered;
    signed.rows[0]["y"] = serde_json::json!(-0.0);
    patch.base = 2;
    patch
        .visual_rules
        .insert("trace".into(), Some(signed.clone()));
    assert_eq!(store.apply(&patch).unwrap().committed, Some(3));
    assert_eq!(store.history().unwrap()[0]["kind"], "requirements");

    let snapshot = store.snapshot(None).unwrap();
    let new = manifest(&snapshot).unwrap();
    assert_eq!(new.evidence.fixtures["trace"].rule, signed.identity());
    assert_ne!(
        old.evidence.fixtures["trace"].dataset,
        new.evidence.fixtures["trace"].dataset
    );
    let error = replay(&snapshot, &old).unwrap_err();
    assert_eq!(error.code, "E_REPLAY_STALE");
    assert_eq!(error.details.unwrap()["section"], "fixtures");
    patch.base = 3;
    assert_eq!(store.apply(&patch).unwrap().committed, None);
}

#[test]
fn fixture_replay_rechecks_the_exact_ordered_statistic_dependency() {
    let mut store = Store::open(":memory:").unwrap();
    store
        .init(include_str!("../viz/examples/percentiles.viz"))
        .unwrap();
    let mut requirement = Patch::put(1, "");
    requirement.mode = Mode::Requirements;
    requirement.reason = "Observe the interpolation used by the chart".into();
    requirement.visual_rules.insert(
        "quantiles".into(),
        Some(
            serde_json::from_value(serde_json::json!({
                "chart":"percentiles","rows":[["A",1.0],["A",3.0],["B",2.0],["B",8.0]],
                "group_counts":[2,2],"series_counts":{"P10":2,"P50":2,"P90":2}
            }))
            .unwrap(),
        ),
    );
    let receipt = store.apply(&requirement).unwrap();
    let snapshot = store.snapshot(None).unwrap();
    let graph =
        viz_lang_compiler::visual_graph(&snapshot.program, &snapshot.facts, "percentiles").unwrap();
    let expected = receipt.visual_evidence["quantiles"].data_helpers.clone();
    assert_eq!(expected.len(), 1);
    let symbol = "std::stats::type7_interpolate";
    assert_eq!(
        expected[symbol],
        graph.dependency_groups.unwrap().data.definitions[symbol]
    );
    let mut proof = manifest(&snapshot).unwrap();
    assert_eq!(proof.evidence.fixtures["quantiles"].data_helpers, expected);
    replay(&snapshot, &proof).unwrap();
    proof
        .evidence
        .fixtures
        .get_mut("quantiles")
        .unwrap()
        .data_helpers
        .clear();
    reseal(&mut proof);
    assert_eq!(
        replay(&snapshot, &proof).unwrap_err().code,
        "E_REPLAY_STALE"
    );
    assert_eq!(store.history().unwrap().len(), 2);
}
