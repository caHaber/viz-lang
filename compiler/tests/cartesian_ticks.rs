use serde_json::json;
use viz_lang_compiler::{parse, run, stdlib, verify, visual_graph};

#[test]
fn bundled_tick_dependency_is_resolved_outside_project_bindings() {
    let bundled = stdlib::cartesian_tick_fact().unwrap();
    let program = parse(
        r#"
fn cartesian_tick_step(rough: f64, decade: f64, whole: bool) -> f64 { 17.0 }
chart trace(x: f64, y: f64) { missing reject; sample minmax(10); line(x,y); }
"#,
    )
    .unwrap();
    let report = verify(&program).unwrap();
    let graph = visual_graph(&program, &report.facts, "trace").unwrap();
    let node = &graph.nodes["backend/layout_ticks"];
    assert_eq!(node.metadata["symbol"], "std::stats::cartesian_tick_step");
    assert_eq!(node.metadata["definition_id"], bundled.id);
    assert_ne!(bundled.id, report.facts["cartesian_tick_step"].id);
    assert!(!report.facts["trace"].calls.contains("cartesian_tick_step"));
    assert!(node.dependencies.iter().any(|id| id.ends_with("/geometry")));
}

#[test]
fn removing_or_renaming_a_bound_layout_symbol_fails_linking() {
    let bridge = r#"use std::stats::cartesian_tick_step;
fn ref_tick(rough: f64, decade: f64, whole: bool) -> f64 {
    cartesian_tick_step(rough, decade, whole)
}"#;
    assert!(viz_lang_compiler::compile(bridge).is_ok());
    let unavailable = bridge.replace("cartesian_tick_step", "renamed_tick_step");
    let error = viz_lang_compiler::compile(&unavailable).unwrap_err();
    assert_eq!(error.code, "E_PARSE");
    assert!(error.message.contains("renamed_tick_step"));
    assert_eq!(
        stdlib::linked("stats", "renamed_tick_step")
            .unwrap_err()
            .code,
        "E_IMPORT"
    );
    let missing_import = bridge.lines().skip(1).collect::<Vec<_>>().join("\n");
    assert_eq!(
        viz_lang_compiler::compile(&missing_import)
            .unwrap_err()
            .code,
        "E_UNKNOWN"
    );
}

#[test]
fn changing_the_bundled_candidate_operation_changes_the_layout_id() {
    let mut program = stdlib::linked("stats", stdlib::CARTESIAN_TICK_SYMBOL).unwrap();
    let replacement =
        parse("fn cartesian_tick_multiple(decade: f64, multiplier: f64) -> f64 { decade }")
            .unwrap();
    program.extend(replacement);
    let facts = verify(&program).unwrap().facts;
    assert_ne!(
        facts[stdlib::CARTESIAN_TICK_SYMBOL].id,
        stdlib::cartesian_tick_fact().unwrap().id
    );
}

#[test]
fn checked_scalar_preserves_legacy_steps_at_extreme_and_decimal_boundaries() {
    let program = stdlib::linked("stats", stdlib::CARTESIAN_TICK_SYMBOL).unwrap();
    for (rough, base, whole, expected) in [
        (2.5, 1.0, false, 2.5),
        (f64::from_bits(2.5f64.to_bits() + 1), 1.0, false, 5.0),
        (0.04, 0.01, true, 1.0),
        (1.5e308, 1e308, false, 0.0),
        (1.5e308, 1e308, true, 0.0),
        (f64::from_bits(1), 0.0, false, f64::from_bits(1)),
        (0.0, 0.0, false, 0.0),
    ] {
        let actual = run(
            &program,
            stdlib::CARTESIAN_TICK_SYMBOL,
            vec![json!(rough), json!(base), json!(whole)],
        )
        .unwrap();
        assert_eq!(actual.as_f64(), Some(expected), "{rough} {base} {whole}");
    }
}
