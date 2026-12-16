use serde_json::{Value, json};
use viz_runtime::flight::{
    FlightAxes, FlightFrame, FlightProjection, FlightScene, FlightVerticalReference,
    MAX_FLIGHT_BYTES, MAX_FLIGHT_ROWS, check_flight_scene,
};

const COASTAL: &str = include_str!("../examples/aircraft/coastal.json");
const BASIN: &str = include_str!("../examples/aircraft/basin.json");

fn close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= 1e-10 * expected.abs().max(1.0),
        "actual {actual:.17}, expected {expected:.17}"
    );
}

fn entry(scene: &FlightScene, source_row: &Value, index: usize, ned: bool) {
    let row = scene.timeline()[index];
    let get = |field: &str| source_row[field].as_f64().unwrap();
    for (actual, name) in [
        (row.t, "t"),
        (row.heading, "heading"),
        (row.pitch, "pitch"),
        (row.bank, "bank"),
        (row.airspeed, "airspeed"),
        (row.wind_from, "wind_from"),
        (row.wind_speed, "wind_speed"),
    ] {
        assert_eq!(actual.to_bits(), get(name).to_bits(), "row {index}, {name}");
    }
    let pos = |axis: usize| source_row["position"][axis].as_f64().unwrap();
    let expected = if ned {
        [pos(1), pos(0), -pos(2)]
    } else {
        [pos(0), pos(1), pos(2)]
    };
    assert_eq!(row.position.map(f64::to_bits), expected.map(f64::to_bits));
}

fn independent_sample(scene: &FlightScene, raw: &Value, t: f64, ned: bool) {
    let rows = raw["rows"].as_array().unwrap();
    let s = scene.sample(t).unwrap();
    let mut left = 0;
    for (i, pair) in rows.windows(2).enumerate() {
        if pair[0]["t"].as_f64().unwrap() <= t {
            left = i;
        } else {
            break;
        }
    }
    let [a, b] = [&rows[left], &rows[left + 1]];
    let [t0, t1] = [a, b].map(|r| r["t"].as_f64().unwrap());
    let f = (t - t0) / (t1 - t0);
    let mix = |x, y| (1.0 - f) * x + f * y;
    let coordinate = |axis| {
        let j = if ned && axis < 2 { 1 - axis } else { axis };
        let value = |r: &Value| r["position"][j].as_f64().unwrap();
        let sign = if ned && axis == 2 { -1.0 } else { 1.0 };
        (sign * value(a), sign * value(b))
    };
    for (axis, position) in s.position.into_iter().enumerate() {
        let (x, y) = coordinate(axis);
        close(position, mix(x, y));
    }
    let (u0, u1) = coordinate(2);
    close(s.vertical, (u1 - u0) / (t1 - t0));
    let field = |name: &str, row: &Value| row[name].as_f64().unwrap();
    for (actual, name) in [
        (s.pitch, "pitch"),
        (s.bank, "bank"),
        (s.airspeed, "airspeed"),
        (s.wind_speed, "wind_speed"),
    ] {
        close(actual, mix(field(name, a), field(name, b)));
    }
    for (actual, name) in [(s.heading, "heading"), (s.wind_from, "wind_from")] {
        let start = field(name, a);
        let unwrapped = field(name, b);
        let end = [unwrapped - 360.0, unwrapped, unwrapped + 360.0]
            .into_iter()
            .min_by(|x, y| (x - start).abs().total_cmp(&(y - start).abs()))
            .unwrap();
        let expected = (mix(start, end) + 360.0) % 360.0;
        let difference = (actual - expected).abs();
        close(difference.min(360.0 - difference), 0.0);
    }
}

