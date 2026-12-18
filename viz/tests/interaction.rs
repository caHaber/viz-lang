use serde_json::{Map, Value, json, to_value};
use viz_lang_compiler::{Callout, CalloutAnchor, Interaction};
use viz_runtime::{Chart, bind};

const SOURCE: &str = r#"
pub chart c(x:f64,y:f64) {
    missing gap;
    interact select;
    callout "Peak" at mark(0, 1);
    callout "Current sample" at selection;
    animate selection 320 ms smoothstep;
    line(x,y);
}
"#;

#[test]
fn checked_bind_and_layout_preserve_selection_and_place_only_static_callouts() {
    let chart = bind(
        SOURCE,
        "c",
        &[json!([0., 0.]), json!([1., 1.]), json!([2., 0.])],
        vec![],
    )
    .unwrap();
    let encoded = to_value(&chart).unwrap();
    let interaction = &encoded["interaction"];
    assert_eq!(interaction["select"], true);
    assert_eq!(
        interaction["animation"],
        json!({"duration_ms":320,"easing":"smoothstep"})
    );
    assert_eq!(
        interaction["callouts"][1],
        json!({"label":"Current sample","anchor":{"kind":"selection"}})
    );

    let decoded: Chart = serde_json::from_value(encoded).unwrap();
    let scene = decoded.layout(480., 360.).unwrap();
    assert_eq!(scene.callouts.len(), 1);
    let callout = &scene.callouts[0];
    let hit = scene.hits.iter().find(|hit| hit.index == 1).unwrap();
    assert_eq!(callout.point, [hit.pos[0], hit.pos[1]]);
    let obj: Map<String, Value> = to_value(callout).unwrap().as_object().unwrap().clone();
    assert_eq!(
        obj.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "bounds", "index", "label", "leader", "point", "series", "text"
        ]
    );
    let resized = decoded.layout(280., 240.).unwrap();
    assert_ne!(resized.callouts[0].point, callout.point);
}

#[test]
fn crowded_anchors_fit_at_minimum_viewport_and_keep_full_labels() {
    let rows: Vec<_> = (0..8).map(|_| json!([1., 1.])).collect();
    let mut chart = bind(
        "chart c(x:f64,y:f64){missing reject;scatter(x,y);}",
        "c",
        &rows,
        vec![],
    )
    .unwrap();
    let label = "Wide 漢字 label ".repeat(6);
    chart.interaction = Some(Interaction {
        key: None,
        select: false,
        callouts: (0..8)
            .map(|index| Callout {
                label: label.clone(),
                anchor: CalloutAnchor::Mark { series: 0, index },
            })
            .collect(),
        animation: None,
        update: None,
        timeline: None,
        guides: Vec::new(),
        brush: None,
    });
    let scene = chart.layout(280., 240.).unwrap();
    assert_eq!(scene.callouts.len(), 8);
    for (i, callout) in scene.callouts.iter().enumerate() {
        assert_eq!(callout.label, label);
        assert!(callout.text.ends_with('…'));
        let [l, t, r, b] = callout.bounds;
        let [x, y] = callout.leader;
        assert!(l >= 0. && t >= 0. && r <= 280. && b <= 240.);
        assert!((l..=r).contains(&x) && (t..=b).contains(&y));
        assert!(x == l || x == r || y == t || y == b);
        for previous in &scene.callouts[..i] {
            let [pl, pt, pr, pb] = previous.bounds;
            assert!(r <= pl || l >= pr || b <= pt || t >= pb);
        }
    }
}

#[test]
fn raw_charts_and_bound_rows_cannot_bypass_callout_validation() {
    let invalid = bind(SOURCE, "c", &[json!([0., 0.]), json!([1., null])], vec![]).unwrap_err();
    assert_eq!(invalid.code, "E_INTERACTION");
    assert!(invalid.message.contains("gap"));

    let chart = bind(
        "chart c(x:f64,y:f64){missing reject;scatter(x,y);}",
        "c",
        &[json!([0., 0.])],
        vec![],
    )
    .unwrap();
    let legacy = to_value(&chart).unwrap();
    assert!(legacy.get("interaction").is_none());
    assert!(
        to_value(chart.layout(280., 240.).unwrap())
            .unwrap()
            .get("callouts")
            .is_none()
    );

    for metadata in [
        json!({"select":true,"callouts":[{"label":"Missing","anchor":{"kind":"mark","series":2,"index":0}}],"animation":null}),
        json!({"select":true,"callouts":[{"label":"A\nB","anchor":{"kind":"mark","series":0,"index":0}}],"animation":null}),
        json!({"select":true,"callouts":[],"animation":{"duration_ms":10001,"easing":"linear"}}),
        json!({"select":false,"callouts":[{"label":"Selection","anchor":{"kind":"selection"}}],"animation":null}),
    ] {
        let mut document = legacy.clone();
        document["interaction"] = metadata;
        let parsed: Chart = serde_json::from_value(document).unwrap();
        assert_eq!(parsed.layout(280., 240.).unwrap_err().code, "E_INTERACTION");
    }
}

