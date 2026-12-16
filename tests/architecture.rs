use viz_lang::{
    Snapshot,
    architecture::{ArchitecturePolicy, Violation, audit},
};
use viz_lang_compiler::{CHECKER, parse, verify};

const SOURCE: &str = r#"
    fn core_amount(x:i64) -> i64 { x + 1 }
    pub fn api_amount(x:i64) -> i64 { core_amount(x) }
"#;

const POLICY: &str = r#"{
    "groups": {
        "api": {"definitions": ["api_amount"]},
        "core": {"prefixes": ["core_"]}
    },
    "allow": {"api": ["core"]},
    "signatures": {"api_amount": "(i64) -> i64"},
    "placement": {"api_amount": "api", "core_amount": "core"},
    "duplicates": "forbid"
}"#;

fn snapshot(source: &str) -> Snapshot {
    let program = parse(source).unwrap();
    let checked = verify(&program).unwrap();
    Snapshot {
        revision: 7,
        checker: CHECKER.clone(),
        program,
        facts: checked.facts,
        ..Snapshot::default()
    }
}

fn policy() -> ArchitecturePolicy {
    serde_json::from_str(POLICY).unwrap()
}

#[test]
fn audits_a_layered_snapshot_deterministically() {
    let snapshot = snapshot(SOURCE);
    let policy = policy();
    let report = audit(&snapshot, &policy).unwrap();
    assert!(report.passed);
    assert!(report.violations.is_empty());
    assert_eq!(report.checked_definitions, 2);
    assert_eq!(report.checked_edges, 1);
    assert_eq!(report.classification["api_amount"], "api");
    assert_eq!(report.classification["core_amount"], "core");
    let reencoded = serde_json::to_string(&policy).unwrap();
    let canonical = serde_json::from_str(&reencoded).unwrap();
    assert_eq!(
        serde_json::to_value(report).unwrap(),
        serde_json::to_value(audit(&snapshot, &canonical).unwrap()).unwrap()
    );
    let changed = SOURCE
        .replace("x:i64", "x:f64")
        .replace("-> i64", "-> f64")
        .replace("x + 1", "x + 1.0");
    let changed = self::snapshot(&changed);
    let report = audit(&changed, &policy).unwrap();
    assert!(matches!(
        report.violations.as_slice(),
        [Violation::Signature { actual: Some(actual), public: true, .. }]
            if actual == "(f64) -> f64"
    ));
}

#[test]
fn reports_published_signature_placement_reverse_dependencies_and_duplicates() {
    let source = SOURCE.replace("pub fn api_amount", "fn api_amount")
        + "fn core_reverse(x:i64) -> i64 { api_amount(x) }"
        + "fn core_duplicate(x:i64) -> i64 { x + 1 }";
    let mut policy = policy();
    policy.placement.insert("core_reverse".into(), "api".into());
    policy
        .signatures
        .insert("missing".into(), "() -> bool".into());

    let report = audit(&snapshot(&source), &policy).unwrap();
    assert!(!report.passed);
    assert_eq!(report.violations.len(), 5);
    assert!(report.violations.iter().any(|finding| matches!(
        finding,
        Violation::ForbiddenDependency { caller, callee, from_group, to_group }
            if caller == "core_reverse" && callee == "api_amount" && from_group == "core" && to_group == "api"
    )));
    assert!(report.violations.iter().any(|finding| matches!(
        finding,
        Violation::Signature { definition, expected, actual: Some(actual), public: false }
            if definition == "api_amount" && expected == actual
    )));
    assert!(report.violations.iter().any(|finding| matches!(
        finding,
        Violation::Signature { definition, actual: None, .. } if definition == "missing"
    )));
    assert!(report.violations.iter().any(|finding| matches!(
        finding,
        Violation::Placement { definition, expected, actual: Some(actual) }
            if definition == "core_reverse" && expected == "api" && actual == "core"
    )));
    assert!(report.violations.iter().any(|finding| matches!(
        finding,
        Violation::DuplicateDefinition { definitions, .. }
            if definitions == &["core_amount", "core_duplicate"]
    )));
}

#[test]
fn overlapping_or_unassigned_symbols_cannot_pass_the_group_audit() {
    let snapshot = snapshot(&format!("{SOURCE} fn unassigned() -> bool {{ true }}"));
    let policy = serde_json::from_str(
        r#"{"groups":{"api":{"definitions":["api_amount"]},
            "core":{"prefixes":["core_"]},"also_core":{"definitions":["core_amount"]}}}"#,
    )
    .unwrap();
    let report = audit(&snapshot, &policy).unwrap();
    assert_eq!(
        report.violations,
        [
            Violation::AmbiguousGroup {
                definition: "core_amount".into(),
                groups: vec!["also_core".into(), "core".into()],
            },
            Violation::Unassigned {
                definition: "unassigned".into()
            },
        ]
    );
    assert!(!report.passed);
}

