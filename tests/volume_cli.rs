//! File and stdin round trips through the public, guarded volume commands.
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    process::{Command, Output, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

const SHELF: &str = "viz/examples/volume/strata.json";
const REQUEST: &str = "examples/volume/view.json";
const SURFACE_REQUEST: &str = "examples/volume/surface.json";

fn invoke(data: &str, request: &str, stdin: &[u8], png: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_viz"));
    command.args([
        if png.is_some() {
            "volume"
        } else {
            "volume-plan"
        },
        data,
        request,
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
    let mut pipe = child.stdin.take().unwrap();
    if let Err(error) = pipe.write_all(stdin) {
        assert_eq!(error.kind(), std::io::ErrorKind::BrokenPipe);
    }
    drop(pipe);
    child.wait_with_output().unwrap()
}

fn checked(data: &str, request: &Value, png: Option<&str>) -> Value {
    let out = invoke(data, "-", request.to_string().as_bytes(), png);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn rejected(out: Output) -> Value {
    assert!(
        !out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(out.stdout.is_empty());
    serde_json::from_slice(&out.stderr).unwrap()
}

fn path() -> String {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    fs::create_dir_all(&dir).unwrap();
    dir.join(format!("volume-{}-{unique}.png", std::process::id()))
        .to_str()
        .unwrap()
        .to_owned()
}

#[test]
fn independently_pinned_grids_views_and_inspection() {
    let spec: Value = serde_json::from_slice(&fs::read(REQUEST).unwrap()).unwrap();
    let shelf = checked(SHELF, &spec, None);
    let plume = checked("plume", &spec, None);
    assert_eq!(shelf["metadata"]["title"], "Shelf thermocline");
    assert_eq!(shelf["field_id"], Value::Null);
    assert_eq!(plume["field_id"], viz_runtime::volume::THERMAL_FIELD_ID);
    assert_eq!(plume["source"], "std::geometry::thermal_plume");
    assert_ne!(plume["plan"]["grid"], shelf["plan"]["grid"]);
    assert_eq!(plume["plan"]["shader_hash"], shelf["plan"]["shader_hash"]);
    assert_eq!(plume["plan"]["texture_bytes"], 64 * 56 * 64 * 4);
    assert_eq!(shelf["plan"]["texture_bytes"], 20 * 14 * 12 * 4);
    assert_eq!(shelf["voxel"]["coordinates"], json!([-12.0, 10.0, -30.0]));
    for (input, report) in [(SHELF, &shelf), ("plume", &plume)] {
        assert_eq!(report["executed"], false);
        assert_eq!(report["voxel"]["device_checked"], false);
        assert_eq!(report["plan"]["automatic_readback_bytes"], 0);
        assert_eq!(report["uniforms"].as_array().unwrap().len(), 16);
        assert_eq!(report["plan"]["uniform_bytes"], 64);
        assert_eq!(report["plan"]["texture"], "r32float");
        assert!(report.get("transfers").is_none());
        let again = checked(input, &report["request"], None);
        assert_eq!(again["identity"], report["identity"]);
        assert_eq!(again["plan"], report["plan"]);
    }
    let out = path();
    for (data, spec) in [
        ("plume", shelf["request"].clone()),
        (SHELF, {
            let mut s = shelf["request"].clone();
            s["view"]["clip"] = json!([2, 5]);
            s
        }),
        (SHELF, {
            let mut s = shelf["request"].clone();
            s["inspect"][0] = json!(5);
            s
        }),
        (SHELF, {
            let mut s = shelf["request"].clone();
            s["viewport"][1] = json!(322);
            s
        }),
    ] {
        let reason = rejected(invoke(data, "-", spec.to_string().as_bytes(), Some(&out)));
        assert_eq!(reason["code"], "E_STALE");
        assert_eq!(reason["details"]["expected"], shelf["identity"]);
    }
    assert!(!std::path::Path::new(&out).exists());
}

#[test]
fn rejects_bad_local_data_views_and_existing_output_before_device_access() {
    let original: Value = serde_json::from_slice(&fs::read(SHELF).unwrap()).unwrap();
    let mut data = original.clone();
    for (key, value) in [
        ("unknown", json!("ignored?")),
        ("data_base64", json!("----")),
        ("data_base64", json!("AAAA")),
        ("order", json!("z-fastest")),
        ("dimensions", json!([2, 3, 129])),
        ("spacing", json!([0., 2., 3.])),
        ("provenance", json!(" ")),
        ("spatial_units", json!("deg")),
    ] {
        data[key] = value;
        let error = rejected(invoke("-", REQUEST, data.to_string().as_bytes(), None));
        assert!(
            matches!(error["code"].as_str(), Some("E_VOLUME" | "E_JSON")),
            "{error}"
        );
        data = original.clone();
    }
    let mut larger = fs::read(SHELF).unwrap();
    larger.resize(viz_runtime::volume::MAX_VOLUME_FILE_BYTES + 1, b' ');
    assert_eq!(
        rejected(invoke("-", REQUEST, &larger, None))["code"],
        "E_VOLUME"
    );
    assert_eq!(rejected(invoke("-", "-", b"", None))["code"], "E_USAGE");
    for s in [
        json!({"viewport":[0,2]}),
        json!({"viewport":[4096,4096]}),
        json!({"viewport":[23,17],"inspect":[20,0,0]}),
        json!({"viewport":[23,17],"view":{"yaw":0,"pitch":0,"zoom":1,"opacity":0.5,"threshold":1e12}}),
    ] {
        let error = rejected(invoke(SHELF, "-", s.to_string().as_bytes(), None));
        assert_eq!(error["code"], "E_VOLUME");
    }
    let out = path();
    fs::write(&out, b"preserve").unwrap();
    assert_eq!(
        rejected(invoke(SHELF, REQUEST, b"", Some(&out)))["code"],
        "E_IO"
    );
    assert_eq!(fs::read(&out).unwrap(), b"preserve");
    fs::remove_file(out).unwrap();
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn hardware_uses_guarded_data_and_separates_voxel_and_png_exports() {
    for data in [SHELF, "plume"] {
        let report = checked(data, &json!({"viewport":[189,127],"inspect":[9,7,5]}), None);
        let out = path();
        let result = checked(data, &report["request"], Some(&out));
        assert_eq!(result["executed"], true);
        assert_eq!(result["identity"], report["identity"]);
        assert_eq!(result["render_submissions"], 1);
        assert_eq!(result["voxel"]["device_checked"], true);
        assert_eq!(result["voxel"]["bits"], report["voxel"]["bits"]);
        let transfers = &result["transfers"];
        assert_eq!(transfers["texture_upload"], report["plan"]["texture_bytes"]);
        assert_eq!(transfers["view_upload"], 64);
        assert_eq!(transfers["automatic_readback"], 0);
        assert_eq!(transfers["voxel_inspection"], 4);
        assert_eq!(transfers["pixel_export"], 189 * 127 * 4);
        assert_eq!(transfers["padded_export_copy"], 768 * 127);
        let png = fs::read(&out).unwrap();
        assert_eq!(transfers["png_bytes"], png.len());
        let mut reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        let mut image = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut image).unwrap();
        assert_eq!([info.width, info.height], [189, 127]);
        assert!(image.as_chunks::<4>().0.iter().any(|p| p[0] > 64));
        assert!(image.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        fs::remove_file(out).unwrap();
    }
}

#[test]
fn surface_plan_pins_style_and_view_but_keeps_quad_inspection_optional() {
    for data in [SHELF, "plume"] {
        let output = invoke(data, SURFACE_REQUEST, b"", None);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let surface: Value = serde_json::from_slice(&output.stdout).unwrap();
        let mut no_inspect = surface["request"].clone();
        no_inspect
            .as_object_mut()
            .unwrap()
            .remove("inspect_surface");
        let replay = checked(data, &no_inspect, None);
        assert_eq!(surface["identity"], replay["identity"]);
        assert_eq!(surface["request"]["style"], "surface");
        assert_eq!(surface["request"]["inspect_surface"], true);
        assert!(replay["request"].get("inspect_surface").is_none());
        assert_eq!(surface["executed"], false);
        assert!(surface["surface_inspection"].is_null());
        assert!(surface.get("transfers").is_none());
        assert_eq!(surface["plan"]["max_steps"], 0);
        assert_eq!(surface["plan"]["automatic_readback_bytes"], 0);

        let dims: [u32; 3] = serde_json::from_value(surface["plan"]["dimensions"].clone()).unwrap();
        let [nx, ny, nz] = dims.map(u64::from);
        let shape = &surface["plan"]["surface"];
        let point_bytes = (nx + 1) * (ny + 1) * (nz + 1) * 32;
        let edge_bytes = ((nx - 1) * ny * nz + (ny - 1) * nx * nz + (nz - 1) * nx * ny) * 4;
        let depth_bytes = 481 * 321 * 4;
        assert_eq!(shape["cells"], json!(dims.map(|n| n + 1)));
        assert_eq!(shape["dispatch"], json!(dims.map(|n| (n + 1).div_ceil(4))));
        assert_eq!(shape["point_bytes"], point_bytes);
        assert_eq!(shape["edge_bytes"], edge_bytes);
        assert_eq!(shape["indirect_bytes"], 16);
        assert_eq!(shape["depth_format"], "depth24plus");
        assert_eq!(shape["depth_bytes"], depth_bytes);
        assert_eq!(
            surface["surface_memory"]["additional_logical_bytes"],
            point_bytes + edge_bytes + 16 + depth_bytes
        );
        assert_eq!(
            surface["uniforms"][7].as_f64().unwrap(),
            (nx + 256 * ny + 65_536 * nz) as f64
        );

        let mut ray_request = no_inspect.clone();
        ray_request["style"] = json!("ray_march");
        let out = path();
        assert_eq!(
            rejected(invoke(
                data,
                "-",
                ray_request.to_string().as_bytes(),
                Some(&out)
            ))["code"],
            "E_STALE"
        );
        ray_request
            .as_object_mut()
            .unwrap()
            .remove("expected_identity");
        let ray = checked(data, &ray_request, None);
        assert!(ray["plan"]["surface"].is_null());
        assert_eq!(ray["plan"]["passes"], json!(["ray_march"]));
        assert!(ray["request"].get("style").is_none());
        assert_ne!(surface["plan"]["shader_hash"], ray["plan"]["shader_hash"]);
        assert_ne!(surface["identity"], ray["identity"]);
        assert_eq!(surface["plan"]["grid"], ray["plan"]["grid"]);
        for changed in [
            ("viewport", json!([480, 321])),
            ("inspect", json!([10, 7, 5])),
            ("view", {
                let mut view = surface["request"]["view"].clone();
                view["threshold"] = surface["plan"]["range"][0].clone();
                view
            }),
        ] {
            let mut guarded = no_inspect.clone();
            guarded[changed.0] = changed.1;
            assert_eq!(
                rejected(invoke(
                    data,
                    "-",
                    guarded.to_string().as_bytes(),
                    Some(&out)
                ))["code"],
                "E_STALE"
            );
        }
        assert!(!std::path::Path::new(&out).exists());
    }
}

#[test]
fn invalid_surface_requests_stop_before_device_access() {
    let out = path();
    for (request, code) in [
        (
            json!({"viewport":[189,127],"inspect_surface":true}),
            "E_VOLUME",
        ),
        (json!({"viewport":[189,127],"style":"polygon"}), "E_JSON"),
        (
            json!({"viewport":[189,127],"style":"surface","inspect_surface":1}),
            "E_JSON",
        ),
        (json!({"viewport":[0,127],"style":"surface"}), "E_VOLUME"),
    ] {
        let rejected = rejected(invoke(
            SHELF,
            "-",
            request.to_string().as_bytes(),
            Some(&out),
        ));
        assert_eq!(rejected["code"], code);
    }
    assert!(!std::path::Path::new(&out).exists());
}

/// A quad belongs to one crossed adjacent sample pair. Count only the true
/// input-grid edges. Ghost cells extend the output without adding sample pairs.
fn surface_quads(grid: &viz_lang_compiler::VolumeGrid, level: f32) -> usize {
    let [nx, ny, nz] = grid.dimensions().map(|n| n as usize);
    let strides = [1, nx, nx * ny];
    grid.values()
        .iter()
        .enumerate()
        .map(|(i, &a)| {
            let at = [i % nx, i / nx % ny, i / (nx * ny)];
            [nx, ny, nz]
                .into_iter()
                .enumerate()
                .filter(|&(axis, n)| {
                    at[axis] + 1 < n
                        && ((a >= level) != (grid.values()[i + strides[axis]] >= level))
                })
                .count()
        })
        .sum()
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn hardware_surface_replays_separate_count_voxel_and_odd_width_png() {
    use viz_runtime::volume::{embedded_grid, thermal_grid};
    for (data, grid) in [
        (
            SHELF,
            embedded_grid(include_bytes!("../viz/examples/volume/strata.json")).unwrap(),
        ),
        ("plume", thermal_grid().unwrap()),
    ] {
        let plan = checked(
            data,
            &json!({"viewport":[189,127],"style":"surface","inspect":[9,7,5]}),
            None,
        );
        let mut request = plan["request"].clone();
        // Including the optional read in a browser-authored replay does not
        // require replacing its pinned frame identity.
        request["inspect_surface"] = json!(true);
        let out = path();
        let drawn = checked(data, &request, Some(&out));
        let expected = surface_quads(&grid, request["view"]["threshold"].as_f64().unwrap() as f32);
        assert!(expected > 0);
        assert_eq!(drawn["identity"], plan["identity"]);
        assert_eq!(drawn["plan"], plan["plan"]);
        assert_eq!(drawn["voxel"]["bits"], plan["voxel"]["bits"]);
        assert_eq!(drawn["voxel"]["device_checked"], true);
        assert_eq!(drawn["render_submissions"], 1);
        assert_eq!(drawn["surface_execution"]["extractions"], 1);
        assert_eq!(drawn["surface_execution"]["draws"], 1);
        assert_eq!(
            drawn["surface_execution"]["allocated_logical_bytes"],
            plan["surface_memory"]["additional_logical_bytes"]
        );
        assert_eq!(
            drawn["surface_inspection"],
            json!({"quad_count":expected,"readback_bytes":4})
        );
        assert!(drawn["timing_ms"]["surface_inspection"].as_f64().is_some());
        let transfers = &drawn["transfers"];
        assert_eq!(transfers["texture_upload"], plan["plan"]["texture_bytes"]);
        assert_eq!(transfers["view_upload"], 64);
        assert_eq!(transfers["automatic_readback"], 0);
        assert_eq!(transfers["voxel_inspection"], 4);
        assert_eq!(transfers["surface_inspection"], 4);
        assert_eq!(transfers["pixel_export"], 189 * 127 * 4);
        assert_eq!(transfers["padded_export_copy"], 768 * 127);
        let png = fs::read(&out).unwrap();
        assert_eq!(transfers["png_bytes"], png.len());
        let mut reader = png::Decoder::new(std::io::Cursor::new(png))
            .read_info()
            .unwrap();
        let mut image = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut image).unwrap();
        assert_eq!([info.width, info.height], [189, 127]);
        assert!(image.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        fs::remove_file(out).unwrap();
    }
    let plan = checked(
        SHELF,
        &json!({"viewport":[189,127],"style":"surface"}),
        None,
    );
    let out = path();
    let uninspected = checked(SHELF, &plan["request"], Some(&out));
    assert_eq!(uninspected["transfers"]["surface_inspection"], 0);
    assert_eq!(uninspected["transfers"]["voxel_inspection"], 0);
    assert!(uninspected["surface_inspection"].is_null());
    assert!(uninspected["timing_ms"].get("surface_inspection").is_none());
    let default_surface = fs::read(&out).unwrap();
    fs::remove_file(&out).unwrap();
    let mut empty = plan["request"].clone();
    empty.as_object_mut().unwrap().remove("expected_identity");
    empty["view"]["threshold"] = plan["plan"]["range"][0].clone();
    empty["inspect_surface"] = json!(true);
    let result = checked(SHELF, &empty, Some(&out));
    assert_eq!(
        result["surface_inspection"],
        json!({"quad_count":0,"readback_bytes":4})
    );
    assert_eq!(result["transfers"]["automatic_readback"], 0);
    assert_ne!(fs::read(&out).unwrap(), default_surface);
    fs::remove_file(out).unwrap();
}

fn profile(data: &str, request: &Value) -> Output {
    let mut process = Command::new(env!("CARGO_BIN_EXE_viz"))
        .args(["volume-profile", data, "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(process.stdin.take().unwrap(), request).unwrap();
    process.wait_with_output().unwrap()
}

fn checked_profile(data: &str, request: &Value) -> Value {
    let output = profile(data, request);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn profile_guards_are_tied_to_the_grid_axis_and_selected_row() {
    let spec = json!({"axis":0,"voxel":[9,7,5]});
    let cut = checked_profile("strata", &spec);
    let local = checked_profile(SHELF, &spec);
    assert_eq!(cut["rows"], local["rows"]);
    assert_eq!(cut["grid"], local["grid"]);
    assert_eq!(cut["units"], json!(["m", "°C"]));
    assert_eq!(cut["rows"].as_array().unwrap().len(), 20);
    assert_eq!(cut["rows"][9][0], -12.);
    assert_eq!(cut["coordinates"], json!([-12., 10., -30.]));
    assert_eq!(cut["selected_row"], 9);
    assert_eq!(local["chart"], "voxel_profile");
    assert_ne!(cut["identity"], local["identity"]);
    let replay = &cut["request"];
    assert_eq!(checked_profile("strata", replay), cut);
    for patched in [
        json!({"axis":2}),
        json!({"voxel":[10,7,5]}),
        json!({"expected_grid":"drift"}),
    ] {
        let mut changed = replay.clone();
        changed
            .as_object_mut()
            .unwrap()
            .extend(patched.as_object().unwrap().clone());
        assert_eq!(rejected(profile("strata", &changed))["code"], "E_STALE");
    }
    assert_eq!(rejected(profile(SHELF, replay))["code"], "E_STALE");
    assert_eq!(
        rejected(profile("strata", &json!({"axis":3})))["code"],
        "E_VOLUME_PROFILE"
    );
    assert_eq!(
        rejected(profile("strata", &json!({"axis":0,"voxel":[20,0,0]})))["code"],
        "E_VOLUME"
    );
    assert_eq!(
        rejected(profile("strata", &json!({"axis":1,"extra":true})))["code"],
        "E_JSON"
    );
}

#[test]
fn profile_preserves_local_units_and_uses_centres_in_x_fastest_order() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let file = path() + ".json";
    let values: [f32; 8] = [-0., -2.25, 3., 4., 5., 6., 7., 8.5];
    let input = json!({
        "format":"viz-volume@1","title":"Local cut","provenance":"Synthetic ordered cube",
        "data_kind":"synthetic","frame":"local-cartesian-z-up","order":"x-fastest",
        "sample_type":"float32-le","spatial_units":"km","value_units":"µS/cm",
        "dimensions":[2,2,2],"origin":[-1.,0.5,-2.],"spacing":[1.,0.25,2.],
        "extent":[[-1.,0.],[0.5,0.75],[-2.,0.]],
        "data_base64":STANDARD.encode(values.into_iter().flat_map(f32::to_le_bytes).collect::<Vec<_>>())
    });
    fs::write(&file, input.to_string()).unwrap();
    for (axis, expected) in [
        json!([[-1., 7.], [0., 8.5]]),
        json!([[0.5, 6.], [0.75, 8.5]]),
        json!([[-2., 4.], [0., 8.5]]),
    ]
    .into_iter()
    .enumerate()
    {
        let cut = checked_profile(&file, &json!({"axis":axis,"voxel":[1,1,1]}));
        assert_eq!(cut["rows"], expected);
        assert_eq!(cut["units"], json!(["km", "µS/cm"]));
        assert_eq!(cut["field_id"], Value::Null);
    }
    fs::remove_file(file).unwrap();
}