#[test]
fn both_bundled_profiles_and_tables_follow_their_declared_frames() {
    for (source, axis, n, chart_source, projection, expected_columns, expected_units) in [
        (
            COASTAL,
            FlightAxes::LocalEnu,
            34,
            include_str!("../examples/coastal_speed.viz"),
            FlightProjection::CoastalSpeed,
            ["elapsed", "airspeed", "wind"],
            ["s", "m/s", "m/s"],
        ),
        (
            BASIN,
            FlightAxes::LocalNed,
            13,
            include_str!("../examples/basin_path.viz"),
            FlightProjection::BasinPath,
            ["east", "north", "up"],
            ["m", "m", "m"],
        ),
    ] {
        let raw: Value = serde_json::from_str(source).unwrap();
        let origin = raw["frame"]["origin"].as_str().unwrap().to_owned();
        let required = FlightFrame {
            id: axis,
            origin,
            vertical_reference: FlightVerticalReference::HeightAboveLocalOrigin,
        };
        let scene = check_flight_scene(source, Some(&required)).unwrap();
        let metadata = scene.metadata();
        assert_eq!(metadata.row_count, n);
        assert_eq!(metadata.position_frame, FlightAxes::LocalEnu);
        assert_eq!(metadata.profile.frame, required);
        assert_eq!(metadata.profile.provenance.license, "CC0-1.0");
        assert_eq!(scene.raw(), source);
        assert!(
            serde_json::to_value(&metadata)
                .unwrap()
                .get("timeline")
                .is_none()
        );
        assert!(
            serde_json::to_value(&metadata)
                .unwrap()
                .get("raw")
                .is_none()
        );
        let length = metadata
            .profile
            .lighting
            .key_enu
            .iter()
            .map(|v| v * v)
            .sum::<f64>()
            .sqrt();
        close(length, 1.0);
        for (i, row) in raw["rows"].as_array().unwrap().iter().enumerate() {
            entry(&scene, row, i, axis == FlightAxes::LocalNed);
            let t = row["t"].as_f64().unwrap();
            independent_sample(&scene, &raw, t, axis == FlightAxes::LocalNed);
            if let Some(next) = scene.timeline().get(i + 1) {
                independent_sample(
                    &scene,
                    &raw,
                    (t + next.t) / 2.0,
                    axis == FlightAxes::LocalNed,
                );
            }
        }
        let first = scene.sample(-1.0e30).unwrap();
        let last = scene.sample(1.0e30).unwrap();
        assert_eq!(first.position, scene.timeline()[0].position);
        assert_eq!(last.position, scene.timeline()[n - 1].position);
        assert_eq!(first.t, 0.0);
        assert_eq!(last.t, metadata.duration);
        let table = scene.project(projection);
        assert_eq!(table.columns.map(|c| c.name), expected_columns);
        assert_eq!(table.columns.map(|c| c.unit), expected_units);
        assert_eq!(table.source_frame, &required);
        assert_eq!(table.rows.len(), n);
        let program = viz_lang_compiler::parse(chart_source).unwrap();
        let def = &program[table.chart];
        assert_eq!(
            def.params
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            expected_columns
        );
        for (i, row) in scene.timeline().iter().enumerate() {
            assert_eq!(table.elapsed[i].to_bits(), row.t.to_bits());
            let tuple = match projection {
                FlightProjection::CoastalSpeed => [row.t, row.airspeed, row.wind_speed],
                FlightProjection::BasinPath => row.position,
            };
            assert_eq!(table.rows[i].map(f64::to_bits), tuple.map(f64::to_bits));
        }
    }
}

#[test]
fn exact_raw_request_source_and_parameter_identity() {
    let scene = check_flight_scene(COASTAL, None).unwrap();
    let basin = check_flight_scene(BASIN, None).unwrap();
    let raw = format!("\n{COASTAL}");
    let reformatted = check_flight_scene(&raw, None).unwrap();
    let expected = scene.metadata().profile.frame.clone();
    let expected_json = json!({
        "id": "local_enu",
        "origin": "Fictional coastal survey origin",
        "vertical_reference": "height_above_local_origin"
    });
    assert_eq!(serde_json::to_value(&expected).unwrap(), expected_json);
    assert_eq!(
        serde_json::from_value::<FlightFrame>(expected_json.clone()).unwrap(),
        expected
    );
    let mut typo = expected_json;
    typo["vertical_referance"] = json!("height_above_local_origin");
    assert!(serde_json::from_value::<FlightFrame>(typo).is_err());
    let constrained = check_flight_scene(COASTAL, Some(&expected)).unwrap();
    assert_eq!(
        scene.identity().raw_sha256,
        "89fcf18a46eebfbec4995ab0c116554ef62f6365b8a1b76cac78d50c5bb82750"
    );
    assert_eq!(
        basin.identity().raw_sha256,
        "417d1f9ad59c1d0a688f5657b75910ec511411d2857adbd4be604a1b4d05ce0c"
    );
    assert_eq!(reformatted.raw(), raw);
    assert_ne!(
        scene.identity().raw_sha256,
        reformatted.identity().raw_sha256
    );
    assert_ne!(
        scene.identity().request_id,
        reformatted.identity().request_id
    );
    assert_eq!(scene.identity().source_id, reformatted.identity().source_id);
    assert_ne!(scene.identity().source_id, basin.identity().source_id);
    assert_eq!(
        scene.identity().raw_sha256,
        constrained.identity().raw_sha256
    );
    assert_ne!(
        scene.identity().request_id,
        constrained.identity().request_id
    );
    assert_ne!(
        scene.sample_request_id(0.0).unwrap(),
        scene.sample_request_id(-0.0).unwrap()
    );
    assert_ne!(
        scene.sample_request_id(0.0).unwrap(),
        scene.sample_request_id(1.0).unwrap()
    );
    assert_ne!(
        scene.projection_request_id(FlightProjection::CoastalSpeed),
        scene.projection_request_id(FlightProjection::BasinPath)
    );
    assert!(check_flight_scene(BASIN, Some(&expected)).is_err());
    let mut other_origin = expected;
    other_origin.origin.push(' ');
    assert!(check_flight_scene(COASTAL, Some(&other_origin)).is_err());
}

