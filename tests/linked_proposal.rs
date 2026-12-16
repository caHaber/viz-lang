use serde_json::json;
use viz_lang::{Patch, Store};
use viz_lang_compiler::{ChangeKind, classify_changes, editor, gpu_kernel, visual_graph};

#[test]
fn edited_link_helper_rebuilds_dependents_and_rejects_stale_or_unsupported_work() {
    let mut store = Store::open(":memory:").unwrap();
    store
        .init("use std::charts::braid; fn spare()->bool {true}")
        .unwrap();
    let base = store.snapshot(None).unwrap();
    assert!(base.callers("linked_bin", false).contains("braid"));
    let field = editor::fields(&base.program, &base.facts, "linked_bin")
        .unwrap()
        .remove(0);
    let proposal = |expression: &str| {
        let mut patch = Patch::put(1, "");
        patch.fields.insert(
            "linked_bin".into(),
            vec![editor::FieldEdit {
                id: field.id.clone(),
                hash: field.hash.clone(),
                value: json!(expression),
            }],
        );
        patch
    };
    let change = proposal("fmin(floor(value * bins) + 1.0, bins - 1.0)");
    let preview = store.preview(&change).unwrap();
    assert_eq!(preview.committed, None);
    assert_eq!(preview.affected, ["braid", "linked_bin"]);
    assert_eq!(
        preview.changed_dependencies["braid"]["before"]["linked_bin"],
        base.facts["linked_bin"].id
    );
    assert_ne!(
        preview.changed_dependencies["braid"]["after"]["linked_bin"],
        base.facts["linked_bin"].id
    );
    assert_eq!(store.snapshot(None).unwrap().revision, 1);
    let mut bad_hash = change.clone();
    bad_hash.fields.get_mut("linked_bin").unwrap()[0]
        .hash
        .clear();
    assert_eq!(store.apply(&bad_hash).unwrap_err().code, "E_EDIT");
    assert!(store.apply(&proposal("value / bins")).is_err());
    assert_eq!(store.snapshot(None).unwrap().revision, 1);
    let unrelated = store
        .apply(&Patch::put(1, "fn spare()->bool{false}"))
        .unwrap();
    assert!(unrelated.targets.reused.contains(&"braid".to_owned()));
    let applied = store.apply(&change).unwrap();
    assert_eq!(applied.committed, Some(3));
    assert!(applied.targets.built.contains(&"braid".to_owned()));
    assert_eq!(applied.changed_dependencies, preview.changed_dependencies);
    let after = store.snapshot(None).unwrap();
    let before_graph = visual_graph(&base.program, &base.facts, "braid").unwrap();
    let after_graph = visual_graph(&after.program, &after.facts, "braid").unwrap();
    let changes = classify_changes(&before_graph, &after_graph);
    for id in ["links/bin", "links/histogram", "backend/kernel"] {
        assert!(
            changes
                .iter()
                .any(|c| c.id == id && c.change == ChangeKind::Changed)
        );
    }
    for id in ["links/projection", "links/selection", "marks/0/x"] {
        assert!(
            changes
                .iter()
                .any(|c| c.id == id && c.change == ChangeKind::Unchanged)
        );
    }
    let before = gpu_kernel(&base.program, &base.facts, "braid").unwrap();
    let updated = gpu_kernel(&after.program, &after.facts, "braid").unwrap();
    assert_eq!(before.wgsl, updated.wgsl);
    assert_ne!(before.linked_program, updated.linked_program);
    assert_eq!(store.apply(&proposal("0.0")).unwrap_err().code, "E_STALE");
    assert_eq!(store.snapshot(None).unwrap().revision, 3);
}
