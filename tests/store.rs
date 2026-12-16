use serde_json::json;
use viz_lang::{Mode, Patch, Store};
use viz_lang_compiler::{parse, render, run};

fn start(source: &str) -> Store {
    let mut s = Store::open(":memory:").unwrap();
    assert_eq!(s.init(source).unwrap().committed, Some(1));
    s
}

#[test]
fn kernel_target_cache_reuses_unrelated_edits_and_invalidates_chart_dependents() {
    let source = r#"
kernel transform(x:f64)->f64 { x + 1.0 }
chart view(x:f64) { missing reject; line(transform(x), x); }
fn unrelated()->i64 { 7 }
"#;
    let mut store = Store::open(":memory:").unwrap();
    let first = store.init(source).unwrap();
    assert!(first.targets.built.contains(&"transform".to_owned()));
    assert!(first.targets.built.contains(&"view".to_owned()));

    let unrelated = store
        .apply(&Patch::put(1, "fn unrelated()->i64 { 8 }"))
        .unwrap();
    assert!(unrelated.targets.reused.contains(&"transform".to_owned()));
    assert!(unrelated.targets.reused.contains(&"view".to_owned()));

    let changed = store
        .apply(&Patch::put(2, "kernel transform(x:f64)->f64 { x + 2.0 }"))
        .unwrap();
    assert!(changed.targets.built.contains(&"transform".to_owned()));
    assert!(changed.targets.built.contains(&"view".to_owned()));
}

const PROGRAM: &str = r#"
fn member() -> i64 { 40 }
fn seasonal() -> i64 { 40 }
pub fn total() -> i64 { member() + seasonal() }
law cap() { total() <= 100 }
fn free() -> bool { false }
law free_check() { !free() }
"#;

#[test]
fn stale_disjoint_writes_can_still_violate_a_law() {
    let mut s = start(PROGRAM);
    let a = Patch::put(1, "fn member() -> i64 {60}");
    let b = Patch::put(1, "fn seasonal() -> i64 {60}");
    assert_eq!(s.preview(&b).unwrap().committed, None);
    assert_eq!(s.history().unwrap().len(), 1);
    let report = s.apply(&a).unwrap();
    assert_eq!(report.typechecked, ["member"]);
    assert_eq!(report.affected, ["cap", "member", "total"]);
    assert_eq!(report.reused_types, 5);
    assert!(report.laws["free_check"].reused);
    assert!(!report.laws["cap"].reused);
    let err = s.apply(&b).unwrap_err();
    assert_eq!(err.code, "E_LAW");
    assert_eq!(err.definition.as_deref(), Some("cap"));
    assert_eq!(s.history().unwrap().len(), 2);
    let old = s.snapshot(Some(1)).unwrap();
    let head = s.snapshot(None).unwrap();
    assert_eq!(run(&old.program, "total", vec![]).unwrap(), 80);
    assert_eq!(run(&head.program, "total", vec![]).unwrap(), 100);
    assert_eq!(head.facts["free"].id, old.facts["free"].id);
    assert_ne!(head.facts["total"].id, old.facts["total"].id);
    assert_eq!(
        s.apply(&Patch::put(1, "fn other() -> bool {true}"))
            .unwrap()
            .committed,
        Some(3)
    );
}

#[test]
fn optimistic_assumptions_cover_new_old_transitive_and_explicit_reads() {
    let mut s = start(PROGRAM);
    s.apply(&Patch::put(1, "fn member()->i64 {30}")).unwrap();
    for source in [
        "fn member()->i64 {10}",
        "fn f()->i64 {total()}",
        "pub fn total()->i64 {0}",
        "fn f()->i64 {member()}",
    ] {
        assert_eq!(s.apply(&Patch::put(1, source)).unwrap_err().code, "E_STALE");
    }
    let mut read = Patch::put(1, "fn f()->i64 {0}");
    read.read.insert("member".into());
    assert_eq!(s.apply(&read).unwrap_err().code, "E_STALE");
    assert_eq!(s.import(1, PROGRAM).unwrap_err().code, "E_STALE");
    assert_eq!(s.history().unwrap().len(), 2);
}

