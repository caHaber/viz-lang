use std::collections::BTreeSet;
use viz_lang_compiler::{Evidence, Program, Report, parse, verify, verify_with};

#[derive(Default)]
struct Keys(BTreeSet<String>);
impl Evidence for Keys {
    fn contains(&self, key: &str) -> viz_lang_compiler::VizResult<bool> {
        Ok(self.0.contains(key))
    }
}

fn portability(source: &str, cache: &Keys) -> Report {
    let program: Program = parse(source).unwrap();
    verify_with(&program, cache).unwrap()
}

const BASE: &str = r#"
kernel transform(x:f64)->f64 { x + 1.0 }
chart view(x:f64) { missing reject; line(transform(x), x); }
fn unrelated()->i64 { 7 }
"#;

#[test]
fn portability_cache_hits_and_tracks_definition_dependencies() {
    let cold = portability(BASE, &Keys::default());
    assert!(cold.portability.contains_key("wasm:exports"));
    assert!(cold.portability.contains_key("gpu:transform"));

    let warmed = Keys(cold.portability.values().cloned().collect());
    let hit = portability(BASE, &warmed);
    assert_eq!(hit.portability, cold.portability);

    // A definition outside the kernel/chart dependency closure leaves both
    // portability keys stable.
    let unrelated = portability(&BASE.replace("{ 7 }", "{ 8 }"), &warmed);
    assert_eq!(unrelated.portability, cold.portability);

    // Editing a kernel used by a chart changes its semantic identity, the
    // per-kernel WGSL check key, and the combined scalar Wasm export key.
    let changed = portability(&BASE.replace("x + 1.0", "x + 2.0"), &warmed);
    assert_ne!(
        changed.portability["gpu:transform"],
        cold.portability["gpu:transform"]
    );
    assert_ne!(
        changed.portability["wasm:exports"],
        cold.portability["wasm:exports"]
    );
    assert_ne!(changed.facts["view"].id, cold.facts["view"].id);
}

#[test]
fn stale_portability_evidence_does_not_accept_invalid_edits() {
    let valid: Program = parse(BASE).unwrap();
    let report = verify(&valid).unwrap();
    let stale = Keys(report.portability.values().cloned().collect());

    // This edit changes the kernel's return type. Old evidence is tied to the
    // previous definition id and cannot bypass checking the changed input.
    let invalid: Program = parse(&BASE.replace("x + 1.0", "x == 1.0")).unwrap();
    assert!(verify_with(&invalid, &stale).is_err());
}
