use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

const SOURCE: &str = r#"
chart tide(elapsed:f64,level:f64) {
    missing gap;
    axes "Elapsed","Level";
    units "s","m";
    interact select;
    animate timeline by elapsed every 1000 ms;
    line(elapsed,level);
}
"#;

fn request() -> Value {
    json!({
        "left":{"chart":"tide","rows":[[0.,1.],[1.,null],[2.,2.],[4.,3.]],
            "clock":"synthetic:tide-origin","budget":4},
        "right":{"chart":"tide","rows":[[0.5,1.],[1.5,1.5],[3.,3.],[4.,null]],
            "clock":"synthetic:tide-origin","budget":4}
    })
}

fn assert_result(report: &Value) {
    assert_eq!(report["format"], "viz-time-alignment@1");
    assert_eq!(report["clock"], "synthetic:tide-origin");
    assert_eq!(report["interval"], json!([0.5, 4.]));
    assert_eq!(report["shared_elapsed_duration"], 3.5);
    assert_eq!(report["shared_observed_duration"], 1.);
    assert_eq!(report["left"]["observed_duration"], 2.);
    assert_eq!(report["right"]["observed_duration"], 2.5);
    assert_eq!(report["left"]["value_unit"], "m");
    assert_eq!(report["right"]["value_unit"], "m");
    assert_eq!(report["left"]["supporting_edges"], json!([]));
    assert_eq!(report["right"]["supporting_edges"], json!([]));
    assert_eq!(
        report["left"]["display"][0],
        json!({"ordinal":1,"time":1.,"value":null})
    );
    assert_eq!(
        report["right"]["display"][3],
        json!({"ordinal":3,"time":4.,"value":null})
    );
}

#[test]
fn native_session_recovers_from_schema_clock_and_handle_errors() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_viz"))
        .arg("session")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    use std::io::{BufRead, BufReader};
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut send = |request: Value| -> Value {
        writeln!(input, "{request}").unwrap();
        input.flush().unwrap();
        let mut reply = String::new();
        assert_ne!(output.read_line(&mut reply).unwrap(), 0);
        serde_json::from_str(&reply).unwrap()
    };
    let checked = send(json!({"op":"check","source":SOURCE}));
    let handle = checked["ok"]["program"].as_str().expect("checked timeline");
    let invoke = |handle: &str, request: Value| json!({"op":"align_time","program":handle,"request":request});
    assert_eq!(
        send(invoke("stale", request()))["error"]["code"],
        "E_SESSION"
    );
    let mut malformed = request();
    malformed["left"]["buget"] = json!(4);
    assert_eq!(
        send(invoke(handle, malformed))["error"]["code"],
        "E_REQUEST"
    );
    let mut wrong_clock = request();
    wrong_clock["right"]["clock"] = json!("different-origin");
    assert_eq!(
        send(invoke(handle, wrong_clock))["error"]["code"],
        "E_TIME_ALIGNMENT"
    );
    assert_result(&send(invoke(handle, request()))["ok"]);
    drop(input);
    let finished = child.wait_with_output().unwrap();
    assert!(finished.status.success());
    assert!(finished.stderr.is_empty());
}

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "viz-time-alignment-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn standalone_command_does_not_open_database_and_bounds_file_requests() {
    let tmp = Scratch::new();
    let source = tmp.0.join("gauge.viz");
    let input = tmp.0.join("request.json");
    let db = tmp.0.join("absent-parent").join("store.sqlite");
    fs::write(&source, SOURCE).unwrap();
    fs::write(&input, request().to_string()).unwrap();
    let command = |source: &PathBuf, input: &PathBuf| {
        Command::new(env!("CARGO_BIN_EXE_viz"))
            .arg("--db")
            .arg(&db)
            .arg("align-time")
            .arg(source)
            .arg(input)
            .output()
            .unwrap()
    };
    let accepted = command(&source, &input);
    assert!(
        accepted.status.success(),
        "{}",
        String::from_utf8_lossy(&accepted.stderr)
    );
    assert_result(&serde_json::from_slice(&accepted.stdout).unwrap());
    let mut clipped = request();
    clipped["interval"] = json!([2.25, 2.75]);
    fs::write(&input, clipped.to_string()).unwrap();
    let clipped = command(&source, &input);
    assert!(clipped.status.success());
    let report: Value = serde_json::from_slice(&clipped.stdout).unwrap();
    assert_eq!(report["shared_observed_duration"], 0.5);
    assert_eq!(report["left"]["observed_samples"], 0);
    assert_eq!(report["right"]["observed_samples"], 0);
    assert_eq!(report["left"]["supporting_edges"], json!([[2, 3]]));
    assert_eq!(report["right"]["supporting_edges"], json!([[1, 2]]));
    assert!(!db.exists());
    let bad_extension = command(&input, &input);
    assert!(!bad_extension.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&bad_extension.stderr).unwrap()["code"],
        "E_SOURCE_EXTENSION"
    );
    let limit = viz_runtime::time_alignment::MAX_REQUEST_BYTES;
    fs::File::create(&input)
        .unwrap()
        .set_len(limit as u64 + 1)
        .unwrap();
    let too_large = command(&source, &input);
    assert!(!too_large.status.success());
    let diagnostic: Value = serde_json::from_slice(&too_large.stderr).unwrap();
    assert_eq!(diagnostic["code"], "E_TIME_ALIGNMENT");
    assert_eq!(diagnostic["details"]["limit"], limit);
    assert!(too_large.stdout.is_empty());
}
