use serde_json::{Value, json};
use viz_lang_compiler::{
    Body, GuideAxis, Interaction, Program, decode_table, editor, parse, render, verify,
    visual_graph,
};

const REGIONS: &str = r#"
    region "Interval" at x(20.0, 60.0);
    region "Survey" at x(90.0, 100.0);
    region "Vertical" at y(-2.0, 2.0);
    rule "Rule" at x(7.0);
"#;
const BRUSH: &str = r#"interact brush "Interval" step 1.0;"#;

fn chart(clauses: &str) -> String {
    format!(
        "chart trace(minute:f64,level:f64) {{
            axes \"Time\", \"Water level\"; units \"min\", \"m\";
            missing gap;
            {clauses}
            line(minute,level);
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
fn brush_is_checked_and_round_trips_without_requiring_selection_or_a_clock() {
    let source = chart(&format!("{BRUSH} {REGIONS}"));
    let program = parse(&source).unwrap();
    let checked = verify(&program).unwrap();
    let spec = interaction(&program);
    let brush = spec.brush.as_ref().unwrap();
    assert_eq!(brush.label, "Interval");
    assert_eq!(brush.step.get(), 1.0);
    assert!(!spec.select);
    assert!(spec.timeline.is_none());
    assert_eq!(spec.brush_region(), Some(&spec.guides[0]));
    assert_eq!(spec.brush_region().unwrap().axis, GuideAxis::X);

    let canonical = render(&program);
    assert!(canonical.contains(BRUSH));
    assert_eq!(parse(&canonical).unwrap(), program);
    let packet = serde_json::to_value(&program).unwrap();
    let restored: Program = serde_json::from_value(packet).unwrap();
    assert_eq!(restored, program);
    assert_eq!(
        checked.facts["trace"].id,
        verify(&restored).unwrap().facts["trace"].id
    );
    assert_eq!(
        serde_json::to_value(spec).unwrap()["brush"],
        json!({"label":"Interval","step":1.0})
    );

    let graph = visual_graph(&program, &checked.facts, "trace").unwrap();
    let node = &graph.nodes["interaction/brush"];
    assert_eq!(node.kind, "brush");
    assert_eq!(node.input_nodes, ["interaction/guide/0"]);
    assert_eq!(
        node.metadata,
        json!({
            "guide":"interaction/guide/0","label":"Interval","step":1.0,"start":20.0,"end":60.0
        })
    );
    assert!(!graph.nodes.contains_key("interaction/selection"));
    assert!(!graph.nodes.contains_key("interaction/timeline"));

    let without_brush = parse(&chart(REGIONS)).unwrap();
    let old_facts = verify(&without_brush).unwrap().facts;
    let old_graph = visual_graph(&without_brush, &old_facts, "trace").unwrap();
    assert!(
        serde_json::to_value(interaction(&without_brush))
            .unwrap()
            .get("brush")
            .is_none()
    );
    assert!(!old_graph.nodes.contains_key("interaction/brush"));
    assert_only_presentation_changed(
        serde_json::to_value(old_graph.dependency_groups).unwrap(),
        serde_json::to_value(graph.dependency_groups).unwrap(),
    );

    for kind in ["line", "scatter"] {
        let source = chart(&format!(
            "interact select; animate timeline by minute every 700 ms; {REGIONS} {BRUSH}"
        ))
        .replace("line(minute,level)", &format!("{kind}(minute,level)"));
        let combined = parse(&source).unwrap();
        verify(&combined).unwrap();
        assert!(interaction(&combined).select && interaction(&combined).timeline.is_some());
        assert_eq!(
            interaction(&combined).brush_region().unwrap().label,
            "Interval"
        );
    }
}

fn assert_only_presentation_changed(before: Value, after: Value) {
    for (name, old) in before.as_object().unwrap() {
        assert_eq!(
            old["key"] != after[name]["key"],
            name == "presentation",
            "{name}"
        );
    }
}

#[test]
fn invalid_brushes_fail_syntax_or_semantic_validation_including_typed_packets() {
    for malformed in [
        r#"interact brush "Interval";"#,
        r#"interact brush Interval step 1.0;"#,
        r#"interact brush "Interval" by 1.0;"#,
        r#"interact brush "Interval" step minute;"#,
        r#"interact brush "Interval" step (1.0 + 1.0);"#,
        r#"interact brush "Interval" step 1e999;"#,
        r#"interact brush "Interval" step --1.0;"#,
        r#"interact brush "Interval" step 0x1;"#,
        r#"interact brush "Interval"x step 1.0;"#,
    ] {
        assert!(
            parse(&chart(&format!("{REGIONS} {malformed}"))).is_err(),
            "{malformed}"
        );
    }
    assert!(parse(&chart(&format!("{BRUSH} {BRUSH} {REGIONS}"))).is_err());
    // Labels follow ordinary string literals, which reject suffixes.
    for suffixed in [
        r#"region "Interval"x at x(20.0, 60.0);"#,
        r#"rule "Rule"x at x(7.0);"#,
        r#"interact select; callout "Note"x at selection;"#,
    ] {
        let error = parse(&chart(suffixed)).unwrap_err();
        assert!(
            error.message.contains("unexpected string suffix"),
            "{suffixed}"
        );
    }

    for invalid in [
        BRUSH.to_string(),
        format!("{REGIONS} {}", BRUSH.replace("Interval", "interval")),
        format!("{REGIONS} {}", BRUSH.replace("Interval", "Vertical")),
        format!("{REGIONS} {}", BRUSH.replace("Interval", "Rule")),
        format!("{REGIONS} {BRUSH} region \"Interval\" at x(1.0, 2.0);"),
        format!("{REGIONS} {}", BRUSH.replace("1.0", "0.0")),
        format!("{REGIONS} {}", BRUSH.replace("1.0", "-0.0")),
        format!("{REGIONS} {}", BRUSH.replace("1.0", "-1.0")),
        format!("{REGIONS} {}", BRUSH.replace("1.0", "1e-300")),
        format!("{BRUSH} region \"Interval\" at x(0.0, 10000000000000000.0);")
            .replace("step 1.0", "step 0.125"),
    ] {
        assert_eq!(
            verify(&parse(&chart(&invalid)).unwrap()).unwrap_err().code,
            "E_INTERACTION",
            "{invalid}"
        );
    }
    let source = chart(&format!("{BRUSH} {REGIONS}"));
    for invalid in [
        source.replace("line(minute,level)", "area(minute,level)"),
        source.replace("missing gap;", "missing gap; compute gpu;"),
        source.replace("missing gap;", "missing drop;"),
        source.replace("missing gap;", "missing gap; sample minmax(4);"),
    ] {
        assert_eq!(
            verify(&parse(&invalid).unwrap()).unwrap_err().code,
            "E_INTERACTION"
        );
    }
    for step in ["40.0", "41.0"] {
        verify(&parse(&source.replace("step 1.0", &format!("step {step}"))).unwrap()).unwrap();
    }

    let mut ast = parse(&source).unwrap();
    let Body::Chart(plot) = &mut ast.get_mut("trace").unwrap().body else {
        unreachable!();
    };
    let mut packet = serde_json::to_value(&*plot).unwrap();
    packet["interaction"]["brush"]["step"] = json!(-0.0);
    *plot = serde_json::from_value(packet.clone()).unwrap();
    assert_eq!(verify(&ast).unwrap_err().code, "E_INTERACTION");
    assert_eq!(
        decode_table(&ast["trace"], &[]).unwrap_err().code,
        "E_INTERACTION"
    );
    packet["interaction"]["brush"]["step"] = Value::Null;
    assert!(serde_json::from_value::<viz_lang_compiler::Plot>(packet).is_err());
}

#[test]
fn guarded_brush_edits_cannot_retarget_unrelated_or_stale_regions() {
    let source = chart(&format!("{REGIONS} {BRUSH}"));
    let base = parse(&source).unwrap();
    let facts = verify(&base).unwrap().facts;
    let descriptors = editor::fields(&base, &facts, "trace").unwrap();
    let make = |id: &str, value| {
        let field = descriptors.iter().find(|field| field.id == id).unwrap();
        editor::FieldEdit {
            id: id.into(),
            hash: field.hash.clone(),
            value,
        }
    };
    let target = descriptors
        .iter()
        .find(|field| field.id == "interaction/brush/label")
        .unwrap();
    assert_eq!(target.choices, ["Interval", "Survey"]);

    let step = make("interaction/brush/step", json!(2.0));
    let label = make("interaction/brush/label", json!("Survey"));
    let changed = editor::edit(&base, &facts, "trace", &[step.clone(), label.clone()]).unwrap();
    assert_eq!(
        interaction(&changed).brush.as_ref().unwrap().step.get(),
        2.0
    );
    assert_eq!(
        interaction(&changed).brush_region().unwrap().label,
        "Survey"
    );
    assert_eq!(interaction(&changed).guides, interaction(&base).guides);
    assert_eq!(parse(&render(&changed)).unwrap(), changed);
    let new_facts = verify(&changed).unwrap().facts;
    let groups = |p: &Program, f: &_| {
        serde_json::to_value(visual_graph(p, f, "trace").unwrap().dependency_groups).unwrap()
    };
    assert_only_presentation_changed(groups(&base, &facts), groups(&changed, &new_facts));

    for value in [
        json!(0.0),
        json!(null),
        json!("2.0"),
        json!(f64::from_bits(1)),
    ] {
        assert!(
            editor::edit(
                &base,
                &facts,
                "trace",
                &[make("interaction/brush/step", value)]
            )
            .is_err()
        );
    }
    for value in [json!("Vertical"), json!("Rule"), json!("Unknown")] {
        assert_eq!(
            editor::edit(
                &base,
                &facts,
                "trace",
                &[make("interaction/brush/label", value)]
            )
            .unwrap_err()
            .code,
            "E_EDIT"
        );
    }
    let declaration = make("interaction/declaration", json!(REGIONS));
    assert!(editor::edit(&base, &facts, "trace", &[declaration.clone(), step.clone()]).is_err());
    let removed = editor::edit(&base, &facts, "trace", &[declaration]).unwrap();
    let unbrushed = parse(&chart(REGIONS)).unwrap();
    assert_eq!(removed, unbrushed);
    assert_eq!(
        verify(&removed).unwrap().facts["trace"].id,
        verify(&unbrushed).unwrap().facts["trace"].id
    );

    let newer = parse(&source.replace("60.0", "50.0")).unwrap();
    let newer_facts = verify(&newer).unwrap().facts;
    assert_eq!(
        editor::edit(&newer, &newer_facts, "trace", &[step])
            .unwrap_err()
            .code,
        "E_EDIT"
    );
    let retargeted = parse(&source.replace("100.0", "105.0")).unwrap();
    let retargeted_facts = verify(&retargeted).unwrap().facts;
    assert_eq!(
        editor::edit(&retargeted, &retargeted_facts, "trace", &[label])
            .unwrap_err()
            .code,
        "E_EDIT"
    );

    let invalid_region = make("interaction/guide/0/axis", json!("y"));
    assert_eq!(
        editor::edit(&base, &facts, "trace", &[invalid_region])
            .unwrap_err()
            .code,
        "E_INTERACTION"
    );
    let wide_step = make("interaction/brush/step", json!(20.0));
    let narrow_region = make("interaction/brush/label", json!("Survey"));
    let narrow = editor::edit(&base, &facts, "trace", &[wide_step, narrow_region]).unwrap();
    verify(&narrow).unwrap();
    assert_eq!(
        interaction(&narrow).brush.as_ref().unwrap().step.get(),
        20.0
    );
    assert_eq!(interaction(&base).brush.as_ref().unwrap().step.get(), 1.0);
}

#[test]
fn inward_gap_requirement_is_exact_at_binades_and_subnormals() {
    use viz_lang_compiler::validate_brush_range;

    let big = (1u64 << 53) as f64;
    assert!(validate_brush_range([big - 1.0, big], 1.0).is_ok());
    assert!(validate_brush_range([big, big + 4.0], 1.0).is_err());
    assert!(validate_brush_range([big + 2.0, big + 6.0], 1.25).is_err());
    assert!(validate_brush_range([big, big + 2.0], 2.0).is_ok());
    let minimum = f64::from_bits(1);
    for start in [-0.0, 0.0] {
        assert!(validate_brush_range([start, minimum], minimum).is_ok());
        assert!(validate_brush_range([start, minimum], 1.0).is_ok());
    }
    assert!(validate_brush_range([0.0, 0.0], minimum).is_err());
    assert!(validate_brush_range([-f64::MAX, f64::MAX], f64::MAX).is_ok());
}

// Defect: renaming the brushed region through its guide label must move the
// brush with it, or Studio cannot rename a brushed region.
#[test]
fn renaming_the_brushed_region_moves_the_brush_with_it() {
    let base = parse(&chart(&format!("{REGIONS} {BRUSH}"))).unwrap();
    let facts = verify(&base).unwrap().facts;
    let descriptors = editor::fields(&base, &facts, "trace").unwrap();
    let rename = |index: usize, value: &str| {
        let id = format!("interaction/guide/{index}/label");
        let field = descriptors.iter().find(|field| field.id == id).unwrap();
        editor::FieldEdit {
            id,
            hash: field.hash.clone(),
            value: json!(value),
        }
    };

    let renamed = editor::edit(&base, &facts, "trace", &[rename(0, "Outage")]).unwrap();
    verify(&renamed).unwrap();
    let spec = interaction(&renamed);
    assert_eq!(spec.brush.as_ref().unwrap().label, "Outage");
    assert_eq!(spec.brush_region(), Some(&spec.guides[0]));
    assert_eq!(parse(&render(&renamed)).unwrap(), renamed);

    let other = editor::edit(&base, &facts, "trace", &[rename(1, "Transect")]).unwrap();
    verify(&other).unwrap();
    let spec = interaction(&other);
    assert_eq!(spec.brush.as_ref().unwrap().label, "Interval");
    assert_eq!(spec.guides[1].label, "Transect");
}

// Defect: the brush node hash must change with the position of the guide that
// holds its region, which the node names as its input.
#[test]
fn reordering_guides_changes_the_brush_node_hash() {
    let node = |regions: &str| {
        let program = parse(&chart(&format!("{regions} {BRUSH}"))).unwrap();
        let facts = verify(&program).unwrap().facts;
        visual_graph(&program, &facts, "trace").unwrap().nodes["interaction/brush"].clone()
    };
    let first = node(REGIONS);
    let moved = node(
        r#"region "Survey" at x(90.0, 100.0);
        region "Interval" at x(20.0, 60.0);
        region "Vertical" at y(-2.0, 2.0);
        rule "Rule" at x(7.0);"#,
    );
    assert_eq!(first.input_nodes, ["interaction/guide/0"]);
    assert_eq!(moved.input_nodes, ["interaction/guide/1"]);
    assert_eq!(first.label, moved.label);
    assert_ne!(first.hash, moved.hash);
}
