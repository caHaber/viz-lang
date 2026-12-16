use serde::Deserialize;
use serde_json::json;
use viz_lang::{Mode, Patch, Store, StudioGuard, VisualRule};
use viz_lang_compiler::{editor, hash, verify};

#[derive(Deserialize)]
struct Fixture {
    source: String,
    rule_name: String,
    rule: VisualRule,
}

fn fixture() -> Fixture {
    serde_json::from_str(include_str!("../examples/statistics/visual_fixture.json")).unwrap()
}

fn guarded_edit(store: &Store, fixture: &Fixture, id: &str, value: &str) -> Patch {
    let snapshot = store.snapshot(None).unwrap();
    let chart = &fixture.rule.chart;
    let field = editor::fields(&snapshot.program, &snapshot.facts, chart)
        .unwrap()
        .into_iter()
        .find(|field| field.id == id)
        .unwrap();
    let edits = vec![editor::FieldEdit {
        id: field.id,
        hash: field.hash,
        value: json!(value),
    }];
    let candidate = editor::edit(&snapshot.program, &snapshot.facts, chart, &edits).unwrap();
    let after = verify(&candidate).unwrap().facts[chart].id.clone();
    let mut patch = Patch::put(snapshot.revision, "");
    patch.studio = Some(StudioGuard {
        name: chart.clone(),
        before: snapshot.facts[chart].id.clone(),
        after,
        checker: snapshot.checker.clone(),
        rules: snapshot.chart_rules_id(chart),
        data_id: hash(&(
            "viz-lang-data-1",
            &fixture.rule.rows,
            &fixture.rule.categories,
        )),
    });
    patch.fields.insert(chart.clone(), edits);
    patch
}

#[test]
fn named_fixture_guards_source_rows_gaps_and_axis_range() {
    let fixture = fixture();
    // This identity predates portable rectangle review.
    assert_eq!(
        fixture.rule.identity(),
        "f0f0e3ac9335675f4d8cf347c3cbf8ecdc8a1eed4310a21e66e101f03e0f7a49"
    );
    let mut store = Store::open(":memory:").unwrap();
    store.init(&fixture.source).unwrap();

    let mut requirement = Patch::put(1, "");
    requirement.mode = Mode::Requirements;
    requirement.reason = "Keep the synthetic station fixture reproducible".into();
    requirement
        .visual_rules
        .insert(fixture.rule_name.clone(), Some(fixture.rule.clone()));
    let preview = store.preview(&requirement).unwrap();
    assert_eq!(preview.committed, None);
    let receipt = store.apply(&requirement).unwrap();
    assert_eq!(receipt.committed, Some(2));
    let evidence = &receipt.visual_evidence[&fixture.rule_name];
    assert_eq!(evidence.scope, "finite_fixture");
    assert_eq!(evidence.checks, 7);
    assert_eq!(evidence.viewport, [960, 560]);
    assert_eq!(json!(evidence.scene_frame), "css_pixels");
    assert_eq!(evidence.rows, 5);
    assert_eq!(
        evidence.layout_helper.as_deref(),
        Some(viz_runtime::cartesian_tick_layout_id())
    );
    assert_eq!(
        evidence.layout_helpers["std::viz::axis_fraction"],
        viz_lang_compiler::stdlib::LayoutOp::AxisFraction
            .fact()
            .unwrap()
            .id,
    );
    assert_eq!(
        evidence.layout_helpers["std::viz::cartesian_domain_endpoint"],
        viz_lang_compiler::stdlib::LayoutOp::CartesianDomain
            .fact()
            .unwrap()
            .id,
    );
    assert_eq!(
        evidence.key,
        preview.visual_evidence[&fixture.rule_name].key
    );

    let changes = [
        ("missing", "gap", "retained_rows", json!([0, 1, 2, 3, 4])),
        ("marks/0/when", "sample != 3.0", "gaps", json!([2])),
        ("marks/0/x", "sample + 1.0", "axis_range", json!([1.0, 5.0])),
        ("marks/0/y", "mv - 10.0", "selection_slots", json!([3])),
    ];
    for (field, value, assertion, observed) in changes {
        let patch = guarded_edit(&store, &fixture, field, value);
        let error = store.apply(&patch).unwrap_err();
        assert_eq!(error.code, "E_VISUAL");
        assert_eq!(
            error.definition.as_deref(),
            Some(fixture.rule_name.as_str())
        );
        let details = error.details.unwrap();
        assert_eq!(details["name"], assertion);
        assert_eq!(details["actual"], observed);
        assert_eq!(store.snapshot(None).unwrap().revision, 2);
    }

    let mut weaker = fixture.rule.clone();
    weaker.axis_ranges.clear();
    weaker.gaps.clear();
    weaker.selections.clear();
    let mut attempted_weakening =
        Patch::put(2, fixture.source.replace("sample != 2.0", "sample != 3.0"));
    attempted_weakening
        .visual_rules
        .insert(fixture.rule_name.clone(), Some(weaker));
    assert_eq!(
        store.apply(&attempted_weakening).unwrap_err().code,
        "E_POLICY"
    );

    let edit = guarded_edit(
        &store,
        &fixture,
        "presentation/title",
        "Station readings, synthetic",
    );
    let preview = store.preview(&edit).unwrap();
    assert_eq!(preview.committed, None);
    assert_eq!(store.apply(&edit).unwrap().committed, Some(3));
    let snapshot = store.snapshot(None).unwrap();
    assert_eq!(snapshot.rules[&fixture.rule_name], fixture.rule);
}

