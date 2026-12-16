//! Native checked volume-column discovery, guarded replay, and explicit transfers.
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Output, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

const SHELF: &str = "viz/examples/volume/strata.json";

fn invoke(command: &str, scene: &str, request: &Value, options: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_viz"))
        .args([command, scene, "-"])
        .args(options)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stream = child.stdin.take().unwrap();
    if let Err(error) = stream.write_all(request.to_string().as_bytes()) {
        assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
    }
    drop(stream);
    child.wait_with_output().unwrap()
}

fn success(out: Output) -> Value {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.stderr.is_empty());
    serde_json::from_slice(&out.stdout).unwrap()
}

fn error(out: Output, code: &str) {
    assert!(
        !out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(out.stdout.is_empty());
    let diagnostic: Value = serde_json::from_slice(&out.stderr).unwrap();
    assert_eq!(diagnostic["code"], code, "{diagnostic}");
}

fn request() -> Value {
    json!({"axis":2,"voxel":[10,7,7],"viewport":[257,160]})
}

fn path() -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target");
    fs::create_dir_all(&dir).unwrap();
    dir.join(format!("volume-column-{}-{unique}.png", std::process::id()))
}

#[test]
fn plan_matches_portable_profile_and_pins_the_grid_and_column() {
    for (scene, name, dimensions, value_units) in [
        ("plume", "plume_profile", [64, 56, 64], "K anomaly"),
        ("strata", "shelf_profile", [20, 14, 12], "°C"),
    ] {
        let args = request();
        let planned = success(invoke("volume-column-plan", scene, &args, &[]));
        assert_eq!(planned["executed"], false);
        assert!(planned.get("adapter").is_none());
        assert_eq!(planned["plan"]["chart"], name);
        assert_eq!(planned["units"], json!(["m", value_units]));
        assert_eq!(planned["metadata"]["dimensions"], json!(dimensions));
        assert_eq!(planned["automatic_readback_bytes"], 0);
        assert_eq!(planned["inspection"], Value::Null);
        assert_eq!(planned["export"], Value::Null);
        assert_eq!(
            planned["plan"]["axis_bytes"],
            dimensions.iter().sum::<u32>() * 4
        );
        assert_eq!(planned["optional_transfer_bytes"]["inspect_sample"], 8);
        assert_eq!(
            planned["optional_transfer_bytes"]["inspect_column"],
            4 + 4 * dimensions[2]
        );
        assert_eq!(planned["request"]["expected_grid"], planned["grid"]);
        assert_eq!(
            planned["request"]["expected_identity"],
            planned["selection"]["id"]
        );
        let oracle = success(invoke(
            "volume-profile",
            scene,
            &json!({"axis":2,"voxel":args["voxel"]}),
            &[],
        ));
        assert_eq!(oracle["grid"], planned["grid"]);
        assert_eq!(oracle["definition"], planned["plan"]["definition"]);
        assert_eq!(oracle["coordinates"], planned["selection"]["coordinates"]);
        assert_eq!(oracle["selected_row"], planned["selection"]["selected_row"]);
        assert_eq!(
            oracle["rows"].as_array().unwrap().len(),
            dimensions[2] as usize
        );
        let mut replay = planned["request"].clone();
        replay["voxel"][2] = json!(2);
        let moved = success(invoke("volume-column-plan", scene, &replay, &[]));
        assert_eq!(moved["selection"]["id"], planned["selection"]["id"]);
        assert_ne!(
            moved["selection"]["coordinates"],
            planned["selection"]["coordinates"]
        );
        replay["voxel"][0] = json!(3);
        error(invoke("volume-column-plan", scene, &replay, &[]), "E_STALE");
    }
    let named = success(invoke("volume-column-plan", "strata", &request(), &[]));
    let local = success(invoke("volume-column-plan", SHELF, &request(), &[]));
    assert_eq!(named["grid"], local["grid"]);
    assert_eq!(named["sample_sha256"], local["sample_sha256"]);
    assert_ne!(named["plan"]["definition"], local["plan"]["definition"]);
    assert_eq!(local["plan"]["chart"], "voxel_profile");
    assert_eq!(local["scene"], "local");
    error(
        invoke("volume-column-plan", "plume", &named["request"], &[]),
        "E_STALE",
    );
}