const KEY_CHART: &str = r#"
chart c(id:i64,x:f64,y:f64) {
    missing gap;
    interact select by id;
    scatter(x,y) when x >= 0.0;
    scatter(y,x) when x < 0.0;
}
"#;

fn visible_keys(chart: &Chart) -> std::collections::BTreeSet<(usize, String)> {
    let keys = chart.selection_keys.as_ref().unwrap();
    chart
        .layout(480., 360.)
        .unwrap()
        .hits
        .iter()
        .map(|hit| (hit.series, keys.values[hit.index].clone()))
        .collect()
}

#[test]
fn keyed_projection_preserves_gaps_and_exact_i64_keys_on_reorder() {
    let js_limit = 9_007_199_254_740_992i64;
    let ids = [i64::MIN, i64::MAX, js_limit, js_limit + 1];
    let rows = [
        json!([ids[0], 0, 1]),
        json!([ids[1], 1, null]),
        json!([ids[2], -1, 4]),
        json!([ids[3], 2, 5]),
    ];
    let chart = bind(KEY_CHART, "c", &rows, vec![]).unwrap();
    let encoded = to_value(&chart).unwrap();
    assert_eq!(
        encoded["selection_keys"],
        json!({"column":"id","kind":"i64","values":ids.map(|id|id.to_string())})
    );
    assert_eq!(encoded["interaction"]["key"], "id");
    assert_eq!(chart.series[0].points.len(), rows.len());
    assert_eq!(chart.series[1].points.len(), rows.len());
    assert!(chart.series.iter().all(|series| series.points[1].is_none()));
    assert!(chart.series[0].points[2].is_none());
    assert!(chart.series[1].points[2].is_some());
    let visible: std::collections::BTreeSet<_> = [
        (0, ids[0].to_string()),
        (1, ids[2].to_string()),
        (0, ids[3].to_string()),
    ]
    .into_iter()
    .collect();
    assert_eq!(visible_keys(&chart), visible);

    let order = [3, 1, 0, 2];
    let reordered = bind(KEY_CHART, "c", &order.map(|i| rows[i].clone()), vec![]).unwrap();
    assert_eq!(
        reordered.selection_keys.as_ref().unwrap().values,
        order.map(|i| ids[i].to_string())
    );
    assert_eq!(visible_keys(&reordered), visible);
    let restored: Chart = serde_json::from_value(to_value(&reordered).unwrap()).unwrap();
    assert_eq!(visible_keys(&restored), visible);
    assert_eq!(
        to_value(restored.selection_keys).unwrap(),
        to_value(reordered.selection_keys).unwrap()
    );
}

#[test]
fn string_keys_preserve_spelling_and_their_own_namespace() {
    let ids = ["", "42", "0042", "é", "e\u{301}"];
    let rows = ids
        .iter()
        .enumerate()
        .map(|(index, key)| json!({"id":key,"x":index,"y":1}))
        .collect::<Vec<_>>();
    let chart = bind(
        &KEY_CHART.replace("id:i64", "id:String"),
        "c",
        &rows,
        vec![],
    )
    .unwrap();
    assert_eq!(
        to_value(chart.selection_keys.as_ref().unwrap()).unwrap(),
        json!({"column":"id","kind":"string","values":ids})
    );
    assert_eq!(visible_keys(&chart).len(), ids.len());
    let numeric = bind(KEY_CHART, "c", &[json!([42, 0, 1])], vec![]).unwrap();
    assert_ne!(
        numeric.selection_keys.unwrap().kind,
        chart.selection_keys.unwrap().kind
    );
}

