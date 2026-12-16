use viz_lang_compiler::*;

fn check(source: &str, previous: Option<&Checkpoint>) -> Checkpoint {
    let p = parse(source).unwrap();
    let fresh = verify(&p).unwrap();
    let checked = Checkpoint::check(p, &(), previous).unwrap();
    let report = &checked.resolution().report;
    assert_eq!(report.facts, fresh.facts);
    assert_eq!(report.portability, fresh.portability);
    checked
}

#[test]
fn edits_keep_only_exactly_resolved_definitions() {
    let original = "fn offset(x:f64)->f64{x+1.0} fn scale(x:f64)->f64{offset(x)*2.0} fn other()->bool {true} chart points(x:f64){missing reject;scatter(x,scale(x));}";
    let first = check(original, None);
    let unchanged = check(original, Some(&first));
    assert_eq!(unchanged.resolution().report.reused.len(), 4);
    let modified = check(&original.replace("x+1.0", "x+2.0"), Some(&unchanged));
    assert_eq!(modified.resolution().report.reused, ["other"]);
    assert_ne!(
        modified.resolution().report.facts["points"].id,
        first.resolution().report.facts["points"].id
    );
    let renamed = check(&original.replace("offset", "add_one"), Some(&first));
    assert_eq!(
        renamed.resolution().report.facts["points"],
        first.resolution().report.facts["points"]
    );
    for (text, code) in [
        (original.replace("x+1.0", "scale(x)"), "E_CYCLE"),
        (
            original.replace("fn offset(x:f64)->f64{x+1.0}", ""),
            "E_UNKNOWN",
        ),
    ] {
        let result = Checkpoint::check(parse(&text).unwrap(), &(), Some(&first));
        assert_eq!(result.err().unwrap().code, code);
    }
    let bad = original.replace("offset(x:f64)->f64{x+1.0}", "offset(x:f64)->bool{x>1.0}");
    assert!(Checkpoint::check(parse(&bad).unwrap(), &(), Some(&first)).is_err());
}

#[test]
fn changing_linked_helpers_invalidates_the_closure() {
    let first = check("use std::charts::braid;", None);
    let mut p = first.resolution().program.clone();
    p.get_mut("linked_selected").unwrap().body = Body::Fn(Expr::Bool(false));
    let next = check(&render(&p), Some(&first));
    assert!(
        next.resolution()
            .report
            .checked
            .contains(&"braid".to_owned())
    );
    assert!(
        next.resolution()
            .report
            .reused
            .contains(&"linked_bin".to_owned())
    );
    assert_ne!(
        first.resolution().report.portability["gpu:braid"],
        next.resolution().report.portability["gpu:braid"]
    );
}
