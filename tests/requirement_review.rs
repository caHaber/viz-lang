use serde_json::{Value, json};
use std::{fs, process::Command};
use viz_lang::{Mode, Patch, Store, VisualRule, visual_dataset_hash};

const SOURCE: &str = "
chart trace(x:f64, y:f64) { missing reject; line(x,y); }
chart other(x:f64, y:f64) { missing reject; scatter(x,y); }
";

fn fixture(chart: &str) -> VisualRule {
    serde_json::from_value(json!({
        "chart":chart, "rows":[[-0.0, 0], [1, 1]], "missing":"reject", "dropped_rows":0
    }))
    .unwrap()
}

fn requirement(base: i64, name: &str, fixture: Option<VisualRule>) -> Patch {
    let mut patch = Patch::put(base, "");
    patch.mode = Mode::Requirements;
    patch.reason = "Review the observed reference rows and required missing policy".into();
    patch.visual_rules.insert(name.into(), fixture);
    patch
}

#[test]
fn reports_exact_scope_changes_and_checks_both_fixtures() {
    let mut store = Store::open(":memory:").unwrap();
    store.init(SOURCE).unwrap();
    let old = fixture("trace");
    let mut initial = requirement(1, "line", Some(old.clone()));
    initial
        .visual_rules
        .insert("retire".into(), Some(old.clone()));
    initial
        .visual_rules
        .insert("other".into(), Some(fixture("other")));
    store.apply(&initial).unwrap();

    let mut new = old.clone();
    new.rows[0][0] = json!(0.0);
    new.viewport = [320, 240];
    new.missing = None;
    new.kind = Some(viz_lang_compiler::Kind::Line);
    new.dropped_rows = Some(1);
    let mut proposal = requirement(2, "line", Some(new.clone()));
    proposal.visual_rules.insert("retire".into(), None);
    let mut empty = fixture("trace");
    empty.retained_rows = Some(vec![]);
    proposal.visual_rules.insert("empty".into(), Some(empty));

    let before = store.snapshot(None).unwrap();
    let history = store.history().unwrap();
    let review = store.review_requirements(&proposal, "trace").unwrap();
    assert_eq!(review["format"], "viz-lang:requirement-review@1");
    assert_eq!(review["status"], "failed");
    assert_eq!(review["base"], 2);
    assert_eq!(review["definition"]["id"], before.facts["trace"].id);
    assert_eq!(
        review["definition"]["check_key"],
        before.facts["trace"].check_key
    );
    assert_eq!(review["rules"]["before"], before.chart_rules_id("trace"));
    assert_ne!(review["rules"]["before"], review["rules"]["after"]);
    assert!(review["committed"].is_null());

    let fixtures = &review["fixtures"];
    assert!(fixtures.get("other").is_none());
    let changed = &fixtures["line"];
    assert_eq!(changed["change"], "changed");
    assert_eq!(changed["before"]["status"], "passed");
    assert_eq!(changed["after"]["status"], "failed");
    assert_eq!(changed["after"]["diagnostic"]["code"], "E_VISUAL");
    assert_eq!(
        changed["after"]["diagnostic"]["details"],
        json!({"name":"dropped_rows","expected":1,"actual":0})
    );
    assert_eq!(changed["before"]["rule_id"], old.identity());
    assert_eq!(changed["after"]["rule_id"], new.identity());
    assert_eq!(
        changed["before"]["dataset_hash"],
        visual_dataset_hash(&old.rows, &old.categories)
    );
    assert_eq!(
        changed["after"]["dataset_hash"],
        visual_dataset_hash(&new.rows, &new.categories)
    );
    assert_ne!(
        changed["before"]["dataset_hash"],
        changed["after"]["dataset_hash"]
    );
    assert_eq!(changed["after"]["viewport"], json!([320, 240]));
    assert_eq!(changed["after"]["rows"], 2);
    assert_eq!(
        changed["assertion_changes"],
        json!({
            "dropped_rows":{"change":"changed","before":0,"after":1},
            "kind":{"change":"added","before":null,"after":"line"},
            "missing":{"change":"removed","before":"reject","after":null}
        })
    );
    assert_eq!(fixtures["retire"]["change"], "removed");
    assert_eq!(fixtures["retire"]["before"]["status"], "passed");
    assert_eq!(fixtures["retire"]["after"]["status"], "absent");
    assert_eq!(fixtures["empty"]["change"], "added");
    assert_eq!(fixtures["empty"]["before"]["status"], "absent");
    assert_eq!(
        fixtures["empty"]["assertion_changes"]["retained_rows"]["after"],
        json!([])
    );
    assert_eq!(store.apply(&proposal).unwrap_err().code, "E_VISUAL");
    assert_eq!(store.history().unwrap(), history);
}

