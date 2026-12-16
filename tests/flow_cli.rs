//! Exercise review, pinning and optional rendering as a separate CLI client.
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    process::{Command, Output, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

const SPEC: &str = include_str!("../viz/examples/flow/native.json");
const HALTON_SPEC: &str = include_str!("../viz/examples/flow/halton.json");
const CLUSTER_SPEC: &str = include_str!("../viz/examples/flow/cluster.json");

fn flow(request: &str, png: Option<&str>) -> Output {
    field_flow(request, png, ["gyre_u", "gyre_v"])
}

fn field_flow(request: &str, png: Option<&str>, field: [&str; 2]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_viz"));
    command.args([
        if png.is_some() { "flow" } else { "flow-plan" },
        "viz/examples/flow.viz",
        field[0],
        field[1],
        "-",
    ]);
    if let Some(path) = png {
        command.arg(path);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(request.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn result(out: Output) -> Value {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn rejected(out: Output) -> Value {
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    serde_json::from_slice(&out.stderr).unwrap()
}

#[test]
fn checked_plan_is_bound_to_typed_inputs_and_field() {
    let mut spec: Value = serde_json::from_str(SPEC).unwrap();
    let report = result(flow(SPEC, None));
    assert_eq!(report["executed"], false);
    assert_eq!(report["field"]["precision"], "f32");
    assert_eq!(report["plan"]["field"], report["field"]["id"]);
    assert_eq!(report["plan"]["passes"], json!(["advect_batch", "trails"]));
    assert_eq!(report["plan"]["particles"], 2592);
    assert_eq!(report["plan"]["automatic_readback_bytes"], 0);
    assert_eq!(report["plan"]["state_bytes"], 2592 * 72 * 16);
    assert_eq!(report["workload"], spec);
    assert_eq!(report["clock_f32"]["dt_rounded"], true);
    assert_eq!(report["clock_f32"]["dt_s"], json!(f64::from(0.025_f32)));
    assert_eq!(report["clock_f32"]["start_rounded"], false);
    let key = &report["identity"];
    assert_eq!(key.as_str().unwrap().len(), 64);
    // Reordered and minified JSON with a review guard names the same work.
    spec["expected_identity"] = key.clone();
    let pinned = result(flow(&spec.to_string(), None));
    assert_eq!(pinned["identity"], *key);
    assert_eq!(pinned["workload"], report["workload"]);
    spec["steps"] = json!(97);
    let stale = rejected(flow(&spec.to_string(), Some(&scratch("stale.png"))));
    assert_eq!(stale["code"], "E_STALE");
    assert_eq!(stale["details"]["expected"], *key);
    spec.as_object_mut().unwrap().remove("expected_identity");
    assert_eq!(
        stale["details"]["actual"],
        result(flow(&spec.to_string(), None))["identity"]
    );
}

#[test]
fn invalid_or_unrepresentable_clock_and_existing_output_are_refused_before_device_creation() {
    for (field, value, code) in [
        ("extra", json!(true), "E_JSON"),
        ("start_s", json!(16777216.0), "E_FLOW_PRECISION"),
        ("dt_s", json!(0.), "E_FLOW"),
        ("dt_s", json!(0.25000000001), "E_FLOW"),
        ("dt_s", json!(1e-80), "E_FLOW_PRECISION"),
        ("start_s", json!(1e-80), "E_FLOW_PRECISION"),
        ("dt_s", json!(1e-32), "E_FLOW_PRECISION"),
        ("steps", json!(4097), "E_FLOW"),
        ("grid", json!([0, 1]), "E_FLOW"),
        ("grid", json!([4294967295_u32, 2]), "E_FLOW"),
        ("history", json!(257), "E_FLOW"),
    ] {
        let mut spec: Value = serde_json::from_str(SPEC).unwrap();
        spec[field] = value;
        assert_eq!(
            rejected(flow(&spec.to_string(), None))["code"],
            code,
            "{spec}"
        );
    }
    let path = scratch("existing.png");
    fs::write(&path, b"preserve").unwrap();
    assert_eq!(rejected(flow(SPEC, Some(&path)))["code"], "E_IO");
    assert_eq!(fs::read(&path).unwrap(), b"preserve");
    fs::remove_file(path).unwrap();
}

#[test]
fn selected_seed_plan_is_pinned_and_matches_an_independent_f64_cell_endpoint() {
    for spec in [HALTON_SPEC, CLUSTER_SPEC] {
        let mut request: Value = serde_json::from_str(spec).unwrap();
        let report = result(field_flow(spec, None, ["cell_u", "cell_v"]));
        assert_eq!(report["seed"]["recipe"], request["seed"]);
        assert_eq!(report["seed"]["xy_f32_bytes"], 1152 * 8);
        assert_eq!(report["selected"]["index"], request["selected_seed"]);
        assert_eq!(report["selected"]["reference"]["precision"], "f64");
        assert_eq!(report["selected"]["device"], Value::Null);
        let seed: [f64; 2] = serde_json::from_value(report["selected"]["seed"].clone()).unwrap();
        let velocity = |[x, y]: [f64; 2]| {
            [
                0.45 * x * (2.0 - x) * (1.0 - 2.0 * y),
                -0.45 * (2.0 - 2.0 * x) * y * (1.0 - y),
            ]
        };
        let dt = request["dt_s"].as_f64().unwrap();
        let mut expected = seed.map(|x| f64::from(x as f32));
        let mut speed = 0.0;
        for _ in 0..request["steps"].as_u64().unwrap() {
            let [u, v] = velocity(expected);
            let [a, b] = velocity([expected[0] + u * dt * 0.5, expected[1] + v * dt * 0.5]);
            expected[0] += a * dt;
            expected[1] += b * dt;
            speed = (a * a + b * b).sqrt();
        }
        let reference = &report["selected"]["reference"];
        for (i, expected) in expected.into_iter().enumerate() {
            assert!((reference["position"][i].as_f64().unwrap() - expected).abs() < 1e-12);
        }
        assert!((reference["midpoint_speed"].as_f64().unwrap() - speed).abs() < 1e-12);
        request["expected_seed_sha256"] = report["seed"]["sha256"].clone();
        request["expected_identity"] = report["identity"].clone();
        assert_eq!(
            result(field_flow(&request.to_string(), None, ["cell_u", "cell_v"]))["identity"],
            report["identity"]
        );
        request["expected_seed_sha256"] = json!("stale");
        assert_eq!(
            rejected(flow(&request.to_string(), None))["code"],
            "E_FLOW_SEED_STALE"
        );
    }

    let mut request: Value = serde_json::from_str(CLUSTER_SPEC).unwrap();
    request["selected_seed"] = json!(1152);
    assert_eq!(rejected(flow(&request.to_string(), None))["code"], "E_FLOW");
    request["selected_seed"] = json!(3);
    request["grid"] = json!([3, 4]);
    assert_eq!(rejected(flow(&request.to_string(), None))["code"], "E_FLOW");
    request.as_object_mut().unwrap().remove("grid");
    request["seed"]["center"] = json!([0, -0.01]);
    assert_eq!(rejected(flow(&request.to_string(), None))["code"], "E_FLOW");
}

fn scratch(filename: &str) -> String {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    fs::create_dir_all(&dir).unwrap();
    dir.join(format!(
        "flow-review-{}-{unique}-{filename}",
        std::process::id()
    ))
    .to_str()
    .unwrap()
    .to_owned()
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn pinned_plan_executes_once_and_exports_comparable_pixels() {
    let png = scratch("test.png");
    let options = scratch("options.json");
    let mut spec = json!({"grid":[13,7],"steps":7,"history":5,
                        "viewport":[162,81],"start_s":0.0,"dt_s":0.025});
    let plan = result(flow(&spec.to_string(), None));
    spec["expected_identity"] = plan["identity"].clone();
    let rendered = result(flow(&spec.to_string(), Some(&png)));
    assert_eq!(rendered["executed"], true);
    assert_eq!(rendered["guard_failures"], 0);
    assert_eq!(rendered["identity"], plan["identity"]);
    assert_eq!(rendered["plan"], plan["plan"]);
    assert_eq!(rendered["transfers"]["seed_upload"], 13 * 7 * 16);
    assert_eq!(rendered["transfers"]["step_upload"], 32 + 7 * 8);
    assert_eq!(rendered["transfers"]["clock_upload"], 7 * 8);
    assert_eq!(rendered["transfers"]["step_settings_upload"], 32);
    assert_eq!(rendered["dispatches"]["advance_batches"], 1);
    assert_eq!(rendered["transfers"]["automatic_readback"], 0);
    assert_eq!(rendered["transfers"]["guard_inspection"], 4);
    assert_eq!(rendered["transfers"]["selected_inspection"], 0);
    assert_eq!(rendered["transfers"]["pixel_export"], 162 * 81 * 4);
    assert_eq!(rendered["transfers"]["padded_export_copy"], 768 * 81);
    let config = json!({"baseline_profile":"local-flow","candidate_profile":"local-flow",
                      "channel_tolerance":0,"max_different_pixels":0});
    fs::write(&options, config.to_string()).unwrap();
    let comparison = result(
        Command::new(env!("CARGO_BIN_EXE_viz"))
            .args(["compare-png", &png, &png, &options])
            .output()
            .unwrap(),
    );
    assert_eq!(comparison["dimensions"], json!([162, 81]));
    assert_eq!(comparison["passed"], true);
    assert_eq!(comparison["different_pixels"], 0);
    fs::remove_file(png).unwrap();
    fs::remove_file(options).unwrap();
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn selected_resident_endpoints_cross_ring_wrap_and_account_for_explicit_reads() {
    for (spec, field) in [
        (HALTON_SPEC, ["gyre_u", "gyre_v"]),
        (CLUSTER_SPEC, ["cell_u", "cell_v"]),
    ] {
        let png = scratch("selected.png");
        let mut request: Value = serde_json::from_str(spec).unwrap();
        request["viewport"] = json!([256, 128]);
        request["history"] = json!(7);
        request["steps"] = json!(24);
        let plan = result(field_flow(&request.to_string(), None, field));
        request["expected_seed_sha256"] = plan["seed"]["sha256"].clone();
        request["expected_identity"] = plan["identity"].clone();
        let report = result(field_flow(&request.to_string(), Some(&png), field));
        assert_eq!(report["seed"], plan["seed"]);
        assert_eq!(
            report["selected"]["reference"],
            plan["selected"]["reference"]
        );
        assert_eq!(report["guard_failures"], 0);
        assert_eq!(report["transfers"]["automatic_readback"], 0);
        assert_eq!(report["transfers"]["guard_inspection"], 4);
        assert_eq!(report["transfers"]["selected_inspection"], 16);
        assert_eq!(report["transfers"]["seed_upload"], 1152 * 16);
        let device = &report["selected"]["device"];
        assert_eq!(device["valid"], true);
        assert_eq!(device["precision"], "f32");
        for e in device["absolute_position_error"].as_array().unwrap() {
            assert!(e.as_f64().unwrap() < 0.0002, "{device}");
        }
        assert!(
            device["absolute_midpoint_speed_error"].as_f64().unwrap() < 0.0002,
            "{device}"
        );
        eprintln!(
            "{:?}: {} selected {:?} errors {:?}",
            field, report["adapter"], report["selected"]["index"], device
        );
        fs::remove_file(png).unwrap();
    }
}
