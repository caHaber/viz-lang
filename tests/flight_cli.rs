//! Replay a checked telemetry request against the exact authored JSON bytes.
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};

const BASIN: &str = "viz/examples/aircraft/basin.json";
const SPEC: &str = "examples/flight/basin.json";

fn run(data: &str, spec: &str, input: &str, success: bool) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_viz"))
        .args(["flight-plan", data, spec])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Err(e) = child.stdin.take().unwrap().write_all(input.as_bytes()) {
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe);
    }
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.success(),
        success,
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    if success {
        assert!(out.stderr.is_empty());
        serde_json::from_slice(&out.stdout).unwrap()
    } else {
        assert!(out.stdout.is_empty());
        serde_json::from_slice(&out.stderr).unwrap()
    }
}

#[test]
fn replay_pins_chart_identity_source_bytes_frames_and_requested_time() {
    let raw = fs::read_to_string(BASIN).unwrap();
    let plan = run(BASIN, SPEC, "", true);
    assert_eq!(run("-", SPEC, &raw, true), plan);
    assert_eq!(plan["format"], "viz-lang:flight-plan@1");
    assert_eq!(plan["input_bytes"], raw.len());
    assert_eq!(plan["table"]["source_frame"]["id"], "local_ned");
    assert_eq!(plan["table"]["position_frame"], "local_enu");
    assert_eq!(plan["chart"]["units"], json!(["m", "m", "m"]));
    assert_eq!(
        plan["sample"]["values"]["position"],
        json!([-1975., -3550., 880.])
    );
    assert_eq!(plan["table"]["elapsed"][1], 35.);
    assert_eq!(plan["chart"]["points_per_series"], 13);
    assert_eq!(plan["table"]["rows"][0], json!([-2600., -4200., 820.]));
    let replay = plan["request_json"].as_str().unwrap();
    assert_eq!(run(BASIN, "-", replay, true), plan);
    for (key, value) in [
        ("chart", json!("coastal_speed")),
        ("elapsed", json!(99.0)),
        ("expected_frame", Value::Null),
    ] {
        let mut changed = plan["request"].clone();
        changed[key] = value;
        assert_eq!(
            run(BASIN, "-", &changed.to_string(), false)["code"],
            "E_FLIGHT_STALE"
        );
    }
    let different_bytes = viz_runtime::flight_plan::flight_plan(&(raw + " "), replay).unwrap_err();
    assert_eq!(different_bytes.code, "E_FLIGHT_STALE");
    let second = run(
        "viz/examples/aircraft/coastal.json",
        "examples/flight/coastal.json",
        "",
        true,
    );
    assert_eq!(second["chart"]["points_per_series"], 34);
    assert_eq!(
        second["chart"]["series"],
        json!(["True airspeed", "Wind speed"])
    );
    assert_eq!(second["table"]["columns"][2]["unit"], "m/s");
    assert_eq!(second["metadata"]["frame"]["id"], "local_enu");
    assert_ne!(second["identity"], plan["identity"]);
}

#[test]
fn rejects_ambiguous_requests_invalid_frames_and_oversized_inputs() {
    let spec: Value = serde_json::from_str(&fs::read_to_string(SPEC).unwrap()).unwrap();
    let mut frame = spec.clone();
    frame["expected_frame"]["origin"] = json!("Other origin");
    let mut field = spec.clone();
    field["expected_frame"]["orgin"] = json!("typo");
    for invalid in [
        frame,
        field,
        json!({"chart":"coastal_speed"}),
        json!({"chart":"basin_path","elapsed":0,"speed":4}),
    ] {
        assert_eq!(
            run(BASIN, "-", &invalid.to_string(), false)["code"],
            "E_FLIGHT"
        );
    }
    assert_eq!(
        run(BASIN, "-", &" ".repeat(16_385), false)["code"],
        "E_FLIGHT"
    );
    assert_eq!(
        run("-", SPEC, &" ".repeat(1_048_577), false)["code"],
        "E_FLIGHT"
    );
    assert_eq!(run("-", "-", "", false)["code"], "E_USAGE");
}