#[test]
fn refuses_mixed_unrelated_empty_and_stale_changes() {
    let mut store = Store::open(":memory:").unwrap();
    store.init(SOURCE).unwrap();
    let proposal = requirement(1, "line", Some(fixture("trace")));
    let mut mixed = proposal.clone();
    mixed.put = "fn smuggled()->i64 { 1 }".into();
    let error = store.review_requirements(&mixed, "trace").unwrap_err();
    assert_eq!(error.code, "E_POLICY");
    assert_eq!(error.details.unwrap()["conflicting_fields"], json!(["put"]));
    let mut unrelated = proposal.clone();
    unrelated.read.insert("other".into());
    assert_eq!(
        store
            .review_requirements(&unrelated, "trace")
            .unwrap_err()
            .code,
        "E_POLICY"
    );
    let mut blank = proposal.clone();
    blank.reason = "  \n ".into();
    assert_eq!(
        store.review_requirements(&blank, "trace").unwrap_err().code,
        "E_REASON"
    );
    let mut implementation = proposal.clone();
    implementation.mode = Mode::Implementation;
    assert_eq!(
        store
            .review_requirements(&implementation, "trace")
            .unwrap_err()
            .code,
        "E_POLICY"
    );
    assert_eq!(
        store
            .review_requirements(&proposal, "other")
            .unwrap_err()
            .code,
        "E_POLICY"
    );
    assert_eq!(
        store
            .review_requirements(&requirement(1, "absent", None), "trace")
            .unwrap_err()
            .code,
        "E_PATCH"
    );

    let accepted = store.review_requirements(&proposal, "trace").unwrap();
    let competing = requirement(1, "different", Some(fixture("trace")));
    assert_eq!(
        store.review_requirements(&competing, "trace").unwrap()["status"],
        "passed"
    );
    assert_eq!(store.preview(&proposal).unwrap().committed, None);
    assert_eq!(store.apply(&proposal).unwrap().committed, Some(2));
    assert_eq!(
        accepted["rules"]["after"],
        store.snapshot(None).unwrap().chart_rules_id("trace")
    );
    let moved_rule = requirement(2, "line", Some(fixture("other")));
    assert_eq!(
        store
            .review_requirements(&moved_rule, "other")
            .unwrap_err()
            .code,
        "E_POLICY"
    );
    let unchanged = requirement(2, "line", Some(fixture("trace")));
    assert_eq!(
        store
            .review_requirements(&unchanged, "trace")
            .unwrap_err()
            .code,
        "E_PATCH"
    );
    assert_eq!(
        store
            .review_requirements(&competing, "trace")
            .unwrap_err()
            .code,
        "E_STALE"
    );
    assert_eq!(store.apply(&competing).unwrap_err().code, "E_STALE");
    assert_eq!(store.snapshot(None).unwrap().revision, 2);
}

