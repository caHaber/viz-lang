use serde_json::Value;
use std::{
    io::Write,
    process::{Command, Output, Stdio},
};

const SOURCE: &str = "viz/examples/stream-lab.viz";
const DATA: &str = "arrow/fixtures/normalized.arrows";

fn plan(rows: &str, consumer: &str, counted: bool) -> Output {
    plan_with(rows, consumer, if counted { &["--counted"] } else { &[] })
}

fn plan_with(rows: &str, consumer: &str, flags: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_viz"));
    command.args([
        "histogram-plan",
        SOURCE,
        "streamed_ridge",
        rows,
        "-",
        "brush_fraction",
    ]);
    command.args(flags);
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(consumer.as_bytes()).unwrap();
    drop(stdin);
    child.wait_with_output().unwrap()
}

#[test]
fn density_port_identifies_the_shared_recipe_and_selector_without_a_device() {
    let standard = "use std::charts::brush_fraction;";
    let histogram = report(plan("2401", standard, true));
    let direct = report(plan_with("2401", standard, &["--density-line"]));
    let counted = report(plan_with(
        "2401",
        standard,
        &["--density-line", "--counted"],
    ));
    assert_ne!(histogram["id"], counted["id"]);
    assert_ne!(direct["id"], counted["id"]);
    for recipe in [&direct, &counted] {
        assert_eq!(recipe["executed"], false);
        assert_eq!(recipe["port"], "density-line");
        assert_eq!(recipe["bins"], 32);
        assert_eq!(recipe["densityLine"]["bytes"], 8216);
        assert_eq!(recipe["densityLine"]["selectorBytes"], 4);
        assert_eq!(recipe["consumerKernel"], histogram["consumerKernel"]);
        assert_eq!(recipe["automaticReadbackBytes"], 0);
    }
    assert_eq!(direct["producerCounted"], false);
    assert_eq!(counted["producerCounted"], true);
    assert_eq!(
        counted,
        report(plan_with(
            "2401",
            standard,
            &["--counted", "--density-line"]
        ))
    );
    assert!(
        !plan_with("2401", standard, &["--density-line", "--density-line"])
            .status
            .success()
    );
}

fn stream(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_viz"))
        .args(["stream-review", SOURCE, "streamed_ridge", DATA, "2401"])
        .args(args)
        .output()
        .unwrap()
}

