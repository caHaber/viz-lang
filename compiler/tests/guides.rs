use serde_json::{Value, json};
use viz_lang_compiler::{
    Body, GuideAxis, GuideNumber, Interaction, Program, decode_table, editor, parse, render,
    verify, visual_graph,
};

const GUIDES: &str = r#"
    rule "Target" at y(-0.0);
    region "Survey" at x(-3.0, +9.0);
"#;

fn chart(clauses: &str) -> String {
    format!(
        "chart trace(t:f64,y:f64) {{
            missing gap; axes \"Elapsed\", \"Value\"; units \"s\", \"m\";
            {clauses}
            line(t,y);
        }}"
    )
}

fn interaction(program: &Program) -> &Interaction {
    let Body::Chart(plot) = &program["trace"].body else {
        unreachable!();
    };
    plot.interaction.as_ref().unwrap()
}

#[test]
fn signed_coordinates_round_trip_and_guide_only_does_not_force_selection() {
    let source = chart(GUIDES);
    let program = parse(&source).unwrap();
    let checked = verify(&program).unwrap();
    let guides = &interaction(&program).guides;
    assert!(!interaction(&program).select);
    assert_eq!(guides[0].axis, GuideAxis::Y);
    assert_eq!(guides[0].start.get().to_bits(), (-0.0_f64).to_bits());
    assert_eq!(guides[0].end, None);
    assert_eq!(guides[1].axis, GuideAxis::X);
    assert_eq!(guides[1].end.unwrap().get(), 9.0);
    let canonical = render(&program);
    assert!(canonical.contains(r#"rule "Target" at y(-0.0);"#));
    assert!(canonical.contains(r#"region "Survey" at x(-3.0, 9.0);"#));
    assert_eq!(parse(&canonical).unwrap(), program);
    let exact = serde_json::to_string(&program).unwrap();
    assert!(exact.contains(r#""start":-0.0"#));
    let restored: Program = serde_json::from_str(&exact).unwrap();
    assert_eq!(restored, program);
    assert_eq!(
        verify(&restored).unwrap().facts["trace"].id,
        checked.facts["trace"].id
    );
    let graph = visual_graph(&program, &checked.facts, "trace").unwrap();
    assert!(!graph.nodes.contains_key("interaction/selection"));
    assert_eq!(
        graph.nodes["interaction/guide/0"].metadata,
        json!({"label":"Target","axis":"y","start":-0.0})
    );
    assert_eq!(
        graph.nodes["interaction/guide/1"].metadata,
        json!({"label":"Survey","axis":"x","start":-3.0,"end":9.0})
    );
    let groups = graph.dependency_groups.unwrap();
    assert!(
        groups
            .presentation
            .nodes
            .contains(&"interaction/guide/0".into())
    );
    assert!(!groups.data.nodes.contains(&"interaction/guide/0".into()));
    assert!(!groups.layout.nodes.contains(&"interaction/guide/0".into()));

    for invalid in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(GuideNumber::new(invalid).is_err());
    }
    assert_ne!(
        GuideNumber::new(-0.0).unwrap(),
        GuideNumber::new(0.0).unwrap()
    );
    assert!(serde_json::from_str::<GuideNumber>("\"0.0\"").is_err());
    assert!(serde_json::from_str::<GuideNumber>("1e999").is_err());
}

#[test]
fn only_finite_literal_bounds_with_unique_guides_and_reference_marks_are_accepted() {
    for malformed in [
        r#"rule "Invalid" at z(1.0);"#,
        r#"rule "Invalid" at x(t);"#,
        r#"rule "Invalid" at x(1.0 + 2.0);"#,
        r#"rule "Invalid" at x(1e999);"#,
        r#"rule "Invalid" at x(- -0.0);"#,
        r#"rule "Invalid" at x(+ -0.5);"#,
        r#"region "Invalid" at y(0, --2);"#,
        r#"rule "Invalid" at x(1.0, 2.0);"#,
        r#"region "Invalid" at x(1.0);"#,
        r#"region "Invalid" at x(1.0, 2.0, 3.0);"#,
    ] {
        assert!(parse(&chart(malformed)).is_err(), "{malformed}");
    }
    for invalid in [
        r#"rule "" at x(1.0);"#.to_owned(),
        r#"rule "  " at x(1.0);"#.to_owned(),
        r#"rule "Line
Break" at x(1.0);"#
            .to_owned(),
        format!("rule {:?} at x(1.0);", "é".repeat(97)),
        r#"region "Reversed" at x(2.0, 1.0);"#.to_owned(),
        r#"region "Zero span" at x(-0.0, 0.0);"#.to_owned(),
        r#"rule "Same" at x(1.0); rule "Same" at y(1.0);"#.to_owned(),
        r#"rule "Equiv" at x(-0.0); rule "Other" at x(0.0);"#.to_owned(),
        (0..5)
            .map(|i| format!("rule \"Guide {i}\" at x({i});"))
            .collect::<Vec<_>>()
            .join(" "),
    ] {
        assert_eq!(
            verify(&parse(&chart(&invalid)).unwrap()).unwrap_err().code,
            "E_INTERACTION"
        );
    }
    let guided = chart(GUIDES);
    for rejected in [
        guided.replace("line(t,y)", "area(t,y)"),
        guided.replace("line(t,y)", "sample minmax(4); line(t,y)"),
        guided.replace("missing gap;", "missing drop;"),
        guided.replace("missing gap;", "missing gap; compute gpu;"),
    ] {
        let program = parse(&rejected).unwrap();
        assert_eq!(
            verify(&program).unwrap_err().code,
            "E_INTERACTION",
            "{rejected}"
        );
    }

    let valid = parse(&guided).unwrap();
    let Body::Chart(plot) = &valid["trace"].body else {
        unreachable!()
    };
    let mut bad_plot = serde_json::to_value(plot).unwrap();
    bad_plot["interaction"]["guides"][1]["end"] = json!(-4.0);
    let mut ast = valid;
    let Body::Chart(plot) = &mut ast.get_mut("trace").unwrap().body else {
        unreachable!()
    };
    *plot = serde_json::from_value(bad_plot.clone()).unwrap();
    assert_eq!(verify(&ast).unwrap_err().code, "E_INTERACTION");
    assert_eq!(
        decode_table(&ast["trace"], &[]).unwrap_err().code,
        "E_INTERACTION"
    );
    // Invalid JSON coordinate types are refused before chart checking.
    bad_plot["interaction"]["guides"][0]["start"] = Value::Null;
    assert!(serde_json::from_value::<viz_lang_compiler::Plot>(bad_plot).is_err());
}

#[test]
fn typed_guide_edits_are_guarded_and_change_only_presentation() {
    let base = parse(&chart(&format!(
        "interact select; animate timeline by t every 1000 ms; animate selection 80 ms linear; {GUIDES}"
    ))).unwrap();
    let facts = verify(&base).unwrap().facts;
    let before = visual_graph(&base, &facts, "trace").unwrap();
    let fields = editor::fields(&base, &facts, "trace").unwrap();
    let prepare = |id: &str, value| {
        let field = fields.iter().find(|field| field.id == id).unwrap();
        editor::FieldEdit {
            id: field.id.clone(),
            hash: field.hash.clone(),
            value,
        }
    };
    let label = prepare("interaction/guide/0/label", json!("Baseline"));
    let zero = prepare("interaction/guide/0/start", json!(0.0));
    let end = prepare("interaction/guide/1/end", json!(12.0));
    assert!(
        fields
            .iter()
            .all(|field| field.id != "interaction/guide/0/end")
    );
    let changed =
        editor::edit(&base, &facts, "trace", &[label.clone(), zero.clone(), end]).unwrap();
    let amended = verify(&changed).unwrap();
    let after = visual_graph(&changed, &amended.facts, "trace").unwrap();
    let prior_groups = before.dependency_groups.unwrap();
    let changed_groups = after.dependency_groups.unwrap();
    assert_eq!(prior_groups.data, changed_groups.data);
    assert_eq!(prior_groups.layout, changed_groups.layout);
    assert_ne!(
        prior_groups.presentation.key,
        changed_groups.presentation.key
    );
    assert_eq!(
        before.nodes["interaction/timeline"].hash,
        after.nodes["interaction/timeline"].hash
    );
    assert_eq!(
        before.nodes["interaction/animation"].hash,
        after.nodes["interaction/animation"].hash
    );
    assert_eq!(interaction(&changed).guides[0].start.get().to_bits(), 0);
    assert_ne!(facts["trace"].id, amended.facts["trace"].id);
    assert_eq!(
        editor::edit(&changed, &amended.facts, "trace", &[zero])
            .unwrap_err()
            .code,
        "E_EDIT"
    );
    let bad_end = prepare("interaction/guide/1/end", json!(-4.0));
    assert_eq!(
        editor::edit(&base, &facts, "trace", &[bad_end])
            .unwrap_err()
            .code,
        "E_INTERACTION"
    );
    let mixed = prepare("interaction/declaration", json!("interact select;"));
    assert_eq!(
        editor::edit(&base, &facts, "trace", &[mixed, label])
            .unwrap_err()
            .code,
        "E_EDIT"
    );

    let plain = parse(&chart("interact select;")).unwrap();
    let encoded = serde_json::to_value(interaction(&plain)).unwrap();
    assert!(encoded.get("guides").is_none());
    assert_eq!(parse(&render(&plain)).unwrap(), plain);
}

// Defect: the timeline node hash must change with the position of its time
// column, which the node reports as its input index.
#[test]
fn moving_the_time_column_changes_the_timeline_node_hash() {
    let node = |params: &str| {
        let program = parse(&format!(
            "chart trace({params}) {{
                missing gap; axes \"Elapsed\", \"Value\"; units \"s\", \"m\";
                interact select; animate timeline by t every 1000 ms;
                line(t,y);
            }}"
        ))
        .unwrap();
        let facts = verify(&program).unwrap().facts;
        visual_graph(&program, &facts, "trace").unwrap().nodes["interaction/timeline"].clone()
    };
    let (first, second) = (node("t:f64,y:f64"), node("y:f64,t:f64"));
    assert_eq!(first.metadata["input_index"], 0);
    assert_eq!(second.metadata["input_index"], 1);
    assert_ne!(first.hash, second.hash);
}
