use viz_lang::{Patch, Store};

#[test]
fn preview_receipt_explains_semantic_edges_and_proposal_does_not_publish() {
    let mut store = Store::open(":memory:").unwrap();
    store
        .init("fn value() -> i64 { 1 } pub fn total() -> i64 { value() + 1 }")
        .unwrap();
    let patch = Patch::put(1, "fn value() -> i64 { 2 }");
    let receipt = store.preview(&patch).unwrap();
    assert_eq!(receipt.committed, None);
    assert!(receipt.semantic_dependencies["total"].contains_key("value"));
    assert_eq!(
        receipt.definition_changes["value"]["before"]["signature"],
        "() -> i64"
    );
    assert_eq!(store.snapshot(None).unwrap().revision, 1);
    assert_eq!(store.proposal(&patch).unwrap().revision, 1);
}

#[test]
fn receipt_names_reused_and_dropped_evidence_and_client_impact() {
    let mut store = Store::open(":memory:").unwrap();
    let initial = store.init("fn value()->i64 {1} pub fn total()->i64 {value()+1} fn spare()->i64 {7} law bound(){total()<10}").unwrap();
    let old = store.snapshot(None).unwrap();
    let receipt = store
        .preview(&Patch::put(1, "fn value()->i64 {2}"))
        .unwrap();
    assert!(
        receipt
            .evidence_dropped
            .contains(&old.facts["value"].check_key)
    );
    assert!(
        receipt
            .evidence_reuse
            .contains(&old.facts["spare"].check_key)
    );
    assert!(
        receipt
            .evidence_dropped
            .contains(&initial.laws["bound"].key)
    );
    assert_eq!(
        receipt.law_evidence_changes["bound"]["before"],
        initial.laws["bound"].key
    );
    assert_ne!(
        receipt.law_evidence_changes["bound"]["after"],
        initial.laws["bound"].key
    );
    assert_eq!(
        receipt.changed_dependencies["total"]["before"]["value"],
        old.facts["value"].id
    );
    assert_eq!(
        receipt.changed_dependencies["total"]["after"]["value"],
        receipt.definition_changes["value"]["after"]["id"]
    );
    assert_eq!(receipt.client_compatibility["total"]["compatible"], true);
    assert_eq!(receipt.client_compatibility["value"]["compatible"], true);
}

#[test]
fn receipts_include_checks_reused_across_many_revisions() {
    let mut store = Store::open(":memory:").unwrap();
    let initial = store
        .init("pub kernel scale(x:f64)->f64 {x*2.0} fn counter()->i64 {0} law always(){true}")
        .unwrap();
    let first = store.snapshot(None).unwrap();
    let stable = &first.facts["scale"].check_key;
    let law = &initial.laws["always"].key;
    let mut expected = initial.evidence_added.clone();
    expected.retain(|key| key != &first.facts["counter"].check_key);
    assert!(
        expected.len() > 3,
        "expected backend validation evidence too"
    );
    for rev in 1..=4 {
        let change = Patch::put(rev, format!("fn counter()->i64 {{{rev}}}"));
        let preview = store.preview(&change).unwrap();
        assert_eq!(preview.evidence_reuse, expected);
        assert!(preview.evidence_reuse.contains(stable));
        assert!(preview.evidence_reuse.contains(law));
        assert_eq!(preview.evidence_dropped.len(), 1);
        assert_eq!(preview.evidence_added.len(), 1);
        let published = store.apply(&change).unwrap();
        assert_eq!(preview.evidence_reuse, published.evidence_reuse);
        assert!(published.law_evidence_changes.is_empty());
    }
    let edit = store
        .preview(&Patch::put(5, "pub kernel scale(x:f64)->f64 {x*3.0}"))
        .unwrap();
    assert!(edit.evidence_dropped.contains(stable));
    assert!(edit.evidence_dropped.len() > 1);
    assert!(
        edit.invalidated_proofs.is_empty(),
        "a runtime-checked kernel has no solver proof to invalidate"
    );
}