#[test]
fn semantic_rename_preserves_identity_and_evidence() {
    let mut s = start(PROGRAM);
    let mut p = Patch::put(1, "");
    p.rename.insert("member".into(), "vip".into());
    let receipt = s.apply(&p).unwrap();
    assert_eq!(receipt.edited, ["member", "total", "vip"]);
    assert_eq!(receipt.affected, ["member", "vip"]);
    assert_eq!(receipt.reused_types, 6);
    assert!(receipt.laws["cap"].reused);
    let old = s.snapshot(Some(1)).unwrap();
    let head = s.snapshot(None).unwrap();
    assert_eq!(old.facts["member"].id, head.facts["vip"].id);
    assert_eq!(old.facts["total"].id, head.facts["total"].id);
    assert_eq!(
        head.callers("vip", true).into_iter().collect::<Vec<_>>(),
        ["cap", "total"]
    );
    assert_eq!(head.program, parse(&render(&head.program)).unwrap());
    p.base = 2;
    p.rename.clear();
    for target in ["fn", "seasonal", "a::b", "Err"] {
        p.rename.insert("vip".into(), target.into());
        assert_eq!(s.apply(&p).unwrap_err().code, "E_PATCH");
    }
    p.rename.clear();
    p.rename.insert("total".into(), "all".into());
    assert_eq!(s.apply(&p).unwrap_err().code, "E_POLICY");
}

#[test]
fn requirements_and_host_boundaries_are_separate_operations() {
    let mut s =
        start("pub fn f(x:i64)->i64 requires x>=0 ensures result>=0 {x} law zero(){ f(0)==0 }");
    for edit in [
        "pub fn f(x:i64)->i64 { x }",
        "law zero(){true}",
        "pub fn f(x:bool)->i64 {1}",
        "rust fn read()->i64 needs [IO] = crate::read;",
        "fn f(x:i64)->i64 requires x>=0 ensures result>=0 {x}",
    ] {
        assert_eq!(s.apply(&Patch::put(1, edit)).unwrap_err().code, "E_POLICY");
    }
    let mut req = Patch::put(1, "law zero(){f(0)==0 && f(1)==1}");
    req.mode = Mode::Requirements;
    assert_eq!(s.apply(&req).unwrap_err().code, "E_REASON");
    req.reason = "also check 1".into();
    let mut mixed = req.clone();
    mixed.put.push_str("pub fn f(x:i64)->i64 { 1 }");
    assert_eq!(s.apply(&mixed).unwrap_err().code, "E_POLICY");
    assert_eq!(s.apply(&req).unwrap().committed, Some(2));
    assert_eq!(s.history().unwrap()[0]["reason"], json!("also check 1"));
    let mut bound = Patch::put(2, "rust fn read()->i64 needs [IO] = crate::read;");
    bound.reason = "read from host".into();
    bound.mode = Mode::Boundary;
    assert_eq!(s.apply(&bound).unwrap().rust_imports, ["read"]);
    let mut removal = Patch::put(3, "");
    removal.remove.insert("zero".into());
    assert_eq!(s.apply(&removal).unwrap_err().code, "E_POLICY");
    assert_eq!(
        s.import(3, "fn other()->bool {true}").unwrap_err().code,
        "E_POLICY"
    );
    assert_eq!(s.snapshot(None).unwrap().revision, 3);
}

#[test]
fn atomic_type_migration_and_reverting_to_a_previous_id() {
    let orig = "fn f()->bool {true} pub fn g()->i64 { if f(){1}else{0} } law guard(){g()==1}";
    let mut s = start(orig);
    assert_eq!(
        s.apply(&Patch::put(1, "fn f()->i64 {1}")).unwrap_err().code,
        "E_TYPE"
    );
    let updated = "fn f()->i64 {1} pub fn g()->i64 { f() }";
    let r = s.apply(&Patch::put(1, updated)).unwrap();
    assert_eq!(r.typechecked, ["f", "g"]);
    assert!(!r.laws["guard"].reused);
    assert_eq!(s.apply(&Patch::put(2, updated)).unwrap().committed, None);
    let r = s.import(2, orig).unwrap();
    assert!(r.typechecked.is_empty());
    assert!(r.laws["guard"].reused);
    assert_eq!(s.snapshot(Some(3)).unwrap().program, parse(orig).unwrap());
}