#[test]
fn cli_keeps_review_out_of_history_and_evidence() {
    let dir = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!("requirement-review-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let db = dir.join("review.sqlite");
    let path = dir.join("requirements.json");
    let mut store = Store::open(&db).unwrap();
    store.init(SOURCE).unwrap();
    let proposal = requirement(1, "line", Some(fixture("trace")));
    fs::write(&path, serde_json::to_vec(&proposal).unwrap()).unwrap();

    let database = rusqlite::Connection::open(&db).unwrap();
    let evidence_counts = || {
        [
            "evidence",
            "revision_evidence",
            "projection_cost",
            "target_cache",
        ]
        .map(|table| {
            database
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |row| {
                    row.get::<_, i64>(0)
                })
                .unwrap()
        })
    };
    let history = store.history().unwrap();
    let counts = evidence_counts();
    let output = Command::new(env!("CARGO_BIN_EXE_viz"))
        .arg("--db")
        .arg(&db)
        .arg("review-requirements")
        .arg(&path)
        .arg("trace")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report,
        Store::open_read_only(&db)
            .unwrap()
            .review_requirements(&proposal, "trace")
            .unwrap()
    );
    assert_eq!(store.history().unwrap(), history);
    assert_eq!(evidence_counts(), counts);
    assert!(store.snapshot(None).unwrap().rules.is_empty());

    // Simulate a store last checked by an older compiler.
    database
        .execute(
            "UPDATE revision SET checker = 'old-checker' WHERE rev = 1",
            [],
        )
        .unwrap();
    let stale = Store::open_read_only(&db)
        .unwrap()
        .review_requirements(&proposal, "trace")
        .unwrap_err();
    assert_eq!(stale.code, "E_STALE");
    assert_eq!(evidence_counts(), counts);
    drop(database);
    drop(store);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn typed_assertion_batches_share_pins_and_validate_the_final_bounds() {
    use viz_runtime::expectation::{Expectations, fields};

    let original: Expectations = serde_json::from_value(json!({
        "layout":{"viewport":[640,480], "axis_ranges":[{"axis":"x","range":[-0.0,1.0],"tolerance":0.0}]},
        "points":[{"series":"Signal","index":0,"value":[1,2,0],"tolerance":0.1}]
    }))
    .unwrap();
    let descriptors = fields::describe(&original, "stored-rule");
    let make_edit = |id, value| {
        let field = descriptors.iter().find(|field| field.id == id).unwrap();
        fields::AssertionEdit {
            id: field.id.clone(),
            hash: field.hash.clone(),
            value,
        }
    };
    assert_eq!(
        descriptors
            .iter()
            .find(|f| f.id == "points/0/tolerance")
            .unwrap()
            .min,
        Some(0.0)
    );
    let low = make_edit("axis_ranges/0/low", 2.0);
    let high = make_edit("axis_ranges/0/high", 3.0);
    let mut forward = original.clone();
    let mut reversed = original.clone();
    fields::edit(&mut forward, "stored-rule", &[low.clone(), high.clone()]).unwrap();
    fields::edit(&mut reversed, "stored-rule", &[high, low.clone()]).unwrap();
    assert_eq!(forward, reversed);
    assert_eq!(
        forward.layout.as_ref().unwrap().axis_ranges[0].range,
        [2.0, 3.0]
    );
    assert_eq!(forward.points, original.points);

    let mut untouched = original.clone();
    for invalid in [
        vec![],
        vec![low.clone()],
        vec![low.clone(), low.clone()],
        vec![make_edit("points/0/tolerance", -1.0)],
        vec![make_edit("points/0/tolerance", 0.1)],
        vec![make_edit("points/0/tolerance", f64::INFINITY)],
    ] {
        assert_eq!(
            fields::edit(&mut untouched, "stored-rule", &invalid)
                .unwrap_err()
                .code,
            "E_ASSERTION_EDIT"
        );
        assert_eq!(untouched, original);
    }
    assert_eq!(
        fields::edit(&mut untouched, "changed-rule", &[low])
            .unwrap_err()
            .code,
        "E_STALE"
    );
    assert_eq!(
        untouched.layout.as_ref().unwrap().axis_ranges[0].range[0].to_bits(),
        (-0.0_f64).to_bits()
    );
}