#[test]
fn rejects_invalid_request_flags_and_existing_outputs_before_opening_a_device() {
    for (request, code) in [
        (json!({"axis":3,"voxel":[1,1,1]}), "E_VOLUME_COLUMN"),
        (json!({"axis":0,"voxel":[20,0,0]}), "E_VOLUME_COLUMN"),
        (
            json!({"axis":0,"voxel":[0,0,0],"viewport":[127,128]}),
            "E_VOLUME_COLUMN",
        ),
        (
            json!({"axis":0,"voxel":[0,0,0],"viewport":[4096,4096]}),
            "E_VOLUME",
        ),
        (json!({"axis":0.5,"voxel":[1,1,1]}), "E_JSON"),
        (json!({"axis":0,"voxel":[1,1,1],"extra":true}), "E_JSON"),
        (json!({"axis":0}), "E_JSON"),
    ] {
        error(invoke("volume-column-plan", "strata", &request, &[]), code);
    }
    error(
        invoke("volume-column-plan", "strata", &request(), &["--inspect"]),
        "E_USAGE",
    );
    for options in [
        &["--inspect", "12"][..],
        &["--inspect", "-1"][..],
        &["--inspect", "--inspect"][..],
        &["--png", "--inspect"][..],
    ] {
        let code = if options.last() == Some(&"12") {
            "E_VOLUME_COLUMN"
        } else {
            "E_USAGE"
        };
        error(invoke("volume-column", "strata", &request(), options), code);
    }
    let existing = path();
    fs::write(&existing, b"unchanged").unwrap();
    error(
        invoke(
            "volume-column",
            "strata",
            &request(),
            &["--png", existing.to_str().unwrap()],
        ),
        "E_IO",
    );
    assert_eq!(fs::read(&existing).unwrap(), b"unchanged");
    fs::remove_file(existing).unwrap();
    error(
        invoke("volume-column-plan", "-", &request(), &[]),
        "E_USAGE",
    );
}

#[test]
#[ignore = "requires native WebGPU"]
fn native_column_only_maps_requested_sample_words_or_pixels() {
    let args = request();
    let full = success(invoke("volume-column", "strata", &args, &[]));
    assert_eq!(full["executed"], true);
    assert_eq!(full["producer_draws"], 0);
    assert_eq!(full["activity"]["submissions"], 1);
    assert_eq!(full["activity"]["passes"], 1);
    assert_eq!(full["activity"]["draws"], 1);
    assert_eq!(full["inspection"], Value::Null);
    assert_eq!(full["export"], Value::Null);
    assert_eq!(full["transfers"]["texture_upload_bytes"], 13440);
    assert_eq!(full["transfers"]["axis_upload_bytes"], 184);
    assert_eq!(full["transfers"]["selector_upload_bytes"], 16);
    assert_eq!(full["transfers"]["inspection_bytes"], 0);
    assert_eq!(full["transfers"]["automatic_readback_bytes"], 0);
    let oracle = success(invoke(
        "volume-profile",
        "strata",
        &json!({"axis":2,"voxel":args["voxel"]}),
        &[],
    ));
    let all = success(invoke(
        "volume-column",
        "strata",
        &full["request"],
        &["--inspect"],
    ));
    assert_eq!(all["inspection"]["input_bits_verified"], true);
    assert_eq!(all["inspection"]["readback_bytes"], 52);
    for (index, (actual, expected)) in all["inspection"]["samples"]
        .as_array()
        .unwrap()
        .iter()
        .zip(oracle["rows"].as_array().unwrap())
        .enumerate()
    {
        assert_eq!(actual["position"], expected[0]);
        assert_eq!(
            actual["bits"],
            (expected[1].as_f64().unwrap() as f32).to_bits()
        );
        assert_eq!(actual["voxel"], json!([10, 7, index]));
    }
    let file = path();
    let one = success(invoke(
        "volume-column",
        "strata",
        &full["request"],
        &["--inspect", "7", "--png", file.to_str().unwrap()],
    ));
    assert_eq!(
        one["inspection"]["samples"],
        json!([all["inspection"]["samples"][7]])
    );
    assert_eq!(one["transfers"]["inspection_bytes"], 8);
    assert_eq!(one["transfers"]["export_rgba_bytes"], 257 * 160 * 4);
    assert_eq!(one["transfers"]["export_staging_bytes"], 1280 * 160);
    assert_eq!(one["transfers"]["automatic_readback_bytes"], 0);
    let png = fs::read(&file).unwrap();
    assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 257);
    assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 160);
    fs::remove_file(file).unwrap();
}