#[test]
fn null_and_duplicate_keys_cannot_hide_in_gaps_or_filtered_slots() {
    let minimum = i64::MIN;
    for rows in [
        [json!([minimum, 0, 1]), json!([minimum, 1, null])],
        [json!([minimum, 0, null]), json!([minimum, 1, null])],
    ] {
        let err = bind(KEY_CHART, "c", &rows, vec![]).unwrap_err();
        assert_eq!(err.code, "E_INTERACTION");
        assert_eq!(
            err.details.as_deref(),
            Some(&json!({"row":1,"first_row":0,"column":"id"}))
        );
    }
    let filtered = KEY_CHART.replace("when x < 0.0", "when x < -2.0");
    let err = bind(
        &filtered,
        "c",
        &[json!([minimum, 0, 1]), json!([minimum, -1, 2])],
        vec![],
    )
    .unwrap_err();
    assert_eq!(err.code, "E_INTERACTION");
    assert_eq!(
        err.details.as_deref(),
        Some(&json!({"row":1,"first_row":0,"column":"id"}))
    );

    for missing in [Value::Null, json!([null, 1, 2]), json!([null, 1, null])] {
        let err = bind(KEY_CHART, "c", &[json!([minimum, 0, 1]), missing], vec![]).unwrap_err();
        assert_eq!(err.code, "E_INTERACTION");
        assert_eq!(
            err.details.as_deref(),
            Some(&json!({"row":1,"column":"id"}))
        );
    }
    let err = bind(
        &KEY_CHART.replace("id:i64", "id:String"),
        "c",
        &[json!(["", 0, 1]), json!(["", 0, null])],
        vec![],
    )
    .unwrap_err();
    assert_eq!(err.code, "E_INTERACTION");
    let missing_object_field = bind(KEY_CHART, "c", &[json!({"x":0,"y":1})], vec![]).unwrap_err();
    assert_eq!(missing_object_field.code, "E_ROW");
    assert!(missing_object_field.message.contains("missing column id"));
}

#[test]
fn projected_tables_without_original_slot_identity_are_rejected() {
    let source = viz_lang_compiler::parse(KEY_CHART).unwrap();
    viz_lang_compiler::verify(&source).unwrap();
    let mut table =
        viz_lang_compiler::decode_table(&source["c"], &[json!([11, 0, 1]), json!([27, 1, 2])])
            .unwrap();
    table.retained.reverse();
    let fail = viz_runtime::bind_table(&source, "c", &table, vec![]).unwrap_err();
    assert_eq!(fail.code, "E_INTERACTION");
    assert!(fail.message.contains("original input slots"));
    table.retained.reverse();
    table.dropped = 1;
    assert_eq!(
        viz_runtime::bind_table(&source, "c", &table, vec![])
            .unwrap_err()
            .code,
        "E_INTERACTION"
    );
}

#[test]
fn layout_rejects_forged_key_schemas_and_noncanonical_integer_strings() {
    let chart = bind(
        KEY_CHART,
        "c",
        &[json!([0, 0, 1]), json!([1, 1, 2])],
        vec![],
    )
    .unwrap();
    let encoded = to_value(chart).unwrap();
    let check = |value| {
        let forged: Chart = serde_json::from_value(value).unwrap();
        assert_eq!(forged.layout(480., 360.).unwrap_err().code, "E_INTERACTION");
        assert_eq!(
            forged
                .layout_with_domains(480., 360., Some([[0., 2.], [0., 2.]]))
                .unwrap_err()
                .code,
            "E_INTERACTION",
        );
    };
    for keys in [
        Value::Null,
        json!({"column":"wrong","kind":"i64","values":["0","1"]}),
        json!({"column":"id","kind":"i64","values":["0"]}),
        json!({"column":"id","kind":"i64","values":["0","1","2"]}),
        json!({"column":"id","kind":"i64","values":["1","1"]}),
        json!({"column":"id","kind":"string","values":["same","same"]}),
    ] {
        let mut changed = encoded.clone();
        changed["selection_keys"] = keys;
        check(changed);
    }
    for spelling in [
        "+1",
        "-0",
        "01",
        "1.0",
        "1e0",
        " 1",
        "9223372036854775808",
        "-9223372036854775809",
    ] {
        let mut changed = encoded.clone();
        changed["selection_keys"]["values"][1] = json!(spelling);
        check(changed);
    }
    let mut no_interaction = encoded.clone();
    no_interaction["interaction"] = Value::Null;
    check(no_interaction);
    let mut no_select = encoded.clone();
    no_select["interaction"]["select"] = json!(false);
    check(no_select);
    let mut misaligned = encoded.clone();
    misaligned["series"][1]["points"]
        .as_array_mut()
        .unwrap()
        .pop();
    check(misaligned);
    let mut invalid_name = encoded;
    invalid_name["interaction"]["key"] = json!("bad name");
    invalid_name["selection_keys"]["column"] = json!("bad name");
    check(invalid_name);
}