#[test]
fn exact_source_positions_detect_which_row_was_dropped() {
    let fixture = fixture();
    let mut store = Store::open(":memory:").unwrap();
    store.init(&fixture.source).unwrap();
    let mut wrong = fixture.rule;
    wrong.retained_rows = Some(vec![0, 1, 3, 4]);
    let mut patch = Patch::put(1, "");
    patch.mode = Mode::Requirements;
    patch.reason = "Exercise a rejected source mapping with the correct retained count".into();
    patch.visual_rules.insert(fixture.rule_name, Some(wrong));
    let error = store.preview(&patch).unwrap_err();
    assert_eq!(error.code, "E_VISUAL");
    let details = error.details.unwrap();
    assert_eq!(details["name"], "retained_rows");
    assert_eq!(details["actual"], json!([0, 2, 3, 4]));
    assert!(store.snapshot(None).unwrap().rules.is_empty());
}

#[test]
fn fixed_numeric_scatter_domains_reject_guarded_edits_that_would_clip_marks() {
    let fixture = Fixture {
        source: r#"chart points(x:f64,y:f64) { missing reject; scatter(x,y) as "points"; }"#.into(),
        rule_name: "fixed_scatter".into(),
        rule: serde_json::from_value(json!({
            "chart": "points", "rows": [[0,0],[1,1]],
            "fixed_domains": {"frame": "chart_xy", "bounds": [[0,1],[0,1]]},
            "axis_ranges": [{"axis": "y", "range": [0,1]}],
            "selections": [{"series": "points", "rectangle": {"frame": "chart_xy", "bounds": [[2,2],[2,2]]}, "slots": []}]
        }))
        .unwrap(),
    };
    let mut store = Store::open(":memory:").unwrap();
    store.init(&fixture.source).unwrap();
    let mut requirement = Patch::put(1, "");
    requirement.mode = Mode::Requirements;
    requirement.reason = "Keep the tested scatter scale fixed".into();
    requirement
        .visual_rules
        .insert(fixture.rule_name.clone(), Some(fixture.rule.clone()));
    assert_eq!(store.apply(&requirement).unwrap().committed, Some(2));
    let outside_domain = guarded_edit(&store, &fixture, "marks/0/y", "y + 1.0");
    let error = store.apply(&outside_domain).unwrap_err();
    assert_eq!(error.code, "E_VISUAL");
    assert_eq!(error.details.unwrap()["name"], "fixed_domains");
    assert_eq!(store.snapshot(None).unwrap().revision, 2);
}

