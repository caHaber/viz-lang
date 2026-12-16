use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

const SOURCE: &str = r#"
    fn double(n:f64)->f64 { n * 2.0 }
    fn adjusted(n:f64)->f64 { double(n) + 1.0 }
    fn unused()->i64 { 42 }
    law origin() { adjusted(0.0) == 1.0 }
    pub chart volume(t:i64, value:f64, active:bool) {
    missing gap;
        title "Volume";
        axes "Time", "Value";
        rows |> filter(active) |> line(to_float(t), adjusted(value)) as "Adjusted";
        line(to_float(t), value) as "Raw";
    }
    chart cloud(x:f64,y:f64,z:f64) { missing gap; scatter3d(x, y, z);}
    chart split(x:f64,amount:f64) { missing gap; donut(x,amount);}
"#;
const DATA: &str = r#"{"rows":[[0,3,true],{"value":4,"active":false,"t":1},null,[3,null,true],[4,6,true]],"categories":["A","B","C","D","E"]}"#;

struct Work(PathBuf);
impl Work {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "viz-lang-plot-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("source.viz"), SOURCE).unwrap();
        fs::write(path.join("data.json"), DATA).unwrap();
        Self(path)
    }

    fn invoke(&self, args: &[&str], stdin: &str, success: bool) -> Value {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_viz"))
            .current_dir(&self.0)
            .args(["--db", "charts.db"])
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        cmd.stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let out = cmd.wait_with_output().unwrap();
        assert_eq!(out.status.success(), success, "{args:?}: {out:?}");
        let (data, other) = if success {
            (&out.stdout, &out.stderr)
        } else {
            (&out.stderr, &out.stdout)
        };
        assert!(other.is_empty(), "{out:?}");
        serde_json::from_slice(data).unwrap()
    }

    fn ok(&self, args: &[&str], stdin: &str) -> Value {
        self.invoke(args, stdin, true)
    }
    fn error(&self, args: &[&str], stdin: &str) -> Value {
        self.invoke(args, stdin, false)
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn file_summary_names_only_reachable_dependencies_and_counts_omissions() {
    let work = Work::new();
    let summary = work.ok(&["plot", "source.viz", "volume", "-"], DATA);
    assert_eq!(
        summary,
        work.ok(&["plot", "-", "volume", "data.json"], SOURCE)
    );
    assert_eq!(summary["kind"], "line");
    assert_eq!(summary["columns"][0], json!({"name":"t","type":"i64"}));
    assert_eq!(
        summary["dependencies"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        ["adjusted", "double"]
    );
    assert_eq!(summary["data_hash"].as_str().unwrap().len(), 64);
    // Omitted includes a null row, a null cell and the first mark's filter.
    assert_eq!(
        summary["series"],
        json!([
            {"name":"Adjusted","submitted":5,"plotted":2,"omitted":3},
            {"name":"Raw","submitted":5,"plotted":3,"omitted":2},
        ])
    );
    assert_eq!(summary["geometry"]["viewport"], json!([960, 560]));
    assert_eq!(summary["geometry"]["hits"], 5);
    assert_eq!(summary["geometry"]["triangles"], 2);
    assert_eq!(summary["ranges"][0], json!([0.0, 4.0]));
    assert_eq!(summary["evidence"]["rendered"], false);
    assert_eq!(summary["evidence"]["data_cached"], false);
    assert_eq!(summary["evidence"]["checker"], *viz_lang_compiler::CHECKER);
    assert!(summary.get("revision").is_none());
}

#[test]
fn chart_json_is_directly_deserializable_and_stored_graph_changes_are_visible() {
    let work = Work::new();
    let plot = ["plot", "source.viz", "volume", "data.json"];
    let args = ["plot-db", "volume", "data.json"];
    let a = work.ok(&plot, "");
    work.ok(&["init", "source.viz"], "");
    let mut b = work.ok(&args, "");
    assert_eq!(b.as_object_mut().unwrap().remove("revision").unwrap(), 1);
    assert_eq!(a, b);
    let full = work.ok(&["plot-db", "volume", "-", "--json-chart"], DATA);
    assert_eq!(
        full,
        work.ok(
            &["plot", "source.viz", "volume", "data.json", "--json-chart"],
            ""
        )
    );
    let chart: viz_runtime::Chart = serde_json::from_value(full).unwrap();
    assert_eq!(
        chart.series[0].points,
        vec![Some([0., 7., 0.]), None, None, None, Some([4., 13., 0.])]
    );
    assert_eq!(chart.categories, ["A", "B", "C", "D", "E"]);
    work.ok(
        &["apply", "-"],
        r#"{"base":1,"bodies":{"double":"n * 3.0"}}"#,
    );
    let c = work.ok(&args, "");
    assert_eq!(c["revision"], 2);
    assert_ne!(a["id"], c["id"]);
    assert_ne!(a["dependencies"]["adjusted"], c["dependencies"]["adjusted"]);
    assert_eq!(a["data_hash"], c["data_hash"]);
    assert_eq!(c["id"], work.ok(&["show", "volume"], "")["fact"]["id"]);
}

#[test]
fn data_identity_is_independent_of_whitespace_and_separate_from_program_identity() {
    let work = Work::new();
    let args = ["plot", "source.viz", "cloud", "-"];
    let a = work.ok(&args, "[[1,2,3],[4,5,6]]");
    let b = work.ok(&args, r#"{ "rows": [ [1,2,3], [4,5,6] ] }"#);
    assert_eq!(a, b);
    assert_eq!(a["geometry"]["spatial"], true);
    assert_eq!(a["geometry"]["dots"], 2);
    let c = work.ok(&args, "[[1,2,4],[4,5,6]]");
    assert_eq!(a["id"], c["id"]);
    assert_ne!(a["data_hash"], c["data_hash"]);
    let d = work.ok(
        &args,
        r#"{"rows":[[1,2,3],[4,5,6]],"categories":["a","b"]}"#,
    );
    assert_ne!(a["data_hash"], d["data_hash"]);
}

#[test]
fn diagnostics_are_structured_for_data_layout_and_language_failures() {
    let work = Work::new();
    let args = ["plot", "source.viz", "volume", "-"];
    for (text, code) in [
        ("{", "E_JSON"),
        (r#"{"rows":[],"typo":[]}"#, "E_DATA"),
        (r#"{"rows":[],"categories":[1]}"#, "E_DATA"),
        ("[]", "E_LAYOUT"),
        ("[null]", "E_LAYOUT"),
        ("[[1,2]]", "E_ROW"),
    ] {
        let err = work.error(&args, text);
        assert_eq!(err["code"], code, "{err}");
        assert_eq!(err["definition"], "volume");
    }
    let err = work.error(&args, r#"[[1,2,true],{"t":2,"active":false}]"#);
    assert_eq!(err["code"], "E_ROW");
    assert_eq!(err["details"]["row"], 1);
    assert_eq!(
        work.error(
            &["plot", "source.viz", "split", "-", "--json-chart"],
            "[[1,-2]]"
        )["code"],
        "E_LAYOUT"
    );
    assert_eq!(
        work.error(&["plot", "-", "volume", "-"], "")["code"],
        "E_USAGE"
    );
    assert_eq!(
        work.error(&["plot", "source.viz", "unused", "data.json"], "")["code"],
        "E_CHART"
    );
    assert_eq!(
        work.error(&["plot", "source.viz", "no_chart", "data.json"], "")["code"],
        "E_UNKNOWN"
    );
    assert_eq!(
        work.error(
            &["plot", "-", "volume", "data.json"],
            &SOURCE.replace("== 1.0", "== 2.0")
        )["code"],
        "E_LAW"
    );
}

#[test]
fn old_checker_must_revalidate_before_plotting_or_evaluating() {
    let work = Work::new();
    work.ok(&["init", "source.viz"], "");
    let db = rusqlite::Connection::open(work.0.join("charts.db")).unwrap();
    db.execute("UPDATE revision SET checker='previous-version'", [])
        .unwrap();
    assert_eq!(work.ok(&["eval", "double", "[2]"], ""), json!(4.0));
    assert_eq!(
        work.ok(&["plot-db", "volume", "data.json"], "")["revision"],
        1
    );
    // Simulate a previous release that permitted a now-reserved identifier.
    // Old metadata must not let even an unrelated command skip validation.
    db.execute("UPDATE binding SET name='sqrt' WHERE name='unused'", [])
        .unwrap();
    assert_eq!(
        work.error(&["eval", "double", "[2]"], "")["code"],
        "E_PARSE"
    );
    assert_eq!(
        work.error(&["plot-db", "volume", "data.json"], "")["code"],
        "E_PARSE"
    );
    assert_eq!(work.ok(&["history"], "").as_array().unwrap().len(), 1);
}
