use viz_lang::{Patch, Store};

#[test]
fn preview_receipt_explains_semantic_edges_and_proposal_does_not_publish() {
    let mut store = Store::open(":memory:").unwrap();
    store
        .init("fn value() -> i64 { 1 } pub fn total() -> i64 { value() + 1 }")
        .unwrap();
    let patch = Patch::put(1, "fn value() -> i64 { 2 }");
    let receipt = store.preview(&patch).unwrap();
    assert_eq!(receipt.committed, None);
    assert!(receipt.semantic_dependencies["total"].contains_key("value"));
    assert_eq!(
        receipt.definition_changes["value"]["before"]["signature"],
        "() -> i64"
    );
    assert_eq!(store.snapshot(None).unwrap().revision, 1);
    assert_eq!(store.proposal(&patch).unwrap().revision, 1);
}

#[test]
fn receipt_names_reused_and_dropped_evidence_and_client_impact() {
    let mut store = Store::open(":memory:").unwrap();
    let initial = store.init("fn value()->i64 {1} pub fn total()->i64 {value()+1} fn spare()->i64 {7} law bound(){total()<10}").unwrap();
    let old = store.snapshot(None).unwrap();
    let receipt = store
        .preview(&Patch::put(1, "fn value()->i64 {2}"))
        .unwrap();
    assert!(
        receipt
            .evidence_dropped
            .contains(&old.facts["value"].check_key)
    );
    assert!(
        receipt
            .evidence_reuse
            .contains(&old.facts["spare"].check_key)
    );
    assert!(
        receipt
            .evidence_dropped
            .contains(&initial.laws["bound"].key)
    );
    assert_eq!(
        receipt.law_evidence_changes["bound"]["before"],
        initial.laws["bound"].key
    );
    assert_ne!(
        receipt.law_evidence_changes["bound"]["after"],
        initial.laws["bound"].key
    );
    assert_eq!(
        receipt.changed_dependencies["total"]["before"]["value"],
        old.facts["value"].id
    );
    assert_eq!(
        receipt.changed_dependencies["total"]["after"]["value"],
        receipt.definition_changes["value"]["after"]["id"]
    );
    assert_eq!(receipt.client_compatibility["total"]["compatible"], true);
    assert_eq!(receipt.client_compatibility["value"]["compatible"], true);
}

#[test]
fn receipts_include_checks_reused_across_many_revisions() {
    let mut store = Store::open(":memory:").unwrap();
    let initial = store
        .init("pub kernel scale(x:f64)->f64 {x*2.0} fn counter()->i64 {0} law always(){true}")
        .unwrap();
    let first = store.snapshot(None).unwrap();
    let stable = &first.facts["scale"].check_key;
    let law = &initial.laws["always"].key;
    let mut expected = initial.evidence_added.clone();
    expected.retain(|key| key != &first.facts["counter"].check_key);
    assert!(
        expected.len() > 3,
        "expected backend validation evidence too"
    );
    for rev in 1..=4 {
        let change = Patch::put(rev, format!("fn counter()->i64 {{{rev}}}"));
        let preview = store.preview(&change).unwrap();
        assert_eq!(preview.evidence_reuse, expected);
        assert!(preview.evidence_reuse.contains(stable));
        assert!(preview.evidence_reuse.contains(law));
        assert_eq!(preview.evidence_dropped.len(), 1);
        assert_eq!(preview.evidence_added.len(), 1);
        let published = store.apply(&change).unwrap();
        assert_eq!(preview.evidence_reuse, published.evidence_reuse);
        assert!(published.law_evidence_changes.is_empty());
    }
    let edit = store
        .preview(&Patch::put(5, "pub kernel scale(x:f64)->f64 {x*3.0}"))
        .unwrap();
    assert!(edit.evidence_dropped.contains(stable));
    assert!(edit.evidence_dropped.len() > 1);
    assert!(
        edit.invalidated_proofs.is_empty(),
        "a runtime-checked kernel has no solver proof to invalidate"
    );
}