#[test]
fn spatial_hit_extent_is_checked_in_world_coordinates_before_camera_projection() {
    let source = r#"chart points(x:f64,y:f64,z:f64) { missing reject; scatter3d(x,y,z); }"#;
    let program = viz_lang_compiler::parse(source).unwrap();
    let facts = verify(&program).unwrap().facts;
    let rule = |frame: &str, x_max: f64| {
        serde_json::from_value(json!({
            "chart": "points", "rows": [[0,0,0],[1,1,1]],
            "hit_extent": {"frame": frame, "bounds": [[-1,x_max],[-1,1],[-1,1]]}
        }))
        .unwrap()
    };
    let matching = std::collections::BTreeMap::from([("world".into(), rule("world_xyz", 1.0))]);
    let evidence = viz_lang::check_rules(&program, &facts, &matching, &()).unwrap();
    assert_eq!(json!(evidence["world"].scene_frame), "world_xyz");

    for (frame, x_max, assertion) in [
        ("css_pixels", 1.0, "hit_extent_frame"),
        ("world_xyz", 0.5, "hit_extent"),
    ] {
        let rules = std::collections::BTreeMap::from([("world".into(), rule(frame, x_max))]);
        let error = viz_lang::check_rules(&program, &facts, &rules, &()).unwrap_err();
        assert_eq!(error.code, "E_VISUAL");
        assert_eq!(error.details.unwrap()["name"], assertion);
    }
}