#[test]
fn typed_assertion_patch_preserves_exact_input_and_native_assertions() {
    use viz_runtime::expectation::{dataset_id, fields};

    let mut store = Store::open(":memory:").unwrap();
    store.init("pub chart station(x:i64,y:f64){missing reject; scatter(if x==9007199254740993 {1.0} else {2.0}, y) as \"Signal\";}").unwrap();
    let rule: VisualRule = serde_json::from_str(
        r#"{
        "chart":"station",
        "rows":[[9007199254740993,-0.0],[-9007199254740993,2.0]],
        "kind":"scatter",
        "dropped_rows":0,
        "points":[{"series":"Signal","index":0,"value":[1.125,0.0,0.0],"tolerance":0.25}]
    }"#,
    )
    .unwrap();
    store
        .apply(&requirement(1, "signal", Some(rule.clone())))
        .unwrap();
    let snapshot = store.snapshot(None).unwrap();
    let pinned = dataset_id(&rule.rows, &rule.categories);
    let packet = viz_lang::fixture_review(&snapshot.rules, "station", &pinned, true).unwrap();
    let fixture = &packet.fixtures[0];
    let field = &fields::describe(&fixture.expected, &fixture.rule_id)[0];
    assert_eq!(field.id, "points/0/tolerance");
    let descriptor = store.requirement_fields("station", "signal").unwrap();
    assert_eq!(descriptor["base"], 2);
    assert_eq!(descriptor["fields"][0], json!(field));
    assert!(!descriptor.to_string().contains("9007199254740993"));
    assert_eq!(
        store
            .requirement_fields("station", "other")
            .unwrap_err()
            .code,
        "E_FIXTURE"
    );
    assert_eq!(
        store
            .requirement_fields("absent", "signal")
            .unwrap_err()
            .code,
        "E_CHART"
    );
    let make_patch = |value| -> Patch {
        serde_json::from_value(json!({
            "base":2,"mode":"requirements","reason":"Tighten the audited point tolerance",
            "assertion_edits":{
                "chart":"station","before":snapshot.facts["station"].id,"checker":snapshot.checker,
                "rules":snapshot.chart_rules_id("station"),"data_id":pinned,"fixture":"signal",
                "rule_id":fixture.rule_id,"edits":[{"id":field.id,"hash":field.hash,"value":value}]
            }
        }))
        .unwrap()
    };

    let mut agent = descriptor["assertion_edits"].clone();
    agent["edits"] = json!([{"id": field.id, "hash":field.hash, "value": 0.01}]);
    let failing = make_patch(0.01);
    assert_eq!(agent, json!(failing.assertion_edits));
    let failed_review = store.review_requirements(&failing, "station").unwrap();
    assert_eq!(
        failed_review["fixtures"]["signal"]["before"]["status"],
        "passed"
    );
    assert_eq!(
        failed_review["fixtures"]["signal"]["after"]["status"],
        "failed"
    );
    assert_eq!(store.apply(&failing).unwrap_err().code, "E_VISUAL");

    let mut wrong_data = make_patch(0.2);
    let mut rounded = rule.rows.clone();
    rounded[0][0] = json!(9007199254740992_i64);
    wrong_data.assertion_edits.as_mut().unwrap().data_id = dataset_id(&rounded, &rule.categories);
    assert_eq!(
        store
            .review_requirements(&wrong_data, "station")
            .unwrap_err()
            .code,
        "E_STALE"
    );
    assert_eq!(store.preview(&wrong_data).unwrap_err().code, "E_STALE");
    let mut mixed = make_patch(0.2);
    mixed.visual_rules.insert("signal".into(), None);
    assert_eq!(store.preview(&mixed).unwrap_err().code, "E_POLICY");
    assert_eq!(store.snapshot(None).unwrap().revision, 2);

    let passing = make_patch(0.2);
    let review = store.review_requirements(&passing, "station").unwrap();
    assert_eq!(review["status"], "passed");
    let result = &review["fixtures"]["signal"];
    assert_eq!(
        result["before"]["dataset_hash"],
        result["after"]["dataset_hash"]
    );
    assert_eq!(store.preview(&passing).unwrap().committed, None);
    assert_eq!(store.apply(&passing).unwrap().committed, Some(3));
    let published = store.snapshot(None).unwrap();
    assert_eq!(
        review["rules"]["after"],
        published.chart_rules_id("station")
    );
    let mut wanted = rule.clone();
    wanted.points[0].tolerance = 0.2;
    assert_eq!(published.rules["signal"].identity(), wanted.identity());
    assert_eq!(published.facts["station"], snapshot.facts["station"]);
    assert_eq!(
        published.rules["signal"].rows[0][0].as_i64(),
        Some(9007199254740993)
    );
    assert_eq!(
        published.rules["signal"].rows[0][1]
            .as_f64()
            .unwrap()
            .to_bits(),
        (-0.0_f64).to_bits()
    );

    let mut stale = passing;
    stale.base = 3;
    let guard = stale.assertion_edits.as_mut().unwrap();
    guard.rules = published.chart_rules_id("station");
    guard.rule_id = wanted.identity();
    let descriptor = viz_lang::fixture_review(&published.rules, "station", &pinned, true).unwrap();
    let current = &descriptor.fixtures[0];
    guard.edits = vec![fields::AssertionEdit {
        id: field.id.clone(),
        hash: fields::describe(&current.expected, &current.rule_id)[0]
            .hash
            .clone(),
        value: 0.3,
    }];
    assert_eq!(
        store.review_requirements(&stale, "station").unwrap()["status"],
        "passed"
    );
    store
        .apply(&Patch::put(3, "fn unrelated()->i64 {1}"))
        .unwrap();
    assert_eq!(
        store
            .review_requirements(&stale, "station")
            .unwrap_err()
            .code,
        "E_STALE"
    );
    assert_eq!(store.apply(&stale).unwrap_err().code, "E_STALE");
    assert_eq!(store.snapshot(None).unwrap().revision, 4);
}
