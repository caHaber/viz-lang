use serde_json::json;
use viz_lang_compiler::{
    Body, Program, Table, Timeline, decode_table, editor, parse, project_table, render, run,
    stdlib, verify, visual_graph,
};

const DECLARATION: &str = "interact select; animate timeline by elapsed every 1000 ms;";

fn chart(clauses: &str) -> String {
    format!(
        "chart trace(y:f64,elapsed:f64) {{
            missing gap; {clauses}
            line(elapsed,y);
        }}"
    )
}

#[test]
fn timeline_round_trips_and_composes_with_selection_motion_and_annotations() {
    let source = chart(&format!(
        "{DECLARATION} animate selection 300 ms smoothstep; callout \"Initial\" at mark(0, 0); callout \"Current\" at selection;"
    ));
    for text in [
        &source,
        &source.replace("line(elapsed,y)", "scatter(elapsed,y)"),
    ] {
        let program = parse(text).unwrap();
        let facts = verify(&program).unwrap().facts;
        let canonical = render(&program);
        assert_eq!(parse(&canonical).unwrap(), program);
        assert!(canonical.contains("animate timeline by elapsed every 1000 ms;"));
        let Body::Chart(plot) = &program["trace"].body else {
            unreachable!();
        };
        let interaction = plot.interaction.as_ref().unwrap();
        assert_eq!(
            interaction.timeline,
            Some(Timeline {
                column: "elapsed".into(),
                period_ms: 1000
            })
        );
        assert_eq!(
            interaction
                .timeline_column(&program["trace"].params)
                .unwrap()
                .unwrap()
                .0,
            1
        );

        let graph = visual_graph(&program, &facts, "trace").unwrap();
        let checked = stdlib::linked("geometry", "timeline_frame").unwrap();
        let timeline_id = verify(&checked).unwrap().facts["timeline_frame"].id.clone();
        let step = &graph.nodes["interaction/timeline"];
        assert_eq!(
            step.metadata,
            json!({"column":"elapsed","input_index":1,"period_ms":1000,
                "symbol":"std::geometry::timeline_frame","definition_id":timeline_id})
        );
        assert_eq!(
            step.input_nodes,
            ["interaction/selection", "schema", "marks/0/geometry"]
        );
        let presentation = graph.dependency_groups.unwrap().presentation;
        assert_eq!(
            presentation.definitions["std::geometry::timeline_frame"],
            timeline_id
        );
        assert!(
            presentation
                .definitions
                .contains_key("std::geometry::ease_smoothstep")
        );
    }
}

#[test]
fn timeline_refuses_wrong_contracts_and_non_direct_x_before_data_binding() {
    for malformed in [
        "interact select; animate timeline elapsed every 1000 ms;",
        "interact select; animate timeline by elapsed at 1000 ms;",
        "interact select; animate timeline by elapsed every -16 ms;",
        "interact select; animate timeline by elapsed every 16.0 ms;",
        "interact select; animate timeline by elapsed every 16 s;",
        "interact select; animate timeline by elapsed every 1000 ms twirl;",
        "interact select; animate timeline by elapsed every 16 ms; animate timeline by elapsed every 17 ms;",
    ] {
        assert!(parse(&chart(malformed)).is_err(), "{malformed}");
    }
    let valid = chart(DECLARATION);
    for rejected in [
        valid.replace("interact select;", ""),
        valid.replace("by elapsed", "by unknown"),
        valid.replace("by elapsed", "by y"),
        valid.replace("line(elapsed,y)", "line(elapsed + 0.0,y)"),
        valid.replace("elapsed:f64", "elapsed:i64"),
        valid.replace("1000 ms", "15 ms"),
        valid.replace("1000 ms", "60001 ms"),
        valid.replace("line(elapsed,y)", "line(elapsed,y); line(elapsed,y)"),
        valid.replace("line(elapsed,y)", "area(elapsed,y)"),
        valid.replace("missing gap;", "missing drop;"),
        valid.replace("missing gap;", "missing gap; compute gpu;"),
        valid.replace("line(elapsed,y)", "sample minmax(4); line(elapsed,y)"),
        "chart trace(id:i64,elapsed:f64,y:f64){missing reject; interact select by id; animate update 300 ms linear; animate timeline by elapsed every 1000 ms; scatter(elapsed,y);}".to_owned(),
    ] {
        let p = parse(&rejected).unwrap();
        assert_eq!(verify(&p).unwrap_err().code, "E_INTERACTION", "{rejected}");
    }

    let mut original = parse(&valid).unwrap();
    let facts = verify(&original).unwrap().facts;
    let Body::Chart(plot) = &mut original.get_mut("trace").unwrap().body else {
        unreachable!();
    };
    plot.interaction
        .as_mut()
        .unwrap()
        .timeline
        .as_mut()
        .unwrap()
        .column = "deceptive".into();
    let forged: Program = serde_json::from_value(serde_json::to_value(original).unwrap()).unwrap();
    assert_eq!(
        decode_table(&forged["trace"], &[]).unwrap_err().code,
        "E_INTERACTION"
    );
    assert_eq!(
        project_table(&forged, "trace", &Table::default())
            .unwrap_err()
            .code,
        "E_INTERACTION"
    );
    assert_eq!(
        visual_graph(&forged, &facts, "trace").unwrap_err().code,
        "E_INTERACTION"
    );
    assert_eq!(
        editor::fields(&forged, &facts, "trace").unwrap_err().code,
        "E_INTERACTION"
    );
}