#[test]
fn named_camera_fixture_guards_clip_bounds_and_checks_provenance_pin() {
    let fixture: Fixture =
        serde_json::from_str(include_str!("../examples/statistics/camera_fixture.json")).unwrap();
    use std::collections::BTreeMap;
    use viz_runtime::expectation::{FixtureReview, dataset_id, review};

    let dataset_hash = &fixture.rule.provenance.as_ref().unwrap().dataset_hash;
    let mut store = Store::open(":memory:").unwrap();
    store.init(&fixture.source).unwrap();
    let mut patch = Patch::put(1, "");
    patch.mode = Mode::Requirements;
    patch.reason = "Pin a synthetic spatial fixture and its checked camera bounds".into();
    patch
        .visual_rules
        .insert(fixture.rule_name.clone(), Some(fixture.rule.clone()));
    let receipt = store.apply(&patch).unwrap();
    let evidence = &receipt.visual_evidence[&fixture.rule_name];
    assert_eq!(evidence.checks, 2);
    assert_eq!(evidence.scope, "finite_fixture");
    assert_eq!(&evidence.dataset_hash, dataset_hash);
    assert_eq!(json!(evidence.camera_frame), "webgpu_ndc");
    assert_eq!(json!(evidence.provenance)["id"], "synthetic.diagonal.v1");

    let snapshot = store.snapshot(None).unwrap();
    let chart = fixture.rule.chart.as_str();
    let raw = |rule: &VisualRule| {
        serde_json::to_string(&("viz-lang-data-1", &rule.rows, &rule.categories)).unwrap()
    };
    let make_packet = |rule: &VisualRule| {
        viz_lang::fixture_review(
            &BTreeMap::from([(fixture.rule_name.clone(), rule.clone())]),
            chart,
            &dataset_id(&rule.rows, &rule.categories),
            true,
        )
        .unwrap()
    };
    let result = |program: &viz_lang_compiler::Program, rule: &VisualRule| {
        serde_json::to_value(review(program, chart, &raw(rule), &make_packet(rule)).unwrap())
            .unwrap()
    };
    let packet = make_packet(&fixture.rule);
    assert_eq!(
        packet.layout_model.as_deref(),
        Some("viz-lang:reference-layout-fixture@2")
    );
    assert_eq!(
        packet.fixtures[0].expected.provenance,
        fixture.rule.provenance
    );
    let layout = packet.fixtures[0].expected.layout.as_ref().unwrap();
    assert_eq!(layout.viewport, fixture.rule.viewport);
    assert_eq!(layout.camera_hit_extent, fixture.rule.camera_hit_extent);
    assert!(
        !packet.fixtures[0]
            .native_only
            .contains(&"camera_hit_extent".into())
    );
    assert!(
        !packet.fixtures[0]
            .native_only
            .contains(&"provenance".into())
    );
    assert_eq!(
        result(&snapshot.program, &fixture.rule)["fixtures"][0]["status"],
        "passed"
    );
    let portable_error = |program: &viz_lang_compiler::Program,
                          rule: &VisualRule,
                          native: viz_lang_compiler::Diagnostic| {
        let report = result(program, rule);
        assert_eq!(report["fixtures"][0]["status"], "failed");
        assert_eq!(report["fixtures"][0]["diagnostic"], json!(native));
    };

    let outside = guarded_edit(
        &store,
        &fixture,
        "marks/0/x",
        "if x == 0.0 { 0.5 } else { x }",
    );
    let error = store.apply(&outside).unwrap_err();
    assert_eq!(error.code, "E_VISUAL");
    assert_eq!(error.details.as_ref().unwrap()["name"], "camera_hit_extent");
    let candidate = editor::edit(
        &snapshot.program,
        &snapshot.facts,
        chart,
        &outside.fields[chart],
    )
    .unwrap();
    portable_error(&candidate, &fixture.rule, error);

    let planar = viz_lang_compiler::parse(
        &fixture
            .source
            .replace("scatter3d(x, y, z)", "scatter(x, y)"),
    )
    .unwrap();
    let facts = verify(&planar).unwrap().facts;
    let error = viz_lang::check_rules(&planar, &facts, &snapshot.rules, &()).unwrap_err();
    assert_eq!(
        error.details.as_ref().unwrap()["actual"]["frame"],
        "css_pixels"
    );
    portable_error(&planar, &fixture.rule, error);

    let mut stale = fixture.rule.clone();
    stale.rows[1] = json!([0.25, 0.25, 0.0]);
    assert_eq!(
        review(&snapshot.program, chart, &raw(&stale), &packet)
            .unwrap_err()
            .code,
        "E_FIXTURE_REVIEW"
    );
    patch.base = 2;
    patch
        .visual_rules
        .insert(fixture.rule_name.clone(), Some(stale.clone()));
    let error = store.apply(&patch).unwrap_err();
    assert_eq!(
        error.details.as_ref().unwrap()["name"],
        "dataset_provenance_hash"
    );
    portable_error(&snapshot.program, &stale, error);

    let mut unnamed = fixture.rule.clone();
    unnamed.provenance.as_mut().unwrap().id = "not a name".into();
    patch
        .visual_rules
        .insert(fixture.rule_name.clone(), Some(unnamed.clone()));
    let error = store.apply(&patch).unwrap_err();
    assert_eq!(
        error.details.as_ref().unwrap()["name"],
        "dataset_provenance_id"
    );
    portable_error(&snapshot.program, &unnamed, error);

    let mut clipped = fixture.rule.clone();
    clipped.camera_hit_extent.as_mut().unwrap().world_to_clip[3][3] = -1.0;
    patch
        .visual_rules
        .insert(fixture.rule_name.clone(), Some(clipped.clone()));
    let error = store.apply(&patch).unwrap_err();
    assert_eq!(error.details.as_ref().unwrap()["name"], "camera_clip_w");
    portable_error(&snapshot.program, &clipped, error);

    let mut singular = fixture.rule.clone();
    singular.camera_hit_extent.as_mut().unwrap().world_to_clip[3] = [0.0; 4];
    patch
        .visual_rules
        .insert(fixture.rule_name.clone(), Some(singular.clone()));
    let error = store.apply(&patch).unwrap_err();
    assert_eq!(
        error.details.as_ref().unwrap()["actual"],
        "invalid camera assertion"
    );
    portable_error(&snapshot.program, &singular, error);

    let mut malformed_packet = json!(packet);
    malformed_packet["fixtures"][0]["expected"]["layout"]["camera_hit_extent"]["frame"] =
        json!("css_pixels");
    assert!(serde_json::from_value::<FixtureReview>(malformed_packet).is_err());
    assert_eq!(store.snapshot(None).unwrap().revision, 2);
    let title = guarded_edit(
        &store,
        &fixture,
        "presentation/title",
        "Checked camera title",
    );
    let candidate = editor::edit(
        &snapshot.program,
        &snapshot.facts,
        chart,
        &title.fields[chart],
    )
    .unwrap();
    assert_eq!(
        result(&candidate, &fixture.rule)["fixtures"][0]["status"],
        "passed"
    );
    assert_eq!(store.apply(&title).unwrap().committed, Some(3));
    assert_eq!(store.snapshot(None).unwrap().rules, snapshot.rules);
}