#[test]
fn animated_scatter_descriptors_keep_original_keys_and_refuse_forged_shapes() {
    let source = r#"
        chart c(id:i64,x:f64,y:f64) {
            missing gap;
            interact select by id;
            animate update 560 ms smoothstep;
            animate selection 75 ms linear;
            callout "Current" at selection;
            scatter(x,y) when x >= 0.0;
        }
    "#;
    let id = 9_007_199_254_740_993i64;
    let rows = [
        json!([id, 2, 3]),
        json!([i64::MIN, -1, 5]),
        json!([i64::MAX, 1, null]),
    ];
    let chart = bind(source, "c", &rows, vec![]).unwrap();
    let descriptor = to_value(&chart).unwrap();
    assert_eq!(
        descriptor["interaction"]["update"],
        json!({"duration_ms":560,"easing":"smoothstep"})
    );
    assert_eq!(
        descriptor["interaction"]["animation"],
        json!({"duration_ms":75,"easing":"linear"})
    );
    assert_eq!(chart.series[0].points.len(), rows.len());
    assert_eq!(chart.series[0].points[1..], [None, None]);
    let restored: Chart = serde_json::from_value(descriptor.clone()).unwrap();
    assert_eq!(
        visible_keys(&restored),
        [(0, id.to_string())].into_iter().collect()
    );
    assert_eq!(
        descriptor["selection_keys"]["values"],
        json!([id.to_string(), i64::MIN.to_string(), i64::MAX.to_string()])
    );

    let assert_refused = |descriptor| {
        let forged: Chart = serde_json::from_value(descriptor).unwrap();
        assert_eq!(forged.layout(480., 360.).unwrap_err().code, "E_INTERACTION");
    };
    let mut wrong_kind = descriptor.clone();
    wrong_kind["kind"] = json!("line");
    assert_refused(wrong_kind);
    let mut no_keys = descriptor.clone();
    no_keys["selection_keys"] = Value::Null;
    assert_refused(no_keys);
    let mut invalid_duration = descriptor.clone();
    invalid_duration["interaction"]["update"]["duration_ms"] = json!(0);
    assert_refused(invalid_duration);
    let mut fixed = descriptor.clone();
    fixed["interaction"]["callouts"] =
        json!([{"label":"Fixed","anchor":{"kind":"mark","series":0,"index":0}}]);
    assert_refused(fixed);
    let mut multiple = descriptor.clone();
    multiple["series"]
        .as_array_mut()
        .unwrap()
        .push(descriptor["series"][0].clone());
    assert_refused(multiple);

    let duplicate = [rows[0].clone(), json!([id, 1, null])];
    assert_eq!(
        bind(source, "c", &duplicate, vec![]).unwrap_err().code,
        "E_INTERACTION"
    );
}

const TIMELINE: &str = r#"
chart c(elapsed:f64,y:f64) {
    missing gap;
    interact select;
    animate timeline by elapsed every 1000 ms;
    callout "Initial" at mark(0, 0);
    callout "Current" at selection;
    line(elapsed,y) when y >= 0.0;
}
"#;

#[test]
fn timeline_roundtrip_keeps_gaps_without_keyframe_marks() {
    let rows = [
        json!([0.25, 4.]),
        json!({"elapsed":1.75,"y":null}),
        json!([3., -1.]),
        json!([7., 8.]),
        json!([12., 9.]),
    ];
    for source in [TIMELINE.to_owned(), TIMELINE.replace("line(", "scatter(")] {
        let chart = bind(&source, "c", &rows, vec![]).unwrap();
        let encoded = to_value(&chart).unwrap();
        assert_eq!(
            encoded["interaction"]["timeline"],
            json!({"column":"elapsed","period_ms":1000})
        );
        assert_eq!(encoded["frame_times"], json!([0.25, 1.75, 3., 7., 12.]));
        assert_eq!(chart.series[0].points[1..=2], [None, None]);

        let restored: Chart = serde_json::from_value(encoded).unwrap();
        assert_eq!(
            to_value(restored.timeline_summary().unwrap()).unwrap(),
            json!({"period_ms":1000,"frames":5,"gaps":2,"duration":11.75})
        );
        let scene = restored.layout(480., 360.).unwrap();
        assert_eq!(
            scene.hits.iter().map(|hit| hit.index).collect::<Vec<_>>(),
            [0, 3, 4]
        );
        assert_eq!(scene.callouts.len(), 1);
        assert_eq!(scene.callouts[0].label, "Initial");
    }

    for period in [16, 60_000] {
        let chart = bind(
            &TIMELINE.replace("1000", &period.to_string()),
            "c",
            &[rows[0].clone()],
            vec![],
        )
        .unwrap();
        let summary = chart.timeline_summary().unwrap().unwrap();
        assert_eq!(
            (summary.period_ms, summary.frames, summary.duration),
            (period, 1, 0.)
        );
    }
    let ordinary = bind(SOURCE, "c", &[json!([0., 0.]), json!([1., 1.])], vec![]).unwrap();
    assert!(to_value(ordinary).unwrap().get("frame_times").is_none());
}

