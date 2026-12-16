use serde_json::json;
use viz_lang_compiler::*;

const CLAUSES: &str = r#"
    interact select;
    callout "Peak" at mark(0, 6);
    callout "Current sample" at selection;
    animate selection 320 ms smoothstep;
"#;

fn chart(clauses: &str) -> String {
    format!("chart trace(x:f64,y:f64) {{ missing gap; {clauses} line(x,y); }}")
}

fn plot(program: &Program) -> &Plot {
    let Body::Chart(plot) = &program["trace"].body else {
        panic!("expected a chart");
    };
    plot
}

#[test]
fn clauses_round_trip_canonical_source_and_optional_ast_fields() {
    let program = parse(&chart(CLAUSES)).unwrap();
    verify(&program).unwrap();
    let canonical = render(&program);
    assert_eq!(parse(&canonical).unwrap(), program);
    assert!(canonical.contains(r#"callout "Peak" at mark(0, 6);"#));
    let interaction = plot(&program).interaction.as_ref().unwrap();
    assert_eq!(
        serde_json::to_value(interaction).unwrap(),
        json!({
            "select":true,
            "callouts":[
                {"label":"Peak","anchor":{"kind":"mark","series":0,"index":6}},
                {"label":"Current sample","anchor":{"kind":"selection"}}
            ],
            "animation":{"duration_ms":320,"easing":"smoothstep"}
        })
    );
    let legacy = parse(&chart("")).unwrap();
    assert!(
        serde_json::to_value(plot(&legacy))
            .unwrap()
            .get("interaction")
            .is_none()
    );
    assert_eq!(parse(&render(&legacy)).unwrap(), legacy);
}

#[test]
fn invalid_clauses_and_unsupported_chart_channels_are_refused() {
    for text in [
        "interact drag;",
        "interact select; interact select;",
        "animate selection 320 ms linear; animate selection 320 ms linear;",
        "animate selection 320 s linear;",
        "animate selection 320 ms bounce;",
        r#"callout "Peak" at mark(0, -1);"#,
        r#"callout "Peak" at mark(0, 6usize);"#,
    ] {
        assert!(parse(&chart(text)).is_err(), "{text}");
    }
    for text in [
        r#"callout "Peak" at mark(1, 6);"#,
        r#"callout "Peak" at mark(0, 50000);"#,
        r#"callout " " at mark(0, 1);"#,
        r#"callout "Peak" at mark(0, 6); callout "Duplicate" at mark(0, 6);"#,
        r#"callout "Current" at selection;"#,
        r#"interact select; callout "Current" at selection; callout "Again" at selection;"#,
        r#"callout "" at mark(0, 0);"#,
        r#"callout "Line\nbreak" at mark(0, 0);"#,
        "interact select; animate selection 0 ms linear;",
        "interact select; animate selection 10001 ms smoothstep;",
        "animate selection 320 ms linear;",
    ] {
        let program = parse(&chart(text)).unwrap();
        assert_eq!(
            verify(&program).unwrap_err().code,
            "E_INTERACTION",
            "{text}"
        );
    }
    for source in [
        chart(CLAUSES).replace("missing gap", "missing drop"),
        chart(CLAUSES).replace("missing gap;", "missing gap; compute gpu;"),
        chart(CLAUSES).replace("line(x,y);", "scatter3d(x,y,x);"),
        chart(CLAUSES).replace("line(x,y);", "sample minmax(4); line(x,y);"),
    ] {
        assert_eq!(
            verify(&parse(&source).unwrap()).unwrap_err().code,
            "E_INTERACTION"
        );
    }
    let mut constructed = parse(&chart("")).unwrap();
    let Body::Chart(plot) = &mut constructed.get_mut("trace").unwrap().body else {
        unreachable!();
    };
    plot.interaction = Some(Interaction::default());
    assert_eq!(verify(&constructed).unwrap_err().code, "E_INTERACTION");

    let source = chart("interact select;")
        .replace("f64", "i64")
        .replace("line(x,y);", "line(to_float(x),to_float(y));");
    let i64_chart = parse(&source).unwrap();
    let checked = verify(&i64_chart).unwrap();
    assert_eq!(
        gpu_kernel(&i64_chart, &checked.facts, "trace")
            .unwrap_err()
            .code,
        "E_GPU_PRECISION"
    );
}

#[test]
fn annotation_limits_preserve_the_last_static_slot() {
    let label = "é".repeat(96);
    let eight = (0..8)
        .map(|i| format!("callout {label:?} at mark(0, {});", 49_992 + i))
        .collect::<Vec<_>>()
        .join("\n");
    verify(&parse(&chart(&eight)).unwrap()).unwrap();
    for invalid in [
        format!(r#"{eight} callout "Extra" at mark(0, 0);"#),
        format!("callout {:?} at mark(0, 0);", "é".repeat(97)),
    ] {
        assert_eq!(
            verify(&parse(&chart(&invalid)).unwrap()).unwrap_err().code,
            "E_INTERACTION"
        );
    }
}

#[test]
fn guarded_editor_and_graph_trace_presentation_and_checked_easing() {
    let base = parse(&chart(CLAUSES)).unwrap();
    let facts = verify(&base).unwrap().facts;
    let before = visual_graph(&base, &facts, "trace").unwrap();
    assert_eq!(
        before.nodes["interaction/callout/mark/0/6"].input_nodes,
        ["marks/0/geometry"]
    );
    assert_eq!(
        before.nodes["interaction/callout/selection"].dependencies,
        ["interaction/selection"]
    );
    let graph = &before.nodes["interaction/animation"].metadata;
    let easing = stdlib::linked("geometry", "ease_smoothstep").unwrap();
    let easing_id = &verify(&easing).unwrap().facts["ease_smoothstep"].id;
    assert_eq!(graph["symbol"], "std::geometry::ease_smoothstep");
    assert_eq!(graph["definition_id"], *easing_id);
    assert_eq!(
        before
            .dependency_groups
            .as_ref()
            .unwrap()
            .presentation
            .definitions["std::geometry::ease_smoothstep"],
        *easing_id
    );

    let field = editor::fields(&base, &facts, "trace")
        .unwrap()
        .into_iter()
        .find(|field| field.id == "interaction/declaration")
        .unwrap();
    let edit = |source: &str| editor::FieldEdit {
        id: field.id.clone(),
        hash: field.hash.clone(),
        value: json!(source),
    };
    let changed = editor::edit(
        &base,
        &facts,
        "trace",
        &[edit(&CLAUSES.replace("smoothstep", "linear"))],
    )
    .unwrap();
    let checked = verify(&changed).unwrap();
    let after = visual_graph(&changed, &checked.facts, "trace").unwrap();
    let before_groups = before.dependency_groups.as_ref().unwrap();
    let after_groups = after.dependency_groups.as_ref().unwrap();
    assert_eq!(before_groups.data.key, after_groups.data.key);
    assert_eq!(before_groups.layout.key, after_groups.layout.key);
    assert_ne!(
        before_groups.presentation.key,
        after_groups.presentation.key
    );
    assert!(
        after_groups
            .presentation
            .definitions
            .contains_key("std::geometry::ease_linear")
    );
    assert!(
        editor::edit(
            &base,
            &facts,
            "trace",
            &[edit("animate selection 10 ms linear;")]
        )
        .is_err()
    );
    assert!(editor::edit(&changed, &checked.facts, "trace", &[edit("")]).is_err());
    let removed = editor::edit(&base, &facts, "trace", &[edit("")]).unwrap();
    assert!(plot(&removed).interaction.is_none());
}

#[test]
fn standard_easing_kernels_cover_normalized_boundaries() {
    for (name, center) in [("ease_linear", 0.25), ("ease_smoothstep", 0.15625)] {
        let p = stdlib::linked("geometry", name).unwrap();
        for (input, expected) in [(0.0, 0.0), (0.25, center), (0.5, 0.5), (1.0, 1.0)] {
            assert_eq!(run(&p, name, vec![json!(input)]).unwrap(), json!(expected));
        }
    }
}

#[test]
fn selection_tracks_each_geometry_and_fields_exclude_incompatible_channels() {
    let two = chart(CLAUSES).replace("line(x,y);", "line(x,y); line(y,x);");
    let outside = two.replace("mark(0, 6)", "mark(1, 25000)");
    assert_eq!(
        verify(&parse(&outside).unwrap()).unwrap_err().code,
        "E_INTERACTION"
    );
    let p = parse(&two).unwrap();
    let facts = verify(&p).unwrap().facts;
    let graph = visual_graph(&p, &facts, "trace").unwrap();
    let expected = ["marks/0/geometry", "marks/1/geometry"];
    assert_eq!(graph.nodes["interaction/selection"].input_nodes, expected);
    assert_eq!(
        graph.dependency_groups.unwrap().presentation.upstream_nodes,
        expected
    );
    let p = parse(&chart(CLAUSES)).unwrap();
    let facts = verify(&p).unwrap().facts;
    let fields = serde_json::to_value(editor::fields(&p, &facts, "trace").unwrap()).unwrap();
    let fields = fields.as_array().unwrap();
    for field in fields {
        let id = field["id"].as_str().unwrap();
        assert!(!matches!(
            id,
            "sampling/budget" | "uncertainty/bounds" | "facet/column"
        ));
        if id == "missing" {
            assert_eq!(field["choices"], json!(["reject", "gap"]));
        }
        if id == "backend/compute" {
            assert_eq!(field["choices"], json!(["reference"]));
        }
    }
}

fn keyed(ty: &str, clause: &str) -> String {
    format!(
        "chart trace(x:f64,specimen:{ty},y:f64) {{
            missing gap; {clause}
            callout \"Picked\" at selection;
            line(x,y);
        }}"
    )
}

#[test]
fn keyed_selection_round_trips_and_binds_the_exact_declared_column() {
    for (syntax, expected) in [("i64", Type::I64), ("String", Type::String)] {
        let program = parse(&keyed(syntax, "interact select by specimen;")).unwrap();
        let report = verify(&program).unwrap();
        let canonical = render(&program);
        assert!(canonical.contains("interact select by specimen;"));
        assert_eq!(parse(&canonical).unwrap(), program);
        let def = &program["trace"];
        let interaction = plot(&program).interaction.as_ref().unwrap();
        assert_eq!(interaction.key.as_deref(), Some("specimen"));
        let (column, parameter) = interaction.key_column(&def.params).unwrap().unwrap();
        assert_eq!(column, 1);
        assert_eq!(parameter.ty, expected);
        let repr = serde_json::to_value(&program).unwrap();
        let restored: Program = serde_json::from_value(repr.clone()).unwrap();
        assert_eq!(restored, program);
        assert_eq!(
            verify(&restored).unwrap().facts["trace"].id,
            report.facts["trace"].id
        );

        let graph = visual_graph(&restored, &report.facts, "trace").unwrap();
        let selection = &graph.nodes["interaction/selection"];
        assert_eq!(
            selection.metadata,
            json!({
                "mode": "select",
                "key": {"column": 1, "name": "specimen", "type": expected},
            })
        );
        assert_eq!(selection.input_nodes, ["marks/0/geometry", "schema"]);
        assert_eq!(
            graph.nodes["interaction/callout/selection"].dependencies,
            ["interaction/selection"]
        );
    }
}

#[test]
fn rejects_invalid_keys_from_source_edits_and_unchecked_serialized_ast() {
    for (ty, key) in [
        ("f64", "specimen"),
        ("bool", "specimen"),
        ("i64", "absent"),
        ("String", "Specimen"),
    ] {
        let source = keyed(ty, &format!("interact select by {key};"));
        let program = parse(&source).unwrap();
        assert_eq!(verify(&program).unwrap_err().code, "E_INTERACTION");
    }
    for clause in [
        "interact select by;",
        "interact select by specimen; interact select;",
        "interact select; interact select by specimen;",
        "interact select by specimen + 1;",
    ] {
        assert!(parse(&keyed("i64", clause)).is_err(), "{clause}");
    }
    let valid = parse(&keyed("i64", "interact select by specimen;")).unwrap();
    let valid_facts = verify(&valid).unwrap().facts;
    for (select, key) in [(true, "x"), (true, ""), (false, "specimen")] {
        let mut ast = valid.clone();
        let Body::Chart(plot) = &mut ast.get_mut("trace").unwrap().body else {
            unreachable!()
        };
        let interaction = plot.interaction.as_mut().unwrap();
        interaction.select = select;
        interaction.key = Some(key.to_owned());

        // A serialized AST is an interchange value. Every typed consumer
        // below enforces the declaration before using it.
        let restored: Program = serde_json::from_value(serde_json::to_value(ast).unwrap()).unwrap();
        assert_eq!(verify(&restored).unwrap_err().code, "E_INTERACTION");
        assert_eq!(
            decode_table(&restored["trace"], &[]).unwrap_err().code,
            "E_INTERACTION"
        );
        assert_eq!(
            project_table(&restored, "trace", &Table::default())
                .unwrap_err()
                .code,
            "E_INTERACTION",
        );
        assert_eq!(
            editor::fields(&restored, &valid_facts, "trace")
                .unwrap_err()
                .code,
            "E_INTERACTION"
        );
        assert_eq!(
            visual_graph(&restored, &valid_facts, "trace")
                .unwrap_err()
                .code,
            "E_INTERACTION"
        );
    }
}

#[test]
fn guarded_key_change_rescopes_presentation_and_preserves_unkeyed_serialization() {
    let source = keyed("i64", "interact select;").replace("x:f64,", "other:String,x:f64,");
    let base = parse(&source).unwrap();
    let facts = verify(&base).unwrap().facts;
    let before = visual_graph(&base, &facts, "trace").unwrap();
    assert_eq!(
        before.nodes["interaction/selection"].metadata,
        json!({"mode":"select"})
    );
    assert_eq!(
        before.nodes["interaction/selection"].input_nodes,
        ["marks/0/geometry"]
    );
    let interaction = plot(&base).interaction.as_ref().unwrap();
    assert_eq!(interaction.key, None);
    assert!(
        serde_json::to_value(interaction)
            .unwrap()
            .get("key")
            .is_none()
    );

    let field = editor::fields(&base, &facts, "trace")
        .unwrap()
        .into_iter()
        .find(|field| field.id == "interaction/declaration")
        .unwrap();
    let edit = |clause: &str| editor::FieldEdit {
        id: field.id.clone(),
        hash: field.hash.clone(),
        value: json!(format!(r#"{clause} callout "Picked" at selection;"#)),
    };
    let changed =
        editor::edit(&base, &facts, "trace", &[edit("interact select by other;")]).unwrap();
    let checked = verify(&changed).unwrap();
    let after = visual_graph(&changed, &checked.facts, "trace").unwrap();
    let (before_group, after_group) = (
        before.dependency_groups.unwrap(),
        after.dependency_groups.unwrap(),
    );
    assert_eq!(before_group.data, after_group.data);
    assert_eq!(before_group.layout, after_group.layout);
    assert_ne!(before_group.presentation, after_group.presentation);
    assert_ne!(facts["trace"].id, checked.facts["trace"].id);
    assert_eq!(
        after.nodes["interaction/selection"].metadata["key"]["name"],
        "other"
    );
    assert_eq!(
        editor::edit(&base, &facts, "trace", &[edit("interact select by x;")])
            .unwrap_err()
            .code,
        "E_INTERACTION",
    );
    assert_eq!(
        editor::edit(
            &changed,
            &checked.facts,
            "trace",
            &[edit("interact select by specimen;")]
        )
        .unwrap_err()
        .code,
        "E_EDIT",
    );
}

fn animated_scatter(clauses: &str) -> String {
    format!(
        "chart trace(id:i64,x:f64,y:f64) {{
            missing gap;
            {clauses}
            scatter(x,y) when x >= 0.0;
        }}"
    )
}

#[test]
fn independent_animations_round_trip_and_bind_both_easing_definitions() {
    let selection = "interact select by id; animate selection 90 ms linear;";
    let base = parse(&animated_scatter(selection)).unwrap();
    let report = verify(&base).unwrap();
    let base_graph = visual_graph(&base, &report.facts, "trace").unwrap();
    let base_interaction = serde_json::to_value(plot(&base).interaction.as_ref().unwrap()).unwrap();
    assert!(base_interaction.get("update").is_none());
    let field = editor::fields(&base, &report.facts, "trace")
        .unwrap()
        .into_iter()
        .find(|field| field.id == "interaction/declaration")
        .unwrap();
    let edit = |clauses: &str| editor::FieldEdit {
        id: field.id.clone(),
        hash: field.hash.clone(),
        value: json!(clauses),
    };
    let changed = editor::edit(
        &base,
        &report.facts,
        "trace",
        &[edit(&format!(
            "{selection} animate update 560 ms smoothstep;"
        ))],
    )
    .unwrap();
    assert_eq!(parse(&render(&changed)).unwrap(), changed);
    assert!(render(&changed).contains("animate update 560 ms smoothstep;"));
    let update = plot(&changed).interaction.as_ref().unwrap().update.unwrap();
    assert_eq!(update.duration_ms, 560);
    assert_eq!(update.easing, Easing::Smoothstep);
    let checked = verify(&changed).unwrap();
    let graph = visual_graph(&changed, &checked.facts, "trace").unwrap();
    let prior = base_graph.dependency_groups.as_ref().unwrap();
    let after = graph.dependency_groups.as_ref().unwrap();
    assert_eq!(prior.data, after.data);
    assert_eq!(prior.layout, after.layout);
    assert_ne!(prior.presentation.key, after.presentation.key);
    assert_eq!(
        base_graph.nodes["interaction/animation"].hash,
        graph.nodes["interaction/animation"].hash,
    );
    for (node, symbol) in [
        ("interaction/animation", "ease_linear"),
        ("interaction/update", "ease_smoothstep"),
    ] {
        let function = stdlib::linked("geometry", symbol).unwrap();
        let easing = &verify(&function).unwrap().facts[symbol].id;
        let qualified = format!("std::geometry::{symbol}");
        let node = &graph.nodes[node];
        assert_eq!(node.dependencies, ["interaction/selection"]);
        assert_eq!(node.metadata["symbol"], qualified);
        assert_eq!(node.metadata["definition_id"], *easing);
        assert_eq!(after.presentation.definitions[&qualified], *easing);
    }
    let marks = editor::fields(&changed, &checked.facts, "trace")
        .unwrap()
        .into_iter()
        .find(|field| field.id == "presentation/kind")
        .unwrap();
    assert_eq!(marks.choices, ["scatter"]);
    assert_eq!(
        editor::edit(&changed, &checked.facts, "trace", &[edit(selection)])
            .unwrap_err()
            .code,
        "E_EDIT"
    );
    assert_eq!(
        editor::edit(
            &base,
            &report.facts,
            "trace",
            &[edit("interact select; animate update 560 ms smoothstep;")],
        )
        .unwrap_err()
        .code,
        "E_INTERACTION"
    );
}

#[test]
fn update_animation_rejects_incompatible_projections_and_serialized_clauses() {
    const UPDATE: &str = "interact select by id; animate update 560 ms smoothstep;";
    let source = animated_scatter(UPDATE);
    assert!(
        parse(&animated_scatter(&format!(
            "{UPDATE} animate update 1 ms linear;"
        )))
        .is_err()
    );
    for rejected in [
        source.replace("select by id", "select"),
        source.replace("id:i64", "id:f64"),
        source.replace("560 ms", "0 ms"),
        source.replace("560 ms", "10001 ms"),
        source.replace("scatter(x,y)", "line(x,y)"),
        source.replace("scatter(x,y)", "area(x,y)"),
        source.replace("scatter(x,y)", "scatter(y,x); scatter(x,y)"),
        source.replace("missing gap;", "missing drop;"),
        source.replace("missing gap;", "missing gap; compute gpu;"),
        source.replace(
            UPDATE,
            &format!("{UPDATE} callout \"Fixed\" at mark(0, 0);"),
        ),
    ] {
        assert_eq!(
            verify(&parse(&rejected).unwrap()).unwrap_err().code,
            "E_INTERACTION",
            "{rejected}"
        );
    }
    let sampled = source.replace("scatter(x,y)", "sample minmax(4); line(x,y)");
    assert_eq!(
        verify(&parse(&sampled).unwrap()).unwrap_err().code,
        "E_INTERACTION"
    );

    let valid = parse(&source).unwrap();
    let facts = verify(&valid).unwrap().facts;
    let mut forged = valid.clone();
    let Body::Chart(plot) = &mut forged.get_mut("trace").unwrap().body else {
        unreachable!()
    };
    plot.interaction.as_mut().unwrap().key = None;
    let forged: Program = serde_json::from_value(serde_json::to_value(forged).unwrap()).unwrap();
    assert_eq!(verify(&forged).unwrap_err().code, "E_INTERACTION");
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
        editor::fields(&forged, &facts, "trace").unwrap_err().code,
        "E_INTERACTION"
    );
    assert_eq!(
        visual_graph(&forged, &facts, "trace").unwrap_err().code,
        "E_INTERACTION"
    );
}
