use serde_json::json;
use viz_lang_compiler::editor::{FieldEdit, edit, fields};
use viz_lang_compiler::{parse, verify};

fn chart() -> (
    viz_lang_compiler::Program,
    std::collections::BTreeMap<String, viz_lang_compiler::Fact>,
) {
    let p=parse(r#"pub chart demo(x:f64,y:f64,active:bool) { missing reject; line(x,y) as "Series" when active; }"#).unwrap();
    let report = verify(&p).unwrap();
    (p, report.facts)
}
fn patch(id: &str, hash: &str, value: serde_json::Value) -> FieldEdit {
    FieldEdit {
        id: id.into(),
        hash: hash.into(),
        value,
    }
}

#[test]
fn exposes_chart_controls_and_edits_typed_ast() {
    let (p, facts) = chart();
    let fs = fields(&p, &facts, "demo").unwrap();
    assert!(fs.iter().any(|f| f.id == "presentation/title"));
    assert!(fs.iter().any(|f| f.id == "marks/0/y"));
    let title = fs.iter().find(|f| f.id == "presentation/title").unwrap();
    let y = fs.iter().find(|f| f.id == "marks/0/y").unwrap();
    let changed = edit(
        &p,
        &facts,
        "demo",
        &[
            patch(&title.id, &title.hash, json!("Updated")),
            patch(&y.id, &y.hash, json!("y + 1.0")),
        ],
    )
    .unwrap();
    let expected=parse(r#"pub chart demo(x:f64,y:f64,active:bool) { missing reject; line(x,y + 1.0) as "Series" when active; }"#).unwrap();
    if let (viz_lang_compiler::Body::Chart(actual), viz_lang_compiler::Body::Chart(expected)) =
        (&changed["demo"].body, &expected["demo"].body)
    {
        assert_eq!(actual.marks, expected.marks);
        assert_eq!(actual.title, "Updated");
    }
    let noop = edit(
        &p,
        &facts,
        "demo",
        &[patch(&title.id, &title.hash, title.value.clone())],
    )
    .unwrap();
    assert_eq!(noop, p);
}

#[test]
fn rejects_stale_duplicate_and_invalid_edits() {
    let (p, facts) = chart();
    let fs = fields(&p, &facts, "demo").unwrap();
    let f = fs.iter().find(|f| f.id == "presentation/title").unwrap();
    assert!(edit(&p, &facts, "demo", &[patch(&f.id, "stale", json!("x"))]).is_err());
    assert!(
        edit(
            &p,
            &facts,
            "demo",
            &[
                patch(&f.id, &f.hash, json!("x")),
                patch(&f.id, &f.hash, json!("y"))
            ]
        )
        .is_err()
    );
    let kind = fs.iter().find(|f| f.id == "presentation/kind").unwrap();
    assert!(
        edit(
            &p,
            &facts,
            "demo",
            &[patch(&kind.id, &kind.hash, json!("unlisted"))]
        )
        .is_err()
    );
}