fn report(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

fn reject(output: Output, code: &str, message: &str) {
    assert!(!output.status.success() && output.stdout.is_empty());
    let diagnostic: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(diagnostic["code"], code, "{diagnostic}");
    assert!(
        diagnostic["message"].as_str().unwrap().contains(message),
        "{diagnostic}"
    );
}

#[test]
fn histogram_plan_checks_port_and_authored_consumer_without_input_data() {
    let consumer = "use std::charts::brush_fraction;";
    let direct = report(plan("2401", consumer, false));
    let counted = report(plan("2401", consumer, true));
    assert_eq!(direct["executed"], false);
    assert_eq!(direct["producer"], "streamed_ridge");
    assert_eq!(direct["chart"], "brush_fraction");
    assert_eq!(direct["axis"], "z");
    assert_eq!(direct["bins"], 28);
    assert_eq!(direct["producerRows"], 2401);
    assert_eq!(direct["storageBytes"], 32 * 28 + 32);
    assert_eq!(direct["uploadBytes"], 0);
    assert_eq!(direct["automaticReadbackBytes"], 0);
    assert_eq!(direct["producerCounted"], false);
    assert_eq!(counted["producerCounted"], true);
    assert_eq!(direct["consumerKernel"], counted["consumerKernel"]);
    assert_ne!(
        direct["producerHistogramHash"],
        counted["producerHistogramHash"]
    );
    assert_ne!(direct["id"], counted["id"]);
    for key in ["kernel", "transportWgsl", "traceWgsl"] {
        assert!(direct.get(key).is_none());
    }
    reject(plan("0", consumer, false), "E_GPU_LIMIT", "ROWS");
    reject(
        plan(
            "1",
            "chart brush_fraction(bin:f64,bins:f64,total:f64,selected:f64) { compute gpu; missing reject; line(bin,selected); }",
            false,
        ),
        "E_HISTOGRAM_CHART",
        "resident GPU scatter",
    );
}

#[test]
fn fraction_arguments_fail_before_opening_gpu() {
    for (args, message) in [
        (vec!["--fraction-counts"], "requires --fraction-bin"),
        (
            vec!["--fraction-png", "target/unused.png"],
            "requires --brush-fraction",
        ),
        (
            vec!["--density-line", "row", "9", "--fraction-png", SOURCE],
            "new path",
        ),
        (
            vec![
                "--brush-fraction",
                "--png",
                "target/unused.png",
                "--fraction-png",
                "target/./unused.png",
            ],
            "distinct output",
        ),
        (
            vec!["--move-density-line", "row", "9"],
            "requires --density-line",
        ),
        (vec!["--density-line", "row", "32"], "index in 0..=31"),
        (vec!["--density-line", "column", "-1"], "index in 0..=31"),
        (
            vec!["--density-line", "axis", "2"],
            "requires row or column",
        ),
        (
            vec!["--density-line", "row", "31", "--fraction-bin", "32"],
            "between 0 and 31",
        ),
        (
            vec![
                "--density-line",
                "row",
                "8",
                "--move-density-line",
                "row",
                "8",
            ],
            "must change",
        ),
        (
            vec![
                "--density-line",
                "row",
                "1",
                "--density-line",
                "column",
                "1",
            ],
            "expected unique",
        ),
        (vec!["--fraction-bin", "0"], "requires --brush-fraction"),
        (
            vec!["--brush-fraction", "--fraction-bin", "28"],
            "between 0 and 27",
        ),
        (
            vec!["--brush-fraction", "--fraction-bin", "-1"],
            "zero-based integer",
        ),
        (
            vec![
                "--brush-fraction",
                "--fraction-bin",
                "0",
                "--fraction-bin",
                "1",
            ],
            "expected unique",
        ),
    ] {
        reject(stream(&args), "E_USAGE", message);
    }
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn fraction_export_and_exact_reading_are_independent_of_the_producer_exports() {
    let path = format!("target/test-fraction-{}.png", std::process::id());
    let options = [
        "--brush",
        "0",
        "0",
        "0.5",
        "1",
        "--density-line",
        "row",
        "10",
        "--fraction-bin",
        "14",
        "--fraction-counts",
        "--fraction-png",
        path.as_str(),
    ];
    let output = report(stream(&options));
    let chart = &output["brush_fraction"];
    let bin = &chart["bin_inspection"];
    assert!(bin["total"].as_u64().unwrap() > 0);
    assert_eq!(bin["selected"], bin["total"]);
    assert_eq!(bin["mark"][1], 1.0);
    assert_eq!(bin["readback_bytes"], 32);
    assert_eq!(output["transfers"]["automatic_readback_bytes"], 0);
    assert_eq!(output["transfers"]["explicit_inspection_bytes"], 32);
    assert_eq!(output["transfers"]["explicit_export_bytes"], 256 * 192 * 4);
    assert!(output["export"].is_null());
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    assert_eq!(chart["export"]["file_bytes"], bytes.len());
    assert_eq!(&bytes[16..20], &256_u32.to_be_bytes());
    assert_eq!(&bytes[20..24], &192_u32.to_be_bytes());
    reject(stream(&options), "E_USAGE", "new path");
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    std::fs::remove_file(&path).unwrap();
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn density_line_moves_without_rerunning_the_producer_or_changing_inspection_scope() {
    let first = [
        "--density-line",
        "row",
        "31",
        "--brush",
        "0",
        "0",
        "0.5",
        "1",
    ];
    let report0 = report(stream(&first));
    let edge = &report0["brush_fraction"];
    assert_eq!(edge["density_line"]["selector"]["row"], 31);
    assert_eq!(
        edge["density_line"]["fixed_normalized_interval"],
        serde_json::json!([0.96875, 1.0])
    );
    assert_eq!(edge["density_line"]["upper_inclusive"], true);
    assert_eq!(edge["density_line"]["fixed_axis"], "y");
    assert_eq!(edge["density_line"]["varying_axis"], "x");
    assert_eq!(edge["plan"]["shared_density_bytes"], 8216);
    assert_eq!(edge["plan"]["shared_histogram_bytes"], 0);
    assert_eq!(edge["plan"]["selector_bytes"], 4);
    assert_eq!(edge["plan"]["initial_upload_bytes"], 180);
    assert_eq!(edge["activity"]["additional_submissions"], 0);
    assert_eq!(edge["activity"]["updates"], 3);
    assert_eq!(report0["transfers"]["explicit_inspection_bytes"], 0);
    assert_eq!(report0["transfers"]["automatic_readback_bytes"], 0);

    let mut options = first.to_vec();
    options.extend([
        "--move-density-line",
        "column",
        "8",
        "--fraction-bin",
        "16",
        "--density-cell",
        "8",
        "16",
    ]);
    let moved = report(stream(&options));
    let edge = &moved["brush_fraction"];
    assert_eq!(
        moved["workload"]["density_line"],
        report0["brush_fraction"]["density_line"]
    );
    assert_eq!(edge["density_line"]["selector"]["column"], 8);
    assert_eq!(edge["density_line"]["fixed_axis"], "x");
    assert_eq!(edge["density_line"]["varying_axis"], "y");
    assert_eq!(edge["density_line"]["upper_inclusive"], false);
    assert_eq!(edge["activity"]["updates"], 4);
    assert_eq!(edge["activity"]["additional_submissions"], 1);
    assert_eq!(edge["activity"]["dispatches"], 12);
    assert_eq!(edge["activity"]["selector_upload_bytes"], 4);
    assert_eq!(
        moved["transfers"]["reuse"]["density_line_selector_bytes"],
        4
    );
    assert_eq!(moved["transfers"]["automatic_readback_bytes"], 0);
    assert_eq!(moved["transfers"]["explicit_inspection_bytes"], 24 + 12);
    for key in ["full_dispatches", "brush_dispatches", "draws"] {
        assert_eq!(
            moved["projection_density"][key],
            report0["projection_density"][key]
        );
    }
    assert_eq!(
        moved["memory"]["resident_graph_bytes"],
        report0["memory"]["resident_graph_bytes"]
    );
    assert!(moved["timings_ms"]["move_density_line_and_draw_queue_complete"].is_number());
    let cell = &moved["projection_density"]["cell_inspection"];
    let total = cell["total"].as_u64().unwrap();
    assert!(total > 0);
    let selected = cell["selected"].as_u64().unwrap();
    let bin = &edge["bin_inspection"];
    assert_eq!(bin["guard_code"], 0);
    assert_eq!(bin["revision"], edge["activity"]["revision"]);
    assert_eq!(bin["mark"][0].as_f64().unwrap(), 16.5 / 32.);
    let share = bin["mark"][1].as_f64().unwrap() as f32;
    assert!((share - selected as f32 / total as f32).abs() <= 2.0 * f32::EPSILON);
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn stream_fraction_reuses_raw_histogram_without_implicit_readbacks() {
    let common = [
        "--cumulative",
        "--equal-tail",
        "--source-grid",
        "49",
        "--focus-row",
        "101",
    ];
    let plain = report(stream(&common));
    assert!(plain.get("brush_fraction").is_none());
    let mut options = common.to_vec();
    options.push("--brush-fraction");
    let resident = report(stream(&options));
    let edge = &resident["brush_fraction"];
    let plan = &edge["plan"];
    let activity = &edge["activity"];
    assert_eq!(activity["updates"], 3);
    assert_eq!(activity["dispatches"], 9);
    assert_eq!(activity["draws"], 3);
    assert_eq!(activity["additional_submissions"], 0);
    assert_eq!(activity["revision"]["histogram"], 3);
    assert_eq!(activity["revision"]["range"], 2);
    assert_eq!(activity["revision"]["attachment"], 1);
    assert_eq!(activity["inspection_bytes"], 0);
    assert_eq!(resident["source_focus"]["brush_fraction_dispatches"], 0);
    assert_eq!(resident["transfers"]["explicit_inspection_bytes"], 0);
    assert_eq!(resident["transfers"]["automatic_readback_bytes"], 0);
    assert!(edge["bin_inspection"].is_null());
    assert_eq!(plan["packed_bytes"], 16 * 28);
    assert_eq!(plan["marks_bytes"], 16 * 28);
    assert_eq!(plan["domain_bytes"], 32);
    assert_eq!(plan["update_upload_bytes"], 0);
    assert_eq!(
        resident["memory"]["resident_graph_bytes"].as_u64().unwrap(),
        plain["memory"]["resident_graph_bytes"].as_u64().unwrap()
            + plan["additional_peak_bytes"].as_u64().unwrap()
    );
    let passes = resident["passes"].as_array().unwrap();
    assert!(
        passes
            .iter()
            .any(|entry| entry["pass"] == "check histogram chart domain")
    );
    assert!(
        passes
            .iter()
            .all(|entry| entry["phase"] != "optional inspection")
    );

    options.extend(["--fraction-bin", "8"]);
    let inspected = report(stream(&options));
    let reading = &inspected["brush_fraction"]["bin_inspection"];
    assert_eq!(reading["bin"], 8);
    assert_eq!(
        reading["revision"],
        inspected["brush_fraction"]["activity"]["revision"]
    );
    assert_eq!(reading["guard_code"], 0);
    assert_eq!(reading["readback_bytes"], 24);
    assert_eq!(inspected["transfers"]["explicit_inspection_bytes"], 24);
    assert_eq!(inspected["transfers"]["automatic_readback_bytes"], 0);
    assert!(inspected["inspection"].is_null());

    let mut raw_options = common.to_vec();
    raw_options.push("--inspect");
    let raw = report(stream(&raw_options));
    let histogram = &raw["inspection"]["histogram"];
    let all = histogram["all_bins"][8].as_u64().unwrap();
    let selected = histogram["brushed_bins"][8].as_u64().unwrap();
    assert!(0 < selected && selected < all);
    let mark = reading["mark"].as_array().unwrap();
    let coord = |i: usize| mark[i].as_f64().unwrap() as f32;
    // WGSL floating division can differ from CPU f32 by a last-place bit.
    assert!((coord(0) - (8.5_f32 / 28.0)).abs() <= 2.0 * f32::EPSILON);
    assert!((coord(1) - (selected as f32 / all as f32)).abs() <= 2.0 * f32::EPSILON);
    assert_eq!([coord(2), coord(3)], [0.0, 1.0]);

    let empty = report(stream(&[
        "--brush-fraction",
        "--fraction-bin",
        "8",
        "--box",
        "999",
        "999",
        "999",
        "999",
        "999",
        "999",
    ]));
    let reading = &empty["brush_fraction"]["bin_inspection"];
    assert_eq!(reading["guard_code"], 0);
    assert_eq!(reading["plotted"], 0);
    assert!(reading["mark"].is_null());
    assert_eq!(reading["readback_bytes"], 24);
}

#[test]
fn compare_line_arguments_fail_before_opening_gpu() {
    for (args, message) in [
        (
            vec!["--compare-line", "row", "9"],
            "requires --density-line",
        ),
        (
            vec!["--density-line", "row", "9", "--compare-line", "axis", "2"],
            "requires row or column",
        ),
        (
            vec!["--density-line", "row", "9", "--compare-line", "row", "32"],
            "index in 0..=31",
        ),
        (
            vec![
                "--density-line",
                "row",
                "9",
                "--compare-line",
                "column",
                "-1",
            ],
            "index in 0..=31",
        ),
        (
            vec![
                "--density-line",
                "row",
                "9",
                "--compare-line",
                "row",
                "10",
                "--compare-line",
                "column",
                "10",
            ],
            "expected unique",
        ),
    ] {
        reject(stream(&args), "E_USAGE", message);
    }
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn compare_line_attaches_second_chart_and_reads_shared_bin_without_moving_comparison() {
    let output = report(stream(&[
        "--brush",
        "0",
        "0",
        "0.5",
        "1",
        "--density-line",
        "row",
        "10",
        "--compare-line",
        "column",
        "8",
        "--move-density-line",
        "row",
        "31",
        "--fraction-bin",
        "14",
        "--fraction-counts",
    ]));

    let primary = &output["brush_fraction"];
    let compare = &output["comparison_fraction"];
    assert_eq!(primary["density_line"]["selector"]["row"], 31);
    assert_eq!(primary["density_line"]["fixed_axis"], "y");
    assert_eq!(primary["density_line"]["varying_axis"], "x");
    assert_eq!(primary["density_line"]["upper_inclusive"], true);
    assert_eq!(primary["activity"]["updates"], 4);
    assert_eq!(primary["activity"]["additional_submissions"], 1);
    assert_eq!(primary["activity"]["selector_upload_bytes"], 4);

    assert_eq!(compare["density_line"]["selector"]["column"], 8);
    assert_eq!(compare["density_line"]["fixed_axis"], "x");
    assert_eq!(compare["density_line"]["varying_axis"], "y");
    assert_eq!(compare["density_line"]["upper_inclusive"], false);
    assert_eq!(
        compare["density_line"]["fixed_normalized_interval"],
        serde_json::json!([0.25, 0.28125])
    );
    assert_eq!(compare["plan"]["shared_density_bytes"], 8216);
    assert_eq!(compare["plan"]["selector_bytes"], 4);
    assert_eq!(compare["activity"]["updates"], 3);
    assert_eq!(compare["activity"]["additional_submissions"], 0);
    assert_eq!(compare["activity"]["selector_upload_bytes"], 0);

    for chart in [primary, compare] {
        let bin = &chart["bin_inspection"];
        assert_eq!(bin["bin"], 14);
        assert_eq!(bin["guard_code"], 0);
        assert_eq!(bin["revision"], chart["activity"]["revision"]);
        assert_eq!(bin["readback_bytes"], 32);
    }
    let resources = &output["chart_resources"];
    assert_eq!(resources["shared_density_bytes"], 8216);
    assert_ne!(
        primary["activity"]["revision"]["attachment"],
        compare["activity"]["revision"]["attachment"]
    );
    assert_eq!(
        primary["activity"]["revision"]["producer"],
        compare["activity"]["revision"]["producer"]
    );
    let memory = &output["memory"];
    let sum = memory["resident_graph_resources"]
        .as_object()
        .unwrap()
        .values()
        .map(|v| v.as_u64().unwrap())
        .sum::<u64>();
    assert_eq!(memory["resident_graph_bytes"], sum);
    let cmp_bin = &compare["bin_inspection"];
    assert!(cmp_bin["total"].as_u64().unwrap() > 0);
    assert_eq!(cmp_bin["selected"], cmp_bin["total"]);
    assert_eq!(cmp_bin["mark"][0].as_f64().unwrap(), 14.5 / 32.0);
    assert_eq!(cmp_bin["mark"][1], 1.0);
    assert_eq!(output["transfers"]["automatic_readback_bytes"], 0);
    assert_eq!(output["transfers"]["explicit_inspection_bytes"], 64);
}

#[test]
fn mixed_bin_must_exist_on_both_ports_before_upload() {
    reject(
        stream(&[
            "--brush-fraction",
            "--compare-line",
            "column",
            "31",
            "--fraction-bin",
            "28",
        ]),
        "E_USAGE",
        "between 0 and 27",
    );
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn same_brush_reaches_histogram_and_selected_line_with_independent_bin_coordinates() {
    let output = report(stream(&[
        "--brush",
        "0",
        "0",
        "0.5",
        "1",
        "--brush-fraction",
        "--compare-line",
        "column",
        "8",
        "--fraction-bin",
        "14",
        "--fraction-counts",
    ]));
    let work = &output["workload"];
    let primary = &output["brush_fraction"];
    let secondary = &output["comparison_fraction"];
    assert_eq!(work["brush_fraction"]["bins"], 28);
    assert_eq!(work["comparison_fraction"]["bins"], 32);
    assert_eq!(work["comparison_fraction"]["port"], "density-line");
    assert_eq!(
        work["brush_fraction"]["consumerKernel"],
        work["comparison_fraction"]["consumerKernel"]
    );
    assert_ne!(
        work["brush_fraction"]["id"],
        work["comparison_fraction"]["id"]
    );
    assert_eq!(primary["plan"]["selector_bytes"], 0);
    assert_eq!(secondary["density_line"]["selector"]["column"], 8);
    assert_eq!(secondary["plan"]["selector_bytes"], 4);
    let resources = &output["chart_resources"];
    assert_eq!(resources["shared_density_bytes"], 8216);
    assert!(resources["shared_histogram_bytes"].as_u64().unwrap() > 0);
    for (chart, n) in [(primary, 28.), (secondary, 32.)] {
        let bin = &chart["bin_inspection"];
        assert_eq!(chart["activity"]["updates"], 3);
        assert_eq!(bin["revision"], chart["activity"]["revision"]);
        assert_eq!(bin["guard_code"], 0);
        assert!(bin["total"].as_u64().unwrap() > 0);
        let coord = |i: usize| bin["mark"][i].as_f64().unwrap() as f32;
        let share =
            bin["selected"].as_u64().unwrap() as f32 / bin["total"].as_u64().unwrap() as f32;
        assert!((coord(0) - 14.5_f32 / n).abs() <= 2.0 * f32::EPSILON);
        assert!((coord(1) - share).abs() <= 2.0 * f32::EPSILON);
    }
    assert_eq!(
        primary["activity"]["revision"]["producer"],
        secondary["activity"]["revision"]["producer"]
    );
    assert_eq!(secondary["bin_inspection"]["mark"][1], 1.);
    assert_ne!(primary["bin_inspection"]["mark"][1], 1.);
    let stages = output["passes"].as_array().unwrap();
    for phase in ["initial and reselect", "brush"] {
        for (slot, kind) in [("primary", "histogram"), ("secondary", "density line")] {
            let device: Vec<_> = stages
                .iter()
                .filter(|s| s["phase"] == phase && s["slot"] == slot)
                .collect();
            assert_eq!(device.len(), 4);
            assert!(
                device
                    .iter()
                    .all(|s| s["pass"].as_str().unwrap().contains(kind))
            );
        }
    }
    assert_eq!(output["transfers"]["automatic_readback_bytes"], 0);
    assert_eq!(output["transfers"]["explicit_inspection_bytes"], 64);
}