#[test]
fn rejects_unknown_groups_empty_selectors_oversized_policies_and_stale_facts() {
    let mut snapshot = snapshot(SOURCE);
    for invalid in [
        r#"{"version":2,"duplicates":"forbid"}"#,
        r#"{"groups":{"api":{"prefixes":[""]}}}"#,
        r#"{"allow":{"api":["missing"]}}"#,
        r#"{"placement":{"api_amount":"api"}}"#,
    ] {
        let policy = serde_json::from_str(invalid).unwrap();
        assert_eq!(
            audit(&snapshot, &policy).unwrap_err().code,
            "E_ARCH_POLICY",
            "{invalid}"
        );
    }
    let mut oversized = policy();
    oversized
        .signatures
        .extend((0..4096).map(|i| (format!("api_{i}"), "() -> i64".into())));
    assert_eq!(
        audit(&snapshot, &oversized).unwrap_err().code,
        "E_ARCH_POLICY"
    );
    assert!(serde_json::from_str::<ArchitecturePolicy>(r#"{"silent":true}"#).is_err());
    let mut dangling = self::snapshot(SOURCE);
    dangling
        .facts
        .get_mut("api_amount")
        .unwrap()
        .calls
        .insert("absent".into());
    assert_eq!(
        audit(&dangling, &policy()).unwrap_err().code,
        "E_ARCH_SNAPSHOT"
    );
    snapshot.checker = "older-checker".into();
    assert_eq!(
        audit(&snapshot, &policy()).unwrap_err().code,
        "E_ARCH_SNAPSHOT"
    );
}

#[test]
fn requirements_bind_the_whole_snapshot_and_cannot_be_weakened_by_an_edit() {
    use viz_lang::{Mode, Patch, Store, architecture::ArchitectureChange};
    let mut store = Store::open(":memory:").unwrap();
    store.init(SOURCE).unwrap();
    let mut pin = Patch::put(1, "");
    pin.architecture = Some(ArchitectureChange::Set(policy()));
    assert_eq!(store.apply(&pin).unwrap_err().code, "E_POLICY");
    pin.mode = Mode::Requirements;
    assert_eq!(store.preview(&pin).unwrap_err().code, "E_REASON");
    pin.reason = "Protect the public entry point and the dependency direction".into();
    let preview = store.preview(&pin).unwrap();
    assert_eq!(preview.committed, None);
    assert_eq!(preview.architecture_before, None);
    assert_eq!(preview.architecture_after, Some(policy().id()));
    assert!(store.snapshot(None).unwrap().architecture.is_none());
    assert_eq!(store.apply(&pin).unwrap().committed, Some(2));
    assert_eq!(store.snapshot(None).unwrap().architecture, Some(policy()));
    pin.base = 2;
    assert_eq!(store.apply(&pin).unwrap().committed, None);

    let valid = "fn core_amount(x:i64) -> i64 { x + 2 }";
    assert_eq!(
        store.apply(&Patch::put(1, valid)).unwrap_err().code,
        "E_STALE"
    );
    for source in [
        "fn core_copy(x:i64) -> i64 { x + 1 }",
        "fn other(x:i64) -> i64 { x * 4 }",
        "fn core_back(x:i64) -> i64 { api_amount(x) }",
    ] {
        let p = Patch::put(2, source);
        assert_eq!(store.preview(&p).unwrap_err().code, "E_ARCHITECTURE");
        assert_eq!(store.proposal(&p).unwrap_err().code, "E_ARCHITECTURE");
        assert_eq!(store.apply(&p).unwrap_err().code, "E_ARCHITECTURE");
        assert_eq!(store.snapshot(None).unwrap().revision, 2);
    }
    let edit = Patch::put(2, valid);
    assert_eq!(store.apply(&edit).unwrap().committed, Some(3));
    assert_eq!(store.snapshot(None).unwrap().architecture, Some(policy()));
    assert_eq!(
        store
            .import(3, &format!("{SOURCE} fn other()->i64{{0}}"))
            .unwrap_err()
            .code,
        "E_ARCHITECTURE"
    );
    let mut remove = pin;
    remove.architecture = Some(ArchitectureChange::Remove);
    remove.reason = "Permit an additional implementation group in a separate follow-up".into();
    assert_eq!(store.apply(&remove).unwrap_err().code, "E_STALE");
    remove.base = 3;
    let receipt = store.apply(&remove).unwrap();
    assert_eq!(receipt.architecture_before, Some(policy().id()));
    assert_eq!(receipt.architecture_after, None);
    assert_eq!(receipt.committed, Some(4));
    assert_eq!(
        store.snapshot(Some(2)).unwrap().architecture,
        Some(policy())
    );
    assert!(store.snapshot(None).unwrap().architecture.is_none());
    assert_eq!(
        store
            .apply(&Patch::put(4, "fn other()->i64{0}"))
            .unwrap()
            .committed,
        Some(5)
    );
}

#[test]
fn replay_detects_a_missing_policy_on_otherwise_identical_definitions() {
    let mut snapshot = snapshot(SOURCE);
    snapshot.architecture = Some(policy());
    let manifest = viz_lang::replay::manifest(&snapshot).unwrap();
    assert_eq!(manifest.evidence.architecture, Some(policy().id()));
    snapshot.architecture = None;
    let error = viz_lang::replay::replay(&snapshot, &manifest).unwrap_err();
    assert_eq!(error.code, "E_REPLAY_STALE");
}