#[test]
fn cached_checks_cannot_make_laws_callable_or_hide_capabilities() {
    let mut s = start("fn a()->bool {true} law b(){true} fn c()->bool {a()}");
    assert_eq!(
        s.apply(&Patch::put(1, "fn c()->bool {b()}"))
            .unwrap_err()
            .code,
        "E_LAW_CALL"
    );
    assert_eq!(
        s.apply(&Patch::put(1, "fn a()->bool needs [IO]{true}"))
            .unwrap_err()
            .code,
        "E_EFFECT"
    );
    assert_eq!(
        s.apply(&Patch::put(1, "fn a()->bool {c()}"))
            .unwrap_err()
            .code,
        "E_CYCLE"
    );
    assert_eq!(s.init(PROGRAM).unwrap_err().code, "E_EXISTS");
    assert_eq!(s.snapshot(None).unwrap().revision, 1);
}

#[test]
fn body_only_changes_keep_signature_and_clauses_and_cannot_insert_items() {
    let mut s =
        start("pub fn f(x:i64)->i64 requires x>=0 ensures result>=0 {x} law zero(){f(0)==0}");
    let mut p = Patch::put(1, "");
    p.bodies.insert("f".into(), "x + 1".into());
    let err = s.preview(&p).unwrap_err();
    assert_eq!(err.code, "E_LAW");
    assert_eq!(err.details.unwrap()["inputs"], json!({}));
    p.bodies
        .insert("f".into(), "x } fn extra()->i64 { 0".into());
    assert_eq!(s.apply(&p).unwrap_err().code, "E_PATCH");
    p.bodies.insert("f".into(), "let v = x; v".into());
    assert_eq!(s.apply(&p).unwrap().edited, ["f"]);
    let d = s.snapshot(None).unwrap().program.remove("f").unwrap();
    assert_eq!(d.requires.len(), 1);
    assert_eq!(d.ensures.len(), 1);
    let e = s.apply(&p).unwrap_err();
    assert_eq!(e.code, "E_STALE");
    assert_eq!(e.details.unwrap()["head"], 2);
}

#[test]
fn spec_helpers_are_independent_and_protected() {
    let mut s = start("fn f()->i64 {0} spec fn expected()->i64 {0} law price(){f()==expected()}");
    let update = "fn f()->i64 {1} spec fn expected()->i64 {1}";
    assert_eq!(
        s.apply(&Patch::put(1, update)).unwrap_err().code,
        "E_POLICY"
    );
    let mut p = Patch::put(1, "spec fn expected()->i64 {f()}");
    p.mode = Mode::Requirements;
    p.reason = "circular oracle".into();
    assert_eq!(s.apply(&p).unwrap_err().code, "E_SPEC");
    assert_eq!(
        s.apply(&Patch::put(1, "fn f()->i64 {1}")).unwrap_err().code,
        "E_LAW"
    );
    assert_eq!(s.snapshot(None).unwrap().revision, 1);
}

#[test]
fn preview_and_apply_enforce_the_same_source_limits() {
    let payload = "x".repeat(530_000);
    let mut s = start(&format!("fn a()->String {{\"{payload}\"}}"));
    let p = Patch::put(1, format!("fn b()->String {{\"{payload}\"}}"));
    let err = s.preview(&p).unwrap_err();
    assert_eq!(err.code, "E_PARSE");
    assert_eq!(err, s.apply(&p).unwrap_err());
    assert_eq!(s.snapshot(None).unwrap().revision, 1);
}

#[test]
fn stale_read_names_the_changed_transitive_definition() {
    let mut store = start(
        r#"
        fn leaf(x:f64)->f64 { x }
        fn middle(x:f64)->f64 { leaf(x) }
        chart trace(x:f64){ missing reject; line(x,middle(x)); }
        fn independent()->bool { false }
    "#,
    );
    let base = store.snapshot(None).unwrap();
    store
        .apply(&Patch::put(1, "fn independent()->bool {true}"))
        .unwrap();
    store
        .apply(&Patch::put(1, "fn leaf(x:f64)->f64 {x + 1.0}"))
        .unwrap();
    let head = store.snapshot(None).unwrap();

    let mut read = Patch::put(1, "fn another()->bool {true}");
    read.read.insert("trace".into());
    for err in [
        store.preview(&read).unwrap_err(),
        store.apply(&read).unwrap_err(),
    ] {
        assert_eq!(err.code, "E_STALE");
        assert_eq!(err.definition.as_deref(), Some("trace"));
        assert_eq!(
            err.details.unwrap()["witness"],
            json!({
                "kind":"definition_changed",
                "path":["trace","middle","leaf"],
                "before":base.facts["leaf"].id,
                "now":head.facts["leaf"].id,
            }),
        );
    }
    assert_eq!(store.snapshot(None).unwrap().revision, 3);
}