#[test]
fn studio_exports_pinned_expectations_and_reviews_a_candidate_without_publishing() {
    use serde_json::Value;
    use std::{fs, path::PathBuf, process::Command};
    use viz_runtime::expectation::{FixtureReview, review};

    let mut fixture = fixture();
    fixture.source = fixture.source.replace(
        "axes \"Sample\", \"Signal (mV)\";",
        "axes \"Sample\", \"Signal\"; units \"sample\", \"mV\";",
    );
    fixture.rule.axis_units = Some(["sample".into(), "mV".into(), String::new()]);
    fixture.rule.units = None;
    fixture.rule.points = serde_json::from_value(json!([{
        "series":"Signal","index":2,"value":[3.0,20.0,0.0],"tolerance":0.5
    }]))
    .unwrap();
    let dir = PathBuf::from("target").join(format!("studio-fixtures-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let db = dir.join("review.sqlite");
    let input = dir.join("data.json");
    fs::write(&input, json!({"rows":fixture.rule.rows}).to_string()).unwrap();
    let mut store = Store::open(&db).unwrap();
    store.init(&fixture.source).unwrap();

    let mut requirements = Patch::put(1, "");
    requirements.mode = Mode::Requirements;
    requirements.reason = "Protect exact observations and fixture scope".into();
    requirements
        .visual_rules
        .insert(fixture.rule_name.clone(), Some(fixture.rule.clone()));
    let mut alternate = fixture.rule.clone();
    alternate.rows[0][1] = json!(12);
    requirements
        .visual_rules
        .insert("alternate".into(), Some(alternate));
    let mut native_only: VisualRule = serde_json::from_value(json!({
        "chart":"station","rows":fixture.rule.rows,"kind":"line"
    }))
    .unwrap();
    requirements
        .visual_rules
        .insert("kind_only".into(), Some(native_only.clone()));
    store.apply(&requirements).unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_viz"))
        .arg("--db")
        .arg(&db)
        .args(["studio-db", "station"])
        .arg(&input)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let studio: Value = serde_json::from_slice(&output.stdout).unwrap();
    let raw = studio["json"].as_str().unwrap();
    let review_json = studio["fixture_review_json"].as_str().unwrap();
    let packet: FixtureReview = serde_json::from_str(review_json).unwrap();
    assert_eq!(packet.data_id, studio["data_id"]);
    assert_eq!(packet.fixtures.len(), 1);
    assert_eq!(packet.fixtures[0].rule_id, fixture.rule.identity());
    assert_eq!(packet.fixtures[0].expected.points, fixture.rule.points);
    assert_eq!(
        packet.fixtures[0].expected.selections,
        fixture.rule.selections
    );
    assert!(
        !packet.fixtures[0]
            .native_only
            .iter()
            .any(|check| check == "selections")
    );
    assert_eq!(
        packet.fixtures[0]
            .expected
            .layout
            .as_ref()
            .unwrap()
            .viewport,
        fixture.rule.viewport
    );
    assert!(
        !packet.fixtures[0]
            .native_only
            .iter()
            .any(|check| check == "hit_extent")
    );
    assert_eq!(packet.unavailable[0].reason, "different_dataset");
    assert_eq!(packet.unavailable[1].reason, "native_only");
    assert!(!review_json.contains("[0,12]"));
    assert_eq!(packet.fixtures[0].name, fixture.rule_name);

    let baseline = store.snapshot(None).unwrap();
    native_only.chart = "different_chart".into();
    let unrelated = std::collections::BTreeMap::from([("other_fixture".into(), native_only)]);
    assert!(viz_lang::fixture_review(&unrelated, "station", &packet.data_id, true).is_none());
    let arrow =
        viz_lang::fixture_review(&baseline.rules, "station", &packet.data_id, false).unwrap();
    assert!(arrow.fixtures.is_empty());
    assert!(
        arrow
            .unavailable
            .iter()
            .all(|fixture| fixture.reason == "non_json_input")
    );

    let checked = |program: &viz_lang_compiler::Program| {
        serde_json::to_value(review(program, "station", raw, &packet).unwrap()).unwrap()
    };
    assert_eq!(
        checked(&baseline.program)["fixtures"][0]["status"],
        "passed"
    );
    let title = guarded_edit(&store, &fixture, "presentation/title", "Safe title");
    let title_candidate = editor::edit(
        &baseline.program,
        &baseline.facts,
        "station",
        &title.fields["station"],
    )
    .unwrap();
    assert_eq!(checked(&title_candidate)["fixtures"][0]["status"], "passed");
    assert!(store.preview(&title).unwrap().committed.is_none());

    for (field, value, assertion) in [
        ("missing", "gap", "retained_rows"),
        ("presentation/units", "\"sample\", \"V\"", "axis_units"),
        (
            "marks/0/x",
            "if sample == 4.0 { sample + 1.0 } else { sample }",
            "axis_range",
        ),
        ("marks/0/when", "sample != 3.0", "gaps"),
        (
            "marks/0/y",
            "if sample == 4.0 { mv + 1.0 } else { mv }",
            "selection_slots",
        ),
        ("marks/0/y", "mv + 1.0", "point"),
    ] {
        let edit = guarded_edit(&store, &fixture, field, value);
        let candidate = editor::edit(
            &baseline.program,
            &baseline.facts,
            "station",
            &edit.fields["station"],
        )
        .unwrap();
        let result = checked(&candidate);
        assert_eq!(result["fixtures"][0]["status"], "failed");
        let portable = &result["fixtures"][0]["diagnostic"]["details"];
        assert_eq!(portable["name"], assertion);
        if assertion == "selection_slots" {
            assert_eq!(portable["expected"], json!(fixture.rule.selections[0]));
            assert_eq!(portable["actual"], json!([2]));
        }
        let native = store.preview(&edit).unwrap_err();
        assert_eq!(native.code, "E_VISUAL");
        assert_eq!(&**native.details.as_ref().unwrap(), portable);
    }

    let mut tampered = packet.clone();
    tampered.fixtures[0].expected.selections[0].slots = vec![2];
    assert_eq!(
        review(&baseline.program, "station", raw, &tampered)
            .unwrap_err()
            .code,
        "E_FIXTURE_REVIEW"
    );
    assert_eq!(
        review(
            &baseline.program,
            "station",
            &raw.replace("[0,10]", "[0,10.0]"),
            &packet
        )
        .unwrap_err()
        .code,
        "E_FIXTURE_REVIEW"
    );
    let mut invalid = packet.fixtures.clone();
    invalid[0].expected.selections[0].rectangle.bounds[0] = [4.0, 2.0];
    let invalid = FixtureReview::new(&packet.chart, &packet.data_id, invalid, Vec::new());
    assert_eq!(
        review(&baseline.program, "station", raw, &invalid)
            .unwrap_err()
            .code,
        "E_FIXTURE_REVIEW"
    );
    let mut invalid_rule = fixture.rule.clone();
    invalid_rule.selections[0].rectangle.bounds[0] = [4.0, 2.0];
    let mut requirements = Patch::put(2, "");
    requirements.mode = Mode::Requirements;
    requirements.reason = "Exercise a reversed chart-space rectangle".into();
    requirements
        .visual_rules
        .insert(fixture.rule_name.clone(), Some(invalid_rule));
    let native_error = store.preview(&requirements).unwrap_err();
    assert_eq!(native_error.code, "E_VISUAL");
    assert_eq!(
        native_error.details.unwrap()["name"],
        "finite numeric assertions"
    );
    assert_eq!(store.snapshot(None).unwrap().revision, 2);
    assert_eq!(store.snapshot(None).unwrap().rules, baseline.rules);
    drop(store);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn portable_layout_pins_cpu_viewport_frame_ranges_and_fixed_domains() {
    use std::collections::BTreeMap;
    use viz_lang::{check_rules, fixture_review};
    use viz_lang_compiler::parse;
    use viz_runtime::expectation::{FixtureReview, HitExtentCheck, dataset_id, review};

    let source = "chart flat(x:f64,y:f64){missing reject; scatter(0.0,y) as \"Signal\";}";
    let rule: VisualRule = serde_json::from_value(json!({
        "chart":"flat","rows":[[0,0],[1,1],[2,2]],"viewport":[640,400],
        "hit_extent":{"frame":"css_pixels","bounds":[[180,490],[0,400],[0,0]]}
    }))
    .unwrap();
    let mut fixed = rule.clone();
    fixed.fixed_domains =
        serde_json::from_value(json!({"frame":"chart_xy","bounds":[[-1,3],[0,2]]})).unwrap();
    fixed.hit_extent.as_mut().unwrap().bounds[0] = [120.0, 250.0];
    fixed.axis_ranges = serde_json::from_value(json!([{"axis":"y","range":[0.0,2.0]}])).unwrap();
    fixed.series_counts.insert("Signal".into(), 3);
    let rules: BTreeMap<String, VisualRule> =
        BTreeMap::from([("extent".into(), rule.clone()), ("fixed".into(), fixed)]);
    let mut store = Store::open(":memory:").unwrap();
    store.init(source).unwrap();
    let mut requirements = Patch::put(1, "");
    requirements.mode = Mode::Requirements;
    requirements.reason = "Pin synthetic hit positions to the finite viewport".into();
    for (name, rule) in &rules {
        requirements
            .visual_rules
            .insert(name.clone(), Some(rule.clone()));
    }
    let receipt = store.apply(&requirements).unwrap();
    let before = store.snapshot(None).unwrap();
    let data = dataset_id(&rule.rows, &rule.categories);
    let raw = serde_json::to_string(&("viz-lang-data-1", &rule.rows, &rule.categories)).unwrap();
    let packet = fixture_review(&rules, "flat", &data, true).unwrap();
    assert_eq!(
        packet.layout_model.as_deref(),
        Some("viz-lang:reference-layout-fixture@1")
    );
    let expected = packet.fixtures[0].expected.layout.as_ref().unwrap();
    assert_eq!(expected.viewport, [640, 400]);
    assert_eq!(expected.hit_extent, rule.hit_extent);
    assert_eq!(packet.fixtures[0].rule_id, rule.identity());
    assert_eq!(
        receipt.visual_evidence["extent"].viewport,
        expected.viewport
    );
    let fixed = packet.fixtures[1].expected.layout.as_ref().unwrap();
    assert_eq!(fixed.fixed_domains, rules["fixed"].fixed_domains);
    assert_eq!(fixed.axis_ranges, rules["fixed"].axis_ranges);
    assert!(packet.fixtures[1].native_only.is_empty());

    let mut legacy = packet.fixtures[..1].to_vec();
    legacy[0].expected.layout = None;
    legacy[0].expected.hit_extent = Some(HitExtentCheck {
        viewport: expected.viewport,
        extent: expected.hit_extent.clone().unwrap(),
    });
    let legacy = FixtureReview::new("flat", &data, legacy, Vec::new());
    assert!(legacy.layout_model.is_none());
    let legacy =
        serde_json::to_value(review(&before.program, "flat", &raw, &legacy).unwrap()).unwrap();
    assert_eq!(legacy["fixtures"][0]["status"], "passed");

    let evaluate = |p: &viz_lang_compiler::Program| {
        serde_json::to_value(review(p, "flat", &raw, &packet).unwrap()).unwrap()
    };
    assert_eq!(evaluate(&before.program)["fixtures"][0]["status"], "passed");
    assert_eq!(evaluate(&before.program)["fixtures"][1]["status"], "passed");
    for (definition, expected_code, expected_assertion) in [
        (
            source.replace("scatter(0.0,y)", "scatter(x,y)"),
            "E_VISUAL",
            Some("hit_extent"),
        ),
        (
            source.replace("scatter(0.0,y)", "scatter3d(0.0,y,0.0)"),
            "E_VISUAL",
            Some("hit_extent_frame"),
        ),
        (
            source.replace("as \"Signal\";", "as \"Signal\" when false;"),
            "E_LAYOUT",
            None,
        ),
    ] {
        let program = parse(&definition).unwrap();
        let facts = verify(&program).unwrap().facts;
        let native = check_rules(&program, &facts, &rules, &()).unwrap_err();
        let browser = evaluate(&program);
        let diagnostic = &browser["fixtures"][0]["diagnostic"];
        assert_eq!(diagnostic["code"], expected_code);
        assert_eq!(diagnostic["details"]["name"].as_str(), expected_assertion);
        assert_eq!(diagnostic, &json!(native));
    }
    for definition in [
        source.replace("scatter(0.0,y)", "scatter(x + 3.0,y)"),
        source.replace("scatter(0.0,y)", "scatter3d(0.0,y,0.0)"),
    ] {
        let program = parse(&definition).unwrap();
        let facts = verify(&program).unwrap().facts;
        let fixed_only = BTreeMap::from([("fixed".into(), rules["fixed"].clone())]);
        let native = check_rules(&program, &facts, &fixed_only, &()).unwrap_err();
        let browser = evaluate(&program);
        assert_eq!(browser["fixtures"][1]["diagnostic"], json!(native));
        assert_eq!(
            browser["fixtures"][1]["diagnostic"]["details"]["name"],
            "fixed_domains"
        );
    }
    let moved = Patch::put(2, source.replace("scatter(0.0,y)", "scatter(x,y)"));
    assert_eq!(store.preview(&moved).unwrap_err().code, "E_VISUAL");
    assert_eq!(store.snapshot(None).unwrap().revision, 2);

    let mut altered = packet.clone();
    altered.fixtures[0]
        .expected
        .layout
        .as_mut()
        .unwrap()
        .viewport[0] = 641;
    assert_eq!(
        review(&before.program, "flat", &raw, &altered)
            .unwrap_err()
            .code,
        "E_FIXTURE_REVIEW"
    );
    for (viewport, bounds) in [
        ([0, 400], [[180.0, 490.0], [0.0, 400.0], [0.0, 0.0]]),
        ([640, 400], [[490.0, 180.0], [0.0, 400.0], [0.0, 0.0]]),
    ] {
        let mut invalid = packet.fixtures.clone();
        let layout = invalid[0].expected.layout.as_mut().unwrap();
        layout.viewport = viewport;
        layout.hit_extent.as_mut().unwrap().bounds = bounds;
        let invalid = FixtureReview::new("flat", &data, invalid, Vec::new());
        assert_eq!(
            review(&before.program, "flat", &raw, &invalid)
                .unwrap_err()
                .code,
            "E_FIXTURE_REVIEW"
        );
    }
    let mut invalid = packet.fixtures.clone();
    invalid[1]
        .expected
        .layout
        .as_mut()
        .unwrap()
        .fixed_domains
        .as_mut()
        .unwrap()
        .bounds[0] = [1.0, 1.0];
    let invalid = FixtureReview::new("flat", &data, invalid, Vec::new());
    assert_eq!(
        review(&before.program, "flat", &raw, &invalid)
            .unwrap_err()
            .code,
        "E_FIXTURE_REVIEW"
    );
}