#[test]
fn wrap_ties_signed_zero_and_piecewise_vertical_rate() {
    let mut raw: Value = serde_json::from_str(BASIN).unwrap();
    raw["rows"] = serde_json::from_str(r#"[
        {"t": -0.0,"position":[-0.0,0.0,-0.0],"heading":-0.0,"pitch":-0.0,"bank":-0.0,"airspeed":-0.0,"wind_from":350.0,"wind_speed":-0.0},
        {"t": 2.0,"position":[0.0,-0.0,-20.0],"heading":180.0,"pitch":0.0,"bank":0.0,"airspeed":2.0,"wind_from":10.0,"wind_speed":4.0},
        {"t": 3.0,"position":[1.0,2.0,4.0],"heading":0.0,"pitch":1.0,"bank":2.0,"airspeed":3.0,"wind_from":5.0,"wind_speed":0.0}
    ]"#).unwrap();
    let scene = check_flight_scene(&raw.to_string(), None).unwrap();
    let start = scene.sample(0.0).unwrap();
    assert_eq!(start.t.to_bits(), (-0.0f64).to_bits());
    assert_eq!(
        start.position.map(f64::to_bits),
        [0.0f64, -0.0, 0.0].map(f64::to_bits)
    );
    assert_eq!(start.airspeed.to_bits(), (-0.0f64).to_bits());
    assert_eq!(start.pitch.to_bits(), (-0.0f64).to_bits());
    assert_eq!(start.heading.to_bits(), 0.0f64.to_bits());
    assert_eq!(start.vertical, 10.0);
    let midpoint = scene.sample(1.0).unwrap();
    assert_eq!(
        (midpoint.heading, midpoint.wind_from, midpoint.vertical),
        (270.0, 0.0, 10.0)
    );
    let turn = scene.sample(2.0).unwrap();
    assert_eq!(turn.position[0].to_bits(), (-0.0f64).to_bits());
    assert_eq!((turn.heading, turn.vertical), (180.0, -24.0));
    assert_eq!(scene.sample(2.5).unwrap().heading, 90.0);
    assert_eq!(scene.sample(3.0).unwrap().vertical, -24.0);
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(scene.sample(bad).is_err());
        assert!(scene.sample_request_id(bad).is_err());
    }
}

#[test]
fn invalid_profile_contracts_fail_and_unknown_extensions_preserve_raw() {
    let raw: Value = serde_json::from_str(COASTAL).unwrap();
    for (path, bad) in [
        ("/format", json!("viz-flight-scene@2")),
        ("/provenance/kind", json!("own")),
        ("/provenance/source", json!("  ")),
        ("/frame/id", json!("epsg:4326")),
        ("/frame/origin", json!("")),
        ("/frame/vertical_reference", json!("ellipsoid")),
        ("/units/time", json!("ms")),
        ("/units/airspeed", json!("kt")),
        ("/angles/heading", json!("clockwise_true_north")),
        ("/geometry/up", json!("-Z")),
        ("/interpolation", json!("cubic")),
        ("/camera/zoom", json!(2.21)),
        ("/lighting/key_enu", json!([0.01, 0, 0])),
        ("/rows/0/t", json!(0.1)),
        ("/rows/1/t", json!(0.09)),
        ("/rows/1/position", json!([0, 0, 100_001])),
        ("/rows/1/heading", json!(360)),
        ("/rows/1/bank", json!(-80.1)),
        ("/rows/1/heading", Value::Null),
        ("/rows/1/airspeed", json!(251)),
        ("/rows/1/wind_speed", json!(-1)),
    ] {
        let mut invalid = raw.clone();
        *invalid.pointer_mut(path).unwrap() = bad;
        assert_eq!(
            check_flight_scene(&invalid.to_string(), None)
                .unwrap_err()
                .code,
            "E_FLIGHT",
            "{path}"
        );
    }

    let padding = " ".repeat(MAX_FLIGHT_BYTES);
    assert!(check_flight_scene(&(padding + COASTAL), None).is_err());
    let invalid_number = COASTAL.replacen("\"zoom\": 1", "\"zoom\": 1e999", 1);
    assert!(check_flight_scene(&invalid_number, None).is_err());
    let mut with_extension = raw.clone();
    with_extension["provenance"]["url"] = json!("https://example.org/profile");
    with_extension["frame"]["origin_description"] = json!("Synthetic local survey point");
    with_extension["rows"][0]["custom"] = json!({"value":42});
    with_extension["provenance"]["kind"] = json!("observed");
    let extended = with_extension.to_string();
    let expected = serde_json::from_value::<FlightFrame>(raw["frame"].clone()).unwrap();
    assert_eq!(
        check_flight_scene(&extended, Some(&expected))
            .unwrap()
            .raw(),
        extended
    );

    let mut large = raw.clone();
    let template = raw["rows"][0].clone();
    large["rows"] = Value::Array(
        (0..=MAX_FLIGHT_ROWS)
            .map(|i| {
                let mut row = template.clone();
                row["t"] = json!(i);
                row
            })
            .collect(),
    );
    let large_raw = large.to_string();
    assert!(large_raw.len() <= MAX_FLIGHT_BYTES);
    assert!(
        check_flight_scene(&large_raw, None)
            .unwrap_err()
            .message
            .contains("4097")
    );
    large["rows"].as_array_mut().unwrap().pop();
    let admitted = check_flight_scene(&large.to_string(), None).unwrap();
    assert_eq!(admitted.timeline().len(), MAX_FLIGHT_ROWS);
}