#[test]
fn timeline_rejects_missing_or_unordered_times_and_lost_slots() {
    let valid = json!([0., 4.]);
    for invalid in [
        Value::Null,
        json!([null, 5.]),
        json!([-0.0, null]),
        json!([-1., 5.]),
    ] {
        let error = bind(TIMELINE, "c", &[valid.clone(), invalid], vec![]).unwrap_err();
        assert_eq!(error.code, "E_INTERACTION");
        assert_eq!(
            error.details.as_deref(),
            Some(&json!({"row":1,"column":"elapsed"}))
        );
    }
    let error = bind(TIMELINE, "c", &[], vec![]).unwrap_err();
    assert_eq!(error.code, "E_INTERACTION");
    let program = viz_lang_compiler::parse(TIMELINE).unwrap();
    let table =
        viz_lang_compiler::decode_table(&program["c"], &[valid, json!([1., null])]).unwrap();
    let mut invalid = table.clone();
    invalid.retained.reverse();
    assert!(
        viz_runtime::bind_table(&program, "c", &invalid, vec![])
            .unwrap_err()
            .message
            .contains("original input slot")
    );
    invalid.retained.reverse();
    invalid.dropped = 1;
    assert!(
        viz_runtime::bind_table(&program, "c", &invalid, vec![])
            .unwrap_err()
            .message
            .contains("original input slot")
    );
    let count = viz_runtime::MAX_POINTS + 1;
    invalid = viz_lang_compiler::Table {
        rows: vec![vec![]; count],
        retained: (0..count).collect(),
        ..Default::default()
    };
    assert_eq!(
        viz_runtime::bind_table(&program, "c", &invalid, vec![])
            .unwrap_err()
            .code,
        "E_INTERACTION"
    );
}

#[test]
fn timeline_layout_refuses_forged_time_alignment_and_descriptors() {
    let chart = bind(
        TIMELINE,
        "c",
        &[json!([0., 4.]), json!([1., null]), json!([2., 7.])],
        vec![],
    )
    .unwrap();
    let encoded = to_value(&chart).unwrap();
    for times in [
        Value::Null,
        json!([]),
        json!([0., 2.]),
        json!([0., 1., 3.]),
        json!([-0.0, 1., 2.]),
        json!([0., 0., 2.]),
    ] {
        let mut forged = encoded.clone();
        forged["frame_times"] = times;
        let forged: Chart = serde_json::from_value(forged).unwrap();
        assert_eq!(forged.layout(480., 360.).unwrap_err().code, "E_INTERACTION");
    }
    for period in [0, 15, 60_001] {
        let mut forged = encoded.clone();
        forged["interaction"]["timeline"]["period_ms"] = json!(period);
        let forged: Chart = serde_json::from_value(forged).unwrap();
        assert_eq!(forged.layout(480., 360.).unwrap_err().code, "E_INTERACTION");
    }
    let mut forged = encoded;
    forged["interaction"]["timeline"] = Value::Null;
    let mut forged: Chart = serde_json::from_value(forged).unwrap();
    assert_eq!(forged.layout(480., 360.).unwrap_err().code, "E_INTERACTION");
    forged.interaction = chart.interaction.clone();
    forged.frame_times.as_mut().unwrap()[1] = f64::NAN;
    assert_eq!(forged.layout(480., 360.).unwrap_err().code, "E_INTERACTION");

    let mut program = viz_lang_compiler::parse(TIMELINE).unwrap();
    let table = viz_lang_compiler::decode_table(&program["c"], &[json!([0., 4.])]).unwrap();
    let viz_lang_compiler::Body::Chart(plot) = &mut program.get_mut("c").unwrap().body else {
        unreachable!()
    };
    // y is a valid f64 parameter, but the chart still directly projects elapsed.
    plot.interaction
        .as_mut()
        .unwrap()
        .timeline
        .as_mut()
        .unwrap()
        .column = "y".to_owned();
    assert_eq!(
        viz_runtime::bind_table(&program, "c", &table, vec![])
            .unwrap_err()
            .code,
        "E_INTERACTION"
    );
}
