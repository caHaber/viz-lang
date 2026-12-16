use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const SOURCE: &str = "viz/examples/stream-lab.viz";
const DATA: &str = "arrow/fixtures/normalized.arrows";

fn viz(source: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_viz"))
        .args(["stream-review"])
        .arg(source)
        .args(["streamed_ridge", DATA, "2401"])
        .args(args)
        .output()
        .unwrap()
}

fn report(args: &[&str]) -> Value {
    let output = viz(Path::new(SOURCE), args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn reject(source: &Path, args: &[&str], code: &str, message: &str) {
    let output = viz(source, args);
    assert!(!output.status.success() && output.stdout.is_empty());
    let diagnostic: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(diagnostic["code"], code);
    assert!(
        diagnostic["message"].as_str().unwrap().contains(message),
        "{diagnostic}"
    );
}

#[test]
fn invalid_and_unsupported_density_requests_fail_before_gpu_open() {
    for (args, message) in [
        (vec!["--density-cell", "14", "10"], "requires --density"),
        (vec!["--density", "--density-cell", "-1", "0"], "0..=31"),
        (vec!["--density", "--density-cell", "0", "32"], "0..=31"),
        (vec!["--density", "--density-cell", "0", "0.5"], "0..=31"),
        (vec!["--density", "--density-cell", "0"], "expected unique"),
        (
            vec!["--brush-cell", "14", "10", "--brush", "0", "0", "1", "1"],
            "mutually exclusive",
        ),
        (vec!["--brush-cell", "32", "10"], "0..=31"),
        (vec!["--brush", "0", "0", "NaN", "1"], "finite normalized"),
        (
            vec!["--brush", "0.9", "0", "0.1", "1"],
            "minima must not exceed",
        ),
        (vec!["--slice", "0.9", "0.1"], "minimum must not exceed"),
        (vec!["--density", "--density"], "expected unique"),
        (
            vec![
                "--density",
                "--density-cell",
                "0",
                "0",
                "--density-cell",
                "0",
                "0",
            ],
            "expected unique",
        ),
    ] {
        reject(Path::new(SOURCE), &args, "E_USAGE", message);
    }
    let file =
        PathBuf::from("target").join(format!("stream-density-custom-{}.viz", std::process::id()));
    let source = fs::read_to_string(SOURCE).unwrap().replace(
        "histogram z, 28;",
        "histogram z, 28; using flat_bin, linked_selected;",
    );
    fs::write(
        &file,
        format!("use std::links::linked_selected;\nfn flat_bin(x:f64,n:f64)->f64{{0.0}}\n{source}"),
    )
    .unwrap();
    reject(
        &file,
        &["--density"],
        "E_LINK",
        "canonical checked linked_bin and linked_selected",
    );
    fs::remove_file(file).unwrap();
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn density_coexists_with_cumulative_equal_tail_and_source_focus_and_reads_one_cell() {
    let common = [
        "--cumulative",
        "--equal-tail",
        "--source-grid",
        "49",
        "--focus-row",
        "101",
    ];
    let points = report(&common);
    assert!(points.get("projection_density").is_none());
    assert!(
        points["memory"]["resident_graph_resources"]
            .get("projection_density")
            .is_none()
    );
    let mut args = common.to_vec();
    args.push("--density");
    let resident = report(&args);
    let activity = &resident["projection_density"];
    assert_eq!(activity["full_dispatches"], 2);
    assert_eq!(activity["brush_dispatches"], 1);
    assert_eq!(activity["draws"], 4);
    assert_eq!(activity["device_clear_bytes"], 2 * 8216 + 4096);
    assert_eq!(activity["automatic_readback_bytes"], 0);
    assert_eq!(activity["explicit_inspection_bytes"], 0);
    assert_eq!(activity["settings_upload_bytes"], 0);
    assert!(activity["cell_inspection"].is_null());
    assert!(resident["inspection"].is_null());
    assert_eq!(resident["transfers"]["automatic_readback_bytes"], 0);
    assert_eq!(resident["transfers"]["explicit_inspection_bytes"], 0);
    assert_eq!(resident["source_focus"]["density_dispatches"], 0);
    assert_eq!(resident["workload"]["distribution"], "cumulative");
    assert_eq!(resident["workload"]["equal_tail"]["summaryBytes"], 32);
    assert_eq!(
        resident["workload"]["projection_density"]["direct_workgroups_per_dispatch"],
        19
    );
    assert_eq!(
        resident["workload"]["projection_density"]["recipe"]["side"],
        32
    );
    assert_eq!(
        resident["memory"]["resident_graph_resources"]["projection_density"],
        8216
    );
    assert_eq!(
        resident["memory"]["resident_graph_bytes"].as_u64().unwrap(),
        points["memory"]["resident_graph_bytes"].as_u64().unwrap() + 8216
    );
    let passes = resident["passes"].as_array().unwrap();
    assert!(
        passes
            .iter()
            .any(|pass| pass["pass"] == "reduce linked projection density"
                && pass["dispatch"] == "direct")
    );
    assert!(passes.iter().any(
        |pass| pass["pass"] == "reduce linked selected projection density"
            && pass["dispatch"] == "direct"
    ));
    assert!(passes.iter().any(|pass| pass["pass"]
        == "dispatch linked selected histogram indirectly"
        && pass["dispatch"] == "indirect"));
    assert!(
        passes
            .iter()
            .all(|pass| pass["phase"] != "optional inspection")
    );

    args.extend(["--density-cell", "14", "10"]);
    let inspected = report(&args);
    let cell = &inspected["projection_density"]["cell_inspection"];
    // Independent fixture oracle. Its 49 evenly spaced x and y positions
    // normalize to k/48; the fixed brush admits x <= 0.45 per point.
    let mut expected = [0, 0];
    for row in 0..=48 {
        for column in 0..=48 {
            if (row * 32 / 48).min(31) == 10 && (column * 32 / 48).min(31) == 14 {
                expected[0] += 1;
                expected[1] += i32::from(column * 100 <= 45 * 48);
            }
        }
    }
    assert!(expected[1] > 0 && expected[1] < expected[0]);
    assert_eq!(cell["total"], expected[0]);
    assert_eq!(cell["selected"], expected[1]);
    assert_eq!(cell["normalized_min"], json!([14.0 / 32.0, 10.0 / 32.0]));
    assert_eq!(cell["normalized_max"], json!([15.0 / 32.0, 11.0 / 32.0]));
    assert_eq!(cell["revision"], activity["revision"]);
    assert_eq!(cell["readback_bytes"], 12);
    assert_eq!(
        inspected["projection_density"]["explicit_inspection_bytes"],
        12
    );
    assert_eq!(inspected["transfers"]["explicit_inspection_bytes"], 12);
    assert_eq!(inspected["transfers"]["automatic_readback_bytes"], 0);
    assert!(inspected["inspection"].is_null());

    let empty = report(&[
        "--density",
        "--density-cell",
        "31",
        "31",
        "--box",
        "999",
        "999",
        "999",
        "999",
        "999",
        "999",
    ]);
    assert_eq!(empty["projection_density"]["cell_inspection"]["total"], 0);
    assert_eq!(
        empty["projection_density"]["cell_inspection"]["selected"],
        0
    );
    assert_eq!(empty["transfers"]["explicit_inspection_bytes"], 12);
    let selected = report(&["--brush-cell", "14", "10", "--density-cell", "14", "10"]);
    let selected_cell = &selected["projection_density"]["cell_inspection"];
    assert_eq!(selected["workload"]["brush_cell"], json!([14, 10]));
    assert_eq!(selected["workload"]["slice"], json!([0.0, 1.0]));
    assert_eq!(selected_cell["total"], expected[0]);
    assert_eq!(selected_cell["selected"], expected[0]);
    assert_eq!(selected["transfers"]["explicit_inspection_bytes"], 12);
    let sliced = report(&[
        "--brush-cell",
        "14",
        "10",
        "--slice",
        "1",
        "1",
        "--density-cell",
        "14",
        "10",
    ]);
    assert_eq!(sliced["workload"]["slice"], json!([1.0, 1.0]));
    assert_eq!(
        sliced["projection_density"]["cell_inspection"]["total"],
        expected[0]
    );
    assert_eq!(
        sliced["projection_density"]["cell_inspection"]["selected"],
        0
    );
    let neighbor = report(&["--brush-cell", "14", "10", "--density-cell", "15", "10"]);
    assert!(
        neighbor["projection_density"]["cell_inspection"]["total"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(
        neighbor["projection_density"]["cell_inspection"]["selected"],
        0
    );
    let without_inspection = report(&["--brush-cell", "14", "10"]);
    assert!(without_inspection["projection_density"]["cell_inspection"].is_null());
    assert_eq!(
        without_inspection["transfers"]["explicit_inspection_bytes"],
        0
    );
}
