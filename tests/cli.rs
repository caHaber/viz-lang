use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Child, Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Workspace(PathBuf);
impl Workspace {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "viz-lang-cli-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn spawn(&self, args: &[&str], stdin: &str) -> Child {
        let mut child = Command::new(env!("CARGO_BIN_EXE_viz"))
            .current_dir(&self.0)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child
    }
    fn output(&self, args: &[&str], stdin: &str) -> Output {
        self.spawn(args, stdin).wait_with_output().unwrap()
    }
    fn ok(&self, args: &[&str], stdin: &str) -> Value {
        let out = self.output(args, stdin);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(out.stderr.is_empty());
        serde_json::from_slice(&out.stdout).unwrap()
    }
    fn error(&self, args: &[&str], stdin: &str) -> Value {
        let out = self.output(args, stdin);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        serde_json::from_slice(&out.stderr).unwrap()
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn mixed_project_workflow() {
    let w = Workspace::new();
    let file = include_str!("../examples/migration/pricing.viz");
    assert_eq!(
        w.ok(&["run", "-", "price", "[127,true]"], file),
        json!({"Ok":115})
    );
    assert_eq!(
        w.error(&["run", "-", "invoice_total", "[\"{}\",true]"], file)["code"],
        "E_EFFECT"
    );
    assert_eq!(
        w.ok(&["check", "-"], file)["laws"]["invoice_policy"]["cases"],
        406
    );
    assert_eq!(w.ok(&["init", "-"], file)["committed"], 1);
    assert_eq!(
        w.ok(&["list", "(i64, bool) -> i64"], "")["definitions"][0]["name"],
        "discount"
    );
    assert_eq!(
        w.ok(&["callers", "discount"], "")["laws"],
        json!(["invoice_policy", "round_discount_down"])
    );
    assert_eq!(w.ok(&["eval", "discount", "[127,true]"], ""), 12);
    assert_eq!(w.ok(&["show", "invoice_total"], "")["fact"]["opaque"], true);
    let patch = r#"{"base":1,"rename":{"price":"charge"}}"#;
    assert_eq!(w.ok(&["preview", "-"], patch)["committed"], Value::Null);
    assert_eq!(w.ok(&["apply", "-"], patch)["committed"], 2);
    assert_eq!(w.ok(&["history"], "").as_array().unwrap().len(), 2);
    assert_eq!(
        w.ok(&["diff", "1"], "")["affected"],
        json!(["charge", "price"])
    );
    assert_eq!(w.ok(&["show", "price", "1"], "")["revision"], 1);
    assert_eq!(w.error(&["show", "price"], "")["code"], "E_UNKNOWN");
    assert_eq!(w.ok(&["verify"], "")["revision"], 2);
    let export = String::from_utf8(w.output(&["export"], "").stdout).unwrap();
    assert!(export.contains("charge("));
    assert_eq!(
        w.ok(&["import", "2", "-"], &export)["committed"],
        Value::Null
    );
    assert_eq!(
        w.error(&["apply", "-"], r#"{"base":2,"puts":"bad"}"#)["code"],
        "E_JSON"
    );
}

#[test]
fn independent_processes_can_publish_from_one_snapshot() {
    let w = Workspace::new();
    w.ok(&["init", "-"], "fn base() -> i64 { 2 }");
    let agents: Vec<_> = (0..24)
        .map(|i| {
            let p = json!({"base":1,"put":format!("fn worker_{i}()->i64 {{base() + {i}}}")});
            w.spawn(&["apply", "-"], &p.to_string())
        })
        .collect();
    for child in agents {
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    assert_eq!(w.ok(&["verify"], "")["revision"], 25);
    assert_eq!(
        w.ok(&["list"], "")["definitions"].as_array().unwrap().len(),
        25
    );
    assert_eq!(w.ok(&["eval", "worker_23", "[]"], ""), 25);
}

#[test]
fn competing_writers_publish_exactly_one_valid_state() {
    let w = Workspace::new();
    w.ok(
        &["init", "-"],
        "fn a()->i64 {40} fn b()->i64 {40} law cap(){a()+b()<=100}",
    );
    let children = ["a", "b"].map(|n| {
        w.spawn(
            &["apply", "-"],
            &json!({"base":1,"put":format!("fn {n}()->i64 {{60}}")}).to_string(),
        )
    });
    let outcomes = children.map(|c| c.wait_with_output().unwrap());
    assert_eq!(outcomes.iter().filter(|o| o.status.success()).count(), 1);
    let failure = outcomes.iter().find(|o| !o.status.success()).unwrap();
    let err: Value = serde_json::from_slice(&failure.stderr).unwrap();
    assert_eq!(err["definition"], "cap");
    assert_eq!(err["code"], "E_LAW");
    assert_eq!(w.ok(&["verify"], "")["revision"], 2);
}

#[test]
fn competing_updates_to_the_same_target_report_staleness() {
    let w = Workspace::new();
    w.ok(&["init", "-"], "fn x()->i64 {1}");
    let children = [2, 3].map(|i| {
        w.spawn(
            &["apply", "-"],
            &json!({"base":1,"put":format!("fn x()->i64 {{{i}}}")}).to_string(),
        )
    });
    let outcomes = children.map(|c| c.wait_with_output().unwrap());
    assert_eq!(outcomes.iter().filter(|o| o.status.success()).count(), 1);
    let failure = outcomes.iter().find(|o| !o.status.success()).unwrap();
    let err: Value = serde_json::from_slice(&failure.stderr).unwrap();
    assert_eq!(err["code"], "E_STALE");
    assert_eq!(w.ok(&["verify"], "")["revision"], 2);
}

#[test]
fn all_file_front_ends_require_viz_source() {
    let w = Workspace::new();
    let text = include_str!("../examples/migration/pricing.viz");
    for path in ["pricing", "pricing.txt", "pricing.viz.old"] {
        fs::write(w.0.join(path), text).unwrap();
        assert_eq!(
            viz_lang_compiler::build(w.0.join(path)).unwrap_err().code,
            "E_SOURCE_EXTENSION"
        );
        for args in [
            vec!["check", path],
            vec!["kernel", path, "discount"],
            vec!["plot", path, "price", "rows.json"],
            vec!["init", path],
        ] {
            assert_eq!(w.error(&args, "")["code"], "E_SOURCE_EXTENSION");
        }
    }
    fs::write(w.0.join("pricing.viz"), text).unwrap();
    assert_eq!(
        w.ok(&["check", "pricing.viz"], ""),
        w.ok(&["check", "-"], text)
    );
}

#[test]
#[ignore = "requires a native GPU adapter"]
fn linked_review_compares_real_frames_and_keeps_store_unchanged() {
    let workspace = Workspace::new();
    let source = "pub chart example(x:f64,y:f64,z:f64){compute gpu; missing reject;
        link {projection x,y;histogram z, 11;} scatter3d(x,y,z);}";
    workspace.ok(&["init", "-"], source);
    fs::write(
        workspace.0.join("fixture.json"),
        "[[0,0,1],[1,0,1],[0,1,1],[1,1,2]]",
    )
    .unwrap();
    let proposal =
        json!({"base":1,"bodies":{"linked_bin":"fmin(floor(value * bins) + 1.0, bins - 1.0)"}});
    let reviewed = workspace.ok(
        &["review", "-", "example", "fixture.json"],
        &proposal.to_string(),
    );
    assert_eq!(reviewed["revision"], 1);
    assert_ne!(
        reviewed["lanes"]["before"]["id"],
        reviewed["lanes"]["after"]["id"]
    );
    for name in ["before", "after"] {
        let lane = &reviewed["lanes"][name];
        assert_eq!(lane["status"], "measured", "{lane}");
        assert_eq!(lane["plan"]["rows"], 4);
        assert_eq!(lane["optional_inspection"]["full_histogram_bytes"], 104);
        let native = &lane["native"];
        assert_eq!(
            native["warm"]["linked_pipeline_reused"],
            json!([true, true, true])
        );
        assert_eq!(native["transfers"]["input_upload_bytes"], 48);
        assert_eq!(native["transfers"]["automatic_readback_bytes"], 0);
        for kind in ["camera_queue_complete_ms", "brush_queue_complete_ms"] {
            let samples = native["interaction"][kind].as_array().unwrap();
            assert_eq!(samples.len(), 5);
            assert!(samples.iter().all(|v| v.as_f64().unwrap() > 0.));
        }
    }
    assert_eq!(
        workspace.ok(&["apply", "-"], &proposal.to_string())["committed"],
        2
    );
}

#[test]
fn evidence_cli_checks_selected_revision_without_publishing() {
    let w = Workspace::new();
    w.ok(&["init", "-"], "fn count()->i64{2}");
    let manifest = w.ok(&["evidence", "1"], "");
    w.ok(&["apply", "-"], r#"{"base":1,"put":"fn count()->i64{3}"}"#);
    let report = w.ok(&["replay", "-", "1"], &manifest.to_string());
    assert_eq!(report["manifest_digest"], manifest["digest"]);
    assert_eq!(report["native"], "same_fingerprint");
    assert_eq!(report["local_revision"], 1);
    assert_eq!(
        w.error(&["replay", "-"], &manifest.to_string())["code"],
        "E_REPLAY_STALE"
    );
    assert_eq!(w.ok(&["show", "count"], "")["revision"], 2);
}

#[test]
fn diff_reports_dependency_scope_and_persisted_fixture_key_changes() {
    let workspace = Workspace::new();
    let source = r#"chart trace(x:f64,y:f64) { missing reject; line(x,y) as "Trace"; }"#;
    let init = format!("fn retained()->bool {{true}} {source}");
    workspace.ok(&["init", "-"], &init);
    let requirements = json!({
        "base":1,"mode":"requirements","reason":"Check the scene",
        "visual_rules":{"fixture":{"chart":"trace","rows":[[0,0],[1,1]],"series_counts":{"Trace":2}}}
    });
    let before = workspace.ok(&["apply", "-"], &requirements.to_string());
    let put = source.replace("line(x,y)", "title \"New title\"; line(x,y)");
    let edit = workspace.ok(&["apply", "-"], &json!({"base":2,"put":put}).to_string());
    let compared = workspace.ok(&["diff", "2", "3"], "");
    assert_eq!(
        compared["dependency_group_changes"],
        edit["dependency_group_changes"]
    );
    let groups = &compared["dependency_group_changes"]["trace"];
    assert_eq!(groups.as_object().unwrap().len(), 1);
    assert_eq!(groups["presentation"]["change"], "changed");
    assert_eq!(
        compared["visual_fixture_key_changes"]["fixture"]["before"],
        before["visual_evidence"]["fixture"]["key"]
    );
    assert_eq!(
        compared["visual_fixture_key_changes"]["fixture"]["after"],
        edit["visual_evidence"]["fixture"]["key"]
    );

    let before_rule = workspace.ok(&["diff", "1", "2"], "");
    assert_eq!(before_rule["dependency_group_changes"], json!({}));
    assert_eq!(
        before_rule["visual_fixture_key_changes"]["fixture"]["before"],
        Value::Null
    );
    assert_eq!(
        before_rule["visual_fixture_key_changes"]["fixture"]["after"],
        before["visual_evidence"]["fixture"]["key"]
    );
}