#[test]
fn guarded_timeline_edit_changes_presentation_without_changing_data_or_layout() {
    let original = parse(&chart(DECLARATION)).unwrap();
    let facts = verify(&original).unwrap().facts;
    let before = visual_graph(&original, &facts, "trace").unwrap();
    let field = editor::fields(&original, &facts, "trace")
        .unwrap()
        .into_iter()
        .find(|field| field.id == "interaction/declaration")
        .unwrap();
    let edit = |value: String| editor::FieldEdit {
        id: field.id.clone(),
        hash: field.hash.clone(),
        value: json!(value),
    };
    let updated = editor::edit(
        &original,
        &facts,
        "trace",
        &[edit(DECLARATION.replace("1000", "60000"))],
    )
    .unwrap();
    let updated_facts = verify(&updated).unwrap().facts;
    let after = visual_graph(&updated, &updated_facts, "trace").unwrap();
    let before_group = before.dependency_groups.unwrap();
    let after_group = after.dependency_groups.unwrap();
    assert_eq!(before_group.data, after_group.data);
    assert_eq!(before_group.layout, after_group.layout);
    assert_ne!(before_group.presentation.key, after_group.presentation.key);
    assert_eq!(
        after.nodes["interaction/timeline"].metadata["period_ms"],
        60000
    );
    assert_eq!(
        editor::edit(
            &updated,
            &updated_facts,
            "trace",
            &[edit(DECLARATION.replace("1000", "16"))]
        )
        .unwrap_err()
        .code,
        "E_EDIT"
    );
    assert_eq!(
        editor::edit(
            &original,
            &facts,
            "trace",
            &[edit(DECLARATION.replace("1000", "0"))]
        )
        .unwrap_err()
        .code,
        "E_INTERACTION"
    );
    let fields = editor::fields(&updated, &updated_facts, "trace").unwrap();
    let mark = fields
        .iter()
        .find(|field| field.id == "presentation/kind")
        .unwrap();
    assert!(
        mark.choices
            .iter()
            .all(|value| value == "line" || value == "scatter")
    );
    assert_eq!(mark.choices.len(), 2);
    let plain = parse(&chart("interact select;")).unwrap();
    let Body::Chart(plot) = &plain["trace"].body else {
        unreachable!()
    };
    assert!(
        serde_json::to_value(plot.interaction.as_ref().unwrap())
            .unwrap()
            .get("timeline")
            .is_none()
    );
}

#[test]
fn checked_timeline_frame_handles_exact_clock_boundaries_and_refuses_overflow_domain() {
    let p = stdlib::linked("geometry", Timeline::SYMBOL).unwrap();
    verify(&p).unwrap();
    for (args, expected) in [
        ([0, 1000, 4], 0),
        ([999, 1000, 4], 0),
        ([1000, 1000, 4], 1),
        ([3999, 1000, 4], 3),
        ([4000, 1000, 4], 4),
        ([3_000_000_000_i64, 16, 49_999], 49_999),
        ([3_000_000_000, 60_000, 0], 0),
    ] {
        assert_eq!(
            run(&p, Timeline::SYMBOL, args.map(|arg| json!(arg)).to_vec()).unwrap(),
            expected
        );
    }
    for args in [
        [-1, 1000, 4],
        [3_000_000_001_i64, 1000, 4],
        [0, 15, 4],
        [0, 60_001, 4],
        [0, 1000, -1],
        [0, 1000, 50_000],
    ] {
        assert_eq!(
            run(&p, Timeline::SYMBOL, args.map(|arg| json!(arg)).to_vec())
                .unwrap_err()
                .code,
            "E_REQUIRES"
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a local z3 executable"]
fn solver_checks_timeline_result_range() {
    let p = stdlib::linked("geometry", Timeline::SYMBOL).unwrap();
    let receipt = viz_lang_compiler::prove::prove(&p, Timeline::SYMBOL).unwrap();
    assert_eq!(receipt["status"], "proved");
    assert_eq!(
        receipt["id"],
        verify(&p).unwrap().facts[Timeline::SYMBOL].id
    );
}
