use serde_json::json;
use viz_lang_compiler::{
    Body, Plot, Program,
    editor::{FieldEdit, edit, fields},
    parse, render, verify, visual_graph,
};

const CHART: &str = r#"chart size(x:f64, y:f64) {
    axes "Width", "Height";
    missing reject;
    scatter(x, y);
}"#;

fn plot(program: &Program) -> &Plot {
    let Body::Chart(plot) = &program["size"].body else {
        panic!("fixture must be a chart");
    };
    plot
}

#[test]
fn declared_units_roundtrip_and_preserve_unannotated_chart_serialization() {
    let plain = parse(CHART).unwrap();
    assert!(plot(&plain).units.is_none());
    assert_eq!(plot(&plain).axis_labels(), ["Width", "Height", ""]);
    assert!(json!(plot(&plain)).get("units").is_none());

    let with_units =
        parse(&CHART.replace("missing reject;", r#"units "cm", "m"; missing reject;"#)).unwrap();
    let checked = verify(&with_units).unwrap();
    assert_eq!(
        plot(&with_units).axis_labels(),
        ["Width (cm)", "Height (m)", ""]
    );
    assert_eq!(parse(&render(&with_units)).unwrap(), with_units);
    let graph = visual_graph(&with_units, &checked.facts, "size").unwrap();
    assert_eq!(
        graph.nodes["presentation/units"].metadata["units"],
        json!(["cm", "m", ""])
    );

    let spatial = parse(
        r#"chart size(x:f64,y:f64,z:f64) {
            missing reject; axes "X", "Y", "Z"; units "m", "m", "s";
            scatter3d(x,y,z);
        }"#,
    )
    .unwrap();
    verify(&spatial).unwrap();
    assert_eq!(plot(&spatial).axis_labels(), ["X (m)", "Y (m)", "Z (s)"]);
    assert_eq!(parse(&render(&spatial)).unwrap(), spatial);
}

#[test]
fn units_require_nonempty_tokens_and_matching_cartesian_axes() {
    for units in [r#"units "";"#, r#"units "cm", "  ";"#] {
        let source = CHART.replace("missing reject;", &format!("{units} missing reject;"));
        assert!(parse(&source).is_err(), "{source}");
    }

    for body in [
        r#"units "cm", "cm"; scatter(x,y);"#,
        r#"axes "x", "y"; units "cm"; scatter(x,y);"#,
        r#"axes "x", "y"; units "cm", "cm", "cm"; scatter(x,y);"#,
        r#"axes "x", "y"; units "cm", "cm"; histogram(x);"#,
        r#"axes "x", "y", "z"; units "cm", "cm"; scatter3d(x,y,x);"#,
    ] {
        let source = format!("chart size(x:f64,y:f64) {{ missing reject; {body} }}");
        let parsed = parse(&source).unwrap();
        assert_eq!(verify(&parsed).unwrap_err().code, "E_UNITS", "{source}");
    }
}

#[test]
fn hash_guarded_units_field_adds_and_clears_the_declaration_without_changing_projection() {
    let plain = parse(CHART).unwrap();
    let checked = verify(&plain).unwrap();
    let field = fields(&plain, &checked.facts, "size")
        .unwrap()
        .into_iter()
        .find(|field| field.id == "presentation/units")
        .unwrap();
    let mut change = FieldEdit {
        id: field.id,
        hash: field.hash,
        value: json!(r#""µm s⁻¹", "cycles, calibrated""#),
    };
    let edited = edit(&plain, &checked.facts, "size", &[change.clone()]).unwrap();
    let edited_checked = verify(&edited).unwrap();
    assert_eq!(
        plot(&edited).axis_labels(),
        ["Width (µm s⁻¹)", "Height (cycles, calibrated)", ""]
    );
    assert_eq!(plot(&edited).marks, plot(&plain).marks);
    assert_ne!(checked.facts["size"].id, edited_checked.facts["size"].id);
    assert!(edit(&edited, &edited_checked.facts, "size", &[change.clone()]).is_err());

    let field = fields(&edited, &edited_checked.facts, "size")
        .unwrap()
        .into_iter()
        .find(|field| field.id == change.id)
        .unwrap();
    change.hash = field.hash;
    change.value = json!("");
    assert_eq!(
        edit(&edited, &edited_checked.facts, "size", &[change]).unwrap(),
        plain,
    );
}