#[test]
fn checked_native_reviews_enforce_fixtures_at_one_head_without_cache_writes() {
    use serde_json::{Value, json};
    use std::{fs, path::PathBuf, process::Command};
    use viz_lang::{Mode, VisualRule};

    let example: Value =
        serde_json::from_str(include_str!("../examples/statistics/visual_fixture.json")).unwrap();
    let rule: VisualRule = serde_json::from_value(example["rule"].clone()).unwrap();
    let name = example["rule_name"].as_str().unwrap();
    let source = example["source"].as_str().unwrap();
    let dir = PathBuf::from("target").join(format!("native-fixture-review-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let db = dir.join("review.sqlite");
    let mut store = Store::open(&db).unwrap();
    store.init(source).unwrap();
    let mut requirements = Patch::put(1, "");
    requirements.mode = Mode::Requirements;
    requirements.reason = "Keep exact named station brush membership".into();
    requirements
        .visual_rules
        .insert(name.into(), Some(rule.clone()));
    assert_eq!(store.apply(&requirements).unwrap().committed, Some(2));
    let side = Patch::put(
        2,
        "fn other()->i64{0} chart mirror(x:f64,y:f64){missing reject;scatter(x,y);}",
    );
    assert_eq!(store.apply(&side).unwrap().committed, Some(3));

    let database = rusqlite::Connection::open(&db).unwrap();
    let rows = |table| {
        database
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap()
    };
    const CACHE_TABLES: [&str; 4] = [
        "evidence",
        "revision_evidence",
        "projection_cost",
        "target_cache",
    ];
    let cache_before = CACHE_TABLES.map(rows);

    let safe = Patch::put(2, source.replace("Station readings", "Station trial"));
    let (before, after) = store.checked_proposal(&safe).unwrap();
    assert_eq!((before.revision, after.revision), (3, 3));
    assert!(before.program.contains_key("other"));
    assert!(after.program.contains_key("other"));
    let safe_review = store.review_fixtures(&safe, "station").unwrap();
    assert_eq!(safe_review["head_before"], 3);
    assert_eq!(safe_review["base"], 2);
    assert_eq!(safe_review["status"], "passed");
    assert_eq!(safe_review["fixtures"][name]["rule_id"], rule.identity());
    assert_eq!(safe_review["fixtures"][name]["after"]["status"], "passed");

    let title = viz_lang_compiler::editor::fields(&before.program, &before.facts, "station")
        .unwrap()
        .into_iter()
        .find(|field| field.id == "presentation/title")
        .unwrap();
    let mut guarded = Patch::put(3, "");
    guarded.fields.insert(
        "station".into(),
        vec![viz_lang_compiler::editor::FieldEdit {
            id: title.id,
            hash: title.hash,
            value: json!("Station trial"),
        }],
    );
    guarded.studio = Some(viz_lang::StudioGuard {
        name: "station".into(),
        before: before.facts["station"].id.clone(),
        after: after.facts["station"].id.clone(),
        checker: before.checker.clone(),
        rules: before.chart_rules_id("station"),
        data_id: viz_runtime::expectation::dataset_id(&rule.rows, &rule.categories),
    });
    assert_eq!(
        store.review_fixtures(&guarded, "station").unwrap()["status"],
        "passed"
    );
    let wrong_chart = store.review_fixtures(&guarded, "mirror").unwrap_err();
    assert_eq!(wrong_chart.code, "E_PREVIEW_DATA");
    assert_eq!(wrong_chart.details.unwrap()["expected_chart"], "station");

    let broken = Patch::put(
        3,
        source.replace("line(sample, mv)", "line(sample, mv - 10.0)"),
    );
    let expected = store.preview(&broken).unwrap_err();
    assert_eq!(expected.code, "E_VISUAL");
    assert_eq!(store.proposal(&broken).unwrap_err(), expected);
    assert_eq!(store.checked_proposal(&broken).unwrap_err(), expected);
    let draft = dir.join("break.json");
    fs::write(&draft, serde_json::to_vec(&broken).unwrap()).unwrap();
    let draw = Command::new(env!("CARGO_BIN_EXE_viz"))
        .arg("--db")
        .arg(&db)
        .arg("review")
        .arg(&draft)
        .arg("station")
        .arg(dir.join("missing-data.json"))
        .output()
        .unwrap();
    assert!(!draw.status.success());
    assert!(draw.stdout.is_empty());
    assert_eq!(
        serde_json::from_slice::<Value>(&draw.stderr).unwrap(),
        json!(expected)
    );

    let cli = Command::new(env!("CARGO_BIN_EXE_viz"))
        .arg("--db")
        .arg(&db)
        .arg("review-fixtures")
        .arg(&draft)
        .arg("station")
        .output()
        .unwrap();
    assert!(
        cli.status.success(),
        "{}",
        String::from_utf8_lossy(&cli.stderr)
    );
    let review: Value = serde_json::from_slice(&cli.stdout).unwrap();
    assert_eq!(review["scope"], "named_native_visual_fixtures");
    assert_eq!(review["status"], "failed");
    assert_eq!(review["fixtures"][name]["before"]["status"], "passed");
    assert_eq!(review["fixtures"][name]["after"]["status"], "failed");
    assert_eq!(
        review["fixtures"][name]["after"]["diagnostic"],
        json!(expected)
    );
    assert_eq!(
        review["fixtures"][name]["after"]["diagnostic"]["details"]["name"],
        "selection_slots"
    );
    assert_eq!(
        review["fixtures"][name]["dataset_hash"],
        viz_lang::visual_dataset_hash(&rule.rows, &rule.categories)
    );
    assert!(
        !String::from_utf8(cli.stdout)
            .unwrap()
            .contains("Station readings")
    );
    assert!(review["committed"].is_null());

    let mut weakening = broken.clone();
    weakening.visual_rules.insert(name.into(), None);
    assert_eq!(
        store
            .review_fixtures(&weakening, "station")
            .unwrap_err()
            .code,
        "E_POLICY"
    );
    weakening.mode = Mode::Requirements;
    weakening.reason = "Try changing requirements during review".into();
    assert_eq!(
        store
            .review_fixtures(&weakening, "station")
            .unwrap_err()
            .code,
        "E_POLICY"
    );
    assert_eq!(store.snapshot(None).unwrap().revision, 3);
    assert_eq!(store.snapshot(None).unwrap().rules[name], rule);
    assert_eq!(CACHE_TABLES.map(rows), cache_before);
    drop(database);
    drop(store);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn native_review_reuses_checked_targets_and_only_times_actual_builds() {
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use std::{fs, path::PathBuf, process::Command};

    const PLOT: &str =
        "pub chart plotted(x:f64,y:f64,z:f64) { compute gpu; missing reject; scatter3d(x,y,z); }";
    const PEER: &str =
        "pub chart peer(x:f64,y:f64,z:f64) { compute gpu; missing reject; line3d(x,y,z); }";
    let dir =
        PathBuf::from("target").join(format!("native-artifact-review-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let db = dir.join("review.sqlite");
    let draft = dir.join("draft.json");
    let data = dir.join("data.json");
    // Categories prohibit the resident draw plan, so the compiler and store
    // paths can be exercised without requesting a GPU adapter.
    fs::write(&data, r#"{"rows":[[0,0,0],[1,1,1]],"categories":["test"]}"#).unwrap();
    let mut store = Store::open(&db).unwrap();
    store.init(&(PLOT.to_string() + "\n" + PEER)).unwrap();
    let title = PLOT.replace("missing reject;", "missing reject; title \"Trial\";");
    let connection = rusqlite::Connection::open(&db).unwrap();
    let rows = || -> [i64; 3] {
        ["revision", "evidence", "target_cache"].map(|table| {
            connection
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap()
        })
    };
    let before_rows = rows();

    let invoke = |patch: &Patch, cold| {
        fs::write(&draft, serde_json::to_vec(patch).unwrap()).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_viz"));
        command
            .arg("--db")
            .arg(&db)
            .arg("review")
            .arg(&draft)
            .arg("plotted")
            .arg(&data);
        if cold {
            command.arg("--cold-artifacts");
        }
        command.output().unwrap()
    };
    let parse = |output: std::process::Output| -> Value {
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let result: Value = serde_json::from_slice(&output.stdout).unwrap();
        for lane in ["before", "after"] {
            assert_eq!(result["lanes"][lane]["status"], "unsupported");
            assert!(
                result["lanes"][lane]["compile"]["artifact_bytes"]
                    .as_u64()
                    .unwrap()
                    > 0
            );
            assert_eq!(result["lanes"][lane]["plan"]["resident"], false);
        }
        result
    };

    let unchanged = Patch::put(1, "fn new_helper()->f64 {1.0}");
    let reused = parse(invoke(&unchanged, false));
    assert_eq!(reused["artifact_mode"], "reuse");
    assert_eq!(
        reused["gates"]["candidate"]["target_work"],
        json!({"built":0,"reused":2,"reference":0})
    );
    for lane in ["before", "after"] {
        assert_eq!(reused["lanes"][lane]["compile"]["source"], "sqlite_cache");
        assert!(reused["lanes"][lane]["compile"]["ms"].is_null());
    }
    assert_eq!(
        reused["lanes"]["before"]["compile"]["artifact_key"],
        reused["lanes"]["after"]["compile"]["artifact_key"]
    );
    assert!(reused["comparison"]["compile_ms_delta"].is_null());

    let edit = Patch::put(1, &title);
    let changed = parse(invoke(&edit, false));
    assert_eq!(
        changed["gates"]["candidate"]["target_work"],
        json!({"built":1,"reused":1,"reference":0})
    );
    assert_eq!(
        changed["lanes"]["before"]["compile"]["source"],
        "sqlite_cache"
    );
    assert_eq!(
        changed["lanes"]["after"]["compile"]["source"],
        "candidate_gate_build"
    );
    assert!(changed["lanes"]["after"]["compile"]["ms"].as_f64().unwrap() > 0.0);
    assert_ne!(
        changed["lanes"]["before"]["compile"]["artifact_key"],
        changed["lanes"]["after"]["compile"]["artifact_key"]
    );
    assert!(changed["comparison"]["compile_ms_delta"].is_null());

    let cold = parse(invoke(&edit, true));
    assert_eq!(cold["artifact_mode"], "cold");
    assert_eq!(
        cold["lanes"]["before"]["compile"]["source"],
        "targeted_build"
    );
    assert_eq!(
        cold["lanes"]["after"]["compile"]["source"],
        "candidate_gate_build"
    );
    assert!(cold["comparison"]["compile_ms_delta"].as_f64().is_some());
    for lane in ["before", "after"] {
        assert_eq!(cold["lanes"][lane]["plan"], changed["lanes"][lane]["plan"]);
        assert_eq!(
            cold["lanes"][lane]["compile"]["artifact_key"],
            changed["lanes"][lane]["compile"]["artifact_key"]
        );
    }
    let cold_cached = parse(invoke(&unchanged, true));
    assert_eq!(
        cold_cached["lanes"]["after"]["compile"]["source"],
        "targeted_build"
    );
    assert!(
        cold_cached["comparison"]["compile_ms_delta"]
            .as_f64()
            .is_some()
    );
    assert_eq!(rows(), before_rows);

    connection
        .execute(
            "UPDATE revision SET checker='older-test-checker' WHERE rev=1",
            [],
        )
        .unwrap();
    let stale = store.snapshot(None).unwrap();
    assert!(store.review_artifact(&stale, "plotted", false).is_err());
    let revalidated = parse(invoke(&unchanged, false));
    assert_eq!(
        revalidated["gates"]["baseline"]["checker_revalidated"],
        true
    );
    assert_eq!(
        revalidated["lanes"]["before"]["compile"]["artifact_key"],
        reused["lanes"]["before"]["compile"]["artifact_key"]
    );
    assert_eq!(store.snapshot(None).unwrap().checker, "older-test-checker");

    let key = reused["lanes"]["before"]["compile"]["artifact_key"]
        .as_str()
        .unwrap();
    let peer = store
        .review_artifact(&revalidated_snapshot(&store), "peer", false)
        .unwrap();
    let (foreign_descriptor, foreign_wasm): (String, Vec<u8>) = connection
        .query_row(
            "SELECT descriptor,module FROM target_cache WHERE key=?",
            [&peer.artifact.key],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let failure = |output: std::process::Output, text| {
        assert!(!output.status.success());
        assert!(output.stdout.is_empty());
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["code"], "E_ARTIFACT");
        assert_eq!(error["message"], text);
    };
    connection
        .execute(
            "UPDATE target_cache SET digest='tampered' WHERE key=?",
            [key],
        )
        .unwrap();
    failure(invoke(&unchanged, false), "cached target checksum mismatch");
    let digest = format!(
        "{:x}",
        Sha256::new()
            .chain_update(key)
            .chain_update(&foreign_descriptor)
            .chain_update(&foreign_wasm)
            .finalize()
    );
    connection
        .execute(
            "UPDATE target_cache SET descriptor=?,module=?,digest=? WHERE key=?",
            rusqlite::params![foreign_descriptor, foreign_wasm, digest, key],
        )
        .unwrap();
    failure(
        invoke(&unchanged, false),
        "cached program, shader or checker identity mismatch",
    );
    let rebuilt = parse(invoke(&unchanged, true));
    assert_eq!(
        rebuilt["lanes"]["before"]["compile"]["source"],
        "targeted_build"
    );
    assert_eq!(
        rebuilt["lanes"]["after"]["compile"]["source"],
        "targeted_build"
    );
    assert_eq!(rows(), before_rows);

    use viz_lang::{Mode, architecture::ArchitectureChange};
    let mut requirements = Patch::put(1, "");
    requirements.mode = Mode::Requirements;
    requirements.reason = "Keep chart dependencies in the declared layer".into();
    requirements.architecture = Some(ArchitectureChange::Set(
        serde_json::from_value(json!({
            "groups":{"charts":{"definitions":["plotted","peer"]},"other":{"prefixes":["new_"]}}
        }))
        .unwrap(),
    ));
    assert_eq!(store.apply(&requirements).unwrap().committed, Some(2));
    let prohibited = Patch::put(
        2,
        PLOT.replace("scatter3d(x", "scatter3d(new_helper(x)")
            + "\nfn new_helper(x:f64)->f64 {x+1.0}",
    );
    let expected = store.preview(&prohibited).unwrap_err();
    assert_eq!(expected.code, "E_ARCHITECTURE");
    let files = rows();
    for cold in [false, true] {
        let rejected = invoke(&prohibited, cold);
        assert!(!rejected.status.success());
        assert!(rejected.stdout.is_empty());
        assert_eq!(
            serde_json::from_slice::<Value>(&rejected.stderr).unwrap(),
            json!(expected)
        );
    }
    assert_eq!(rows(), files);

    drop(connection);
    drop(store);
    fs::remove_dir_all(dir).unwrap();
}

fn revalidated_snapshot(store: &Store) -> viz_lang::Snapshot {
    let mut snapshot = store.snapshot(None).unwrap();
    store.review_baseline(&mut snapshot).unwrap();
    snapshot
}
