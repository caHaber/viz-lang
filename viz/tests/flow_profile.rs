use serde_json::{Value, json};
use viz_lang_compiler::{FlowField, parse};
use viz_runtime::{
    flow_profile::{
        FlowProfileField, MAX_PROFILE_SEEDS, MAX_PROFILE_STEPS, PROFILE_STEP_SECONDS,
        ProfileRequest, public_profile,
    },
    flow_seed::FlowSeedRecipe,
};

fn request(
    field: FlowProfileField,
    seed: FlowSeedRecipe,
    selected_seed: u32,
    phase: f64,
    steps: u32,
) -> ProfileRequest {
    ProfileRequest {
        field,
        seed,
        selected_seed,
        phase,
        steps,
        expected_field: None,
        expected_seed_sha256: None,
        expected_identity: None,
    }
}

fn independent_velocity(field: FlowProfileField, [x, y]: [f64; 2], t: f64) -> [f64; 2] {
    match field {
        FlowProfileField::Gyre => {
            let wave = |t: f64| {
                let u = t - (t + 0.5).floor();
                let base = (8.0 * u) * (1.0 - 2.0 * u.abs());
                base + 0.225 * (base * base.abs() - base)
            };
            let excursion = 0.25 * wave(t / 10.0);
            let warped = excursion * x * x + (1.0 - 2.0 * excursion) * x;
            let gradient = 2.0 * excursion * x + 1.0 - 2.0 * excursion;
            let amplitude = std::f64::consts::PI / 10.0;
            [
                -amplitude * wave(warped / 2.0) * wave(y / 2.0 + 0.25),
                amplitude * wave(warped / 2.0 + 0.25) * wave(y / 2.0) * gradient,
            ]
        }
        FlowProfileField::Cell => [
            0.45 * x * (2.0 - x) * (1.0 - 2.0 * y),
            -0.45 * (2.0 - 2.0 * x) * y * (1.0 - y),
        ],
    }
}

fn oracle_rows(
    field: FlowProfileField,
    mut point: [f64; 2],
    phase: f64,
    steps: u32,
) -> Vec<([f64; 2], [f64; 2])> {
    let project = |[x, y]: [f64; 2]| [x.clamp(0.0, 2.0), y.clamp(0.0, 1.0)];
    let shift = |p: [f64; 2], v: [f64; 2], h| project([p[0] + h * v[0], p[1] + h * v[1]]);
    (0..=steps)
        .map(|i| {
            let duration = f64::from(i) * 0.025;
            let time = phase + duration;
            let v = independent_velocity(field, point, time);
            let sample = (point, [duration, (v[0] * v[0] + v[1] * v[1]).sqrt()]);
            let midpoint = shift(point, v, 0.0125);
            point = shift(
                point,
                independent_velocity(field, midpoint, time + 0.0125),
                0.025,
            );
            sample
        })
        .collect()
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 2e-12, "{a:.17} vs {b:.17}");
}

#[test]
fn both_public_fields_match_an_independent_f64_profile_through_the_last_tick() {
    let program = parse(include_str!("../examples/flow.viz")).unwrap();
    for (field, seed, index, phase, steps) in [
        (
            FlowProfileField::Gyre,
            FlowSeedRecipe::Halton { count: 1152 },
            1151,
            10.0,
            1200,
        ),
        (
            FlowProfileField::Cell,
            FlowSeedRecipe::Grid { grid: [12, 7] },
            39,
            10.0,
            1200,
        ),
        (
            FlowProfileField::Gyre,
            FlowSeedRecipe::Cluster {
                count: 16,
                center: [0.0, 0.52],
            },
            0,
            7.0,
            40,
        ),
        (
            FlowProfileField::Cell,
            FlowSeedRecipe::Cluster {
                count: 32,
                center: [2.0, 0.0],
            },
            31,
            6.35,
            61,
        ),
    ] {
        let seeds = seed.seeds().unwrap();
        let point = seeds.points[index as usize].map(f64::from);
        let report = public_profile(request(field, seed, index, phase, steps)).unwrap();
        let actual = serde_json::from_value::<Vec<[f64; 2]>>(report["rows"].clone()).unwrap();
        let positions =
            serde_json::from_value::<Vec<[f64; 2]>>(report["positions"].clone()).unwrap();
        let expected = oracle_rows(field, point, phase, steps);
        assert_eq!(actual.len(), steps as usize + 1);
        assert_eq!(positions.len(), actual.len());
        assert_eq!(positions[0].map(f64::to_bits), point.map(f64::to_bits));
        assert_eq!(report["steps"], steps);
        assert_eq!(report["phase"], phase);
        assert_eq!(report["dt_s"], PROFILE_STEP_SECONDS);
        assert_eq!(report["seed_sha256"], seeds.sha256);
        assert_eq!(report["components"], json!(field.components()));
        assert_eq!(report["field_abi"], FlowField::ABI);
        assert_eq!(
            report["field_id"],
            FlowField::compile(&program, field.components())
                .unwrap()
                .id()
        );
        for ((row, pos), (expected_position, expected_row)) in
            actual.iter().zip(positions).zip(expected)
        {
            assert_eq!(row[0].to_bits(), expected_row[0].to_bits());
            close(row[1], expected_row[1]);
            close(pos[0], expected_position[0]);
            close(pos[1], expected_position[1]);
            assert!((0.0..=2.0).contains(&pos[0]) && (0.0..=1.0).contains(&pos[1]));
        }
    }
}

#[test]
fn tick_zero_is_a_one_point_chart_with_instantaneous_speed() {
    for field in [FlowProfileField::Gyre, FlowProfileField::Cell] {
        let seed = FlowSeedRecipe::Cluster {
            count: 1,
            center: [0.67, 0.41],
        };
        let zero = public_profile(request(field, seed, 0, 0.25, 0)).unwrap();
        let first = public_profile(request(field, seed, 0, 0.25, 1)).unwrap();
        assert_eq!(zero["rows"].as_array().unwrap().len(), 1);
        assert_eq!(zero["rows"][0], first["rows"][0]);
        assert_eq!(zero["rows"][0][0], 0.0);
        assert!(zero["rows"][0][1].as_f64().unwrap() > 0.0);
        assert_eq!(zero["chart"], "flow_speed");
        assert_eq!(zero["columns"], json!(["elapsed", "speed"]));
        assert_eq!(zero["units"], json!(["s", "m/s"]));
        assert_eq!(zero["precision"], "f64");
        let source = zero["source"].as_str().unwrap();
        assert_eq!(source, include_str!("../examples/flow_speed.viz"));
        assert_eq!(parse(source).unwrap().len(), 1);
    }
}

#[test]
fn resolved_request_replays_and_rejects_changed_identities() {
    let recipe = FlowSeedRecipe::Halton { count: 256 };
    let original = public_profile(request(FlowProfileField::Cell, recipe, 129, 0.375, 17)).unwrap();
    let pinned: ProfileRequest = serde_json::from_value(original["request"].clone()).unwrap();
    assert_eq!(public_profile(pinned.clone()).unwrap(), original);
    for changed in [
        ProfileRequest {
            field: FlowProfileField::Gyre,
            ..pinned.clone()
        },
        ProfileRequest {
            seed: FlowSeedRecipe::Grid { grid: [16, 16] },
            ..pinned.clone()
        },
        ProfileRequest {
            steps: 18,
            ..pinned.clone()
        },
        ProfileRequest {
            phase: 0.5,
            ..pinned.clone()
        },
        ProfileRequest {
            selected_seed: 130,
            ..pinned
        },
    ] {
        let diagnostic = public_profile(changed).unwrap_err();
        assert_eq!(diagnostic.code, "E_STALE");
        let details = diagnostic.details.unwrap();
        assert_ne!(details["expected"], details["actual"]);
    }
    let with_negative_zero =
        public_profile(request(FlowProfileField::Cell, recipe, 0, -0.0, 0)).unwrap();
    let positive_zero = public_profile(request(FlowProfileField::Cell, recipe, 0, 0.0, 0)).unwrap();
    assert_ne!(with_negative_zero["identity"], positive_zero["identity"]);
    assert_eq!(with_negative_zero["rows"], positive_zero["rows"]);
    let signed_request: ProfileRequest =
        serde_json::from_str(with_negative_zero["request_json"].as_str().unwrap()).unwrap();
    assert_eq!(signed_request.phase.to_bits(), (-0.0_f64).to_bits());
    assert_eq!(public_profile(signed_request).unwrap(), with_negative_zero);

    let same_seed =
        |recipe| public_profile(request(FlowProfileField::Cell, recipe, 0, 0.0, 1)).unwrap();
    let grid = same_seed(FlowSeedRecipe::Grid { grid: [1, 1] });
    let cluster = same_seed(FlowSeedRecipe::Cluster {
        count: 1,
        center: [1.0, 0.5],
    });
    assert_eq!(grid["seed_sha256"], cluster["seed_sha256"]);
    assert_eq!(grid["rows"], cluster["rows"]);
    assert_ne!(grid["identity"], cluster["identity"]);
}

#[test]
fn profile_rejects_invalid_field_seed_and_clock_requests() {
    let recipe = FlowSeedRecipe::Halton { count: 256 };
    let f = FlowProfileField::Gyre;
    for bad in [
        request(f, recipe, 256, 0.0, 0),
        request(f, recipe, 0, 0.0, MAX_PROFILE_STEPS + 1),
        request(f, recipe, 0, f64::NAN, 0),
        request(f, recipe, 0, f64::INFINITY, 0),
        request(f, recipe, 0, -0.01, 0),
        request(f, recipe, 0, 10.01, 0),
        request(
            f,
            FlowSeedRecipe::Halton {
                count: MAX_PROFILE_SEEDS as u32 + 1,
            },
            0,
            0.0,
            0,
        ),
        request(
            f,
            FlowSeedRecipe::Cluster {
                count: 1,
                center: [2.01, 1.0],
            },
            0,
            0.0,
            0,
        ),
    ] {
        assert!(public_profile(bad).is_err());
    }
    let mut unknown = serde_json::to_value(request(f, recipe, 0, 0.0, 0)).unwrap();
    unknown["field"] = Value::String("arbitrary".into());
    assert!(serde_json::from_value::<ProfileRequest>(unknown).is_err());
}

#[test]
fn canvas_batch_returns_midpoint_speed_and_matches_independent_positions_and_chunking() {
    use viz_runtime::flow_profile::{CanvasBatch, canvas_batch};

    let program = parse(include_str!("../examples/flow.viz")).unwrap();
    let seeds = [[0.0, 0.0], [0.0, 0.4], [2.0, 1.0], [0.51, 0.33]];
    for field in [FlowProfileField::Gyre, FlowProfileField::Cell] {
        let field_id = FlowField::compile(&program, field.components())
            .unwrap()
            .id()
            .to_owned();
        let request = |positions: Vec<[f64; 2]>, start_tick, steps| CanvasBatch {
            expected_field: field_id.clone(),
            field,
            phase: 10.0,
            start_tick,
            steps,
            positions,
        };
        let mut rows = vec![];
        canvas_batch(request(seeds.to_vec(), 0, 64), &mut rows).unwrap();
        let mut first = vec![];
        let mut second = vec![];
        canvas_batch(request(seeds.to_vec(), 0, 32), &mut first).unwrap();
        let positions = first[31 * seeds.len()..]
            .iter()
            .map(|p| [p[0], p[1]])
            .collect();
        canvas_batch(request(positions, 32, 32), &mut second).unwrap();
        first.extend(second);
        assert_eq!(first, rows);
        for (i, seed) in seeds.into_iter().enumerate() {
            let projected = oracle_rows(field, seed, 10.0, 64);
            for step in 0..64 {
                let [x, y, speed] = rows[step * seeds.len() + i];
                let (point, [elapsed, _]) = projected[step];
                let time = 10.0 + elapsed;
                let v = independent_velocity(field, point, time);
                let mid = [
                    (point[0] + 0.0125 * v[0]).clamp(0.0, 2.0),
                    (point[1] + 0.0125 * v[1]).clamp(0.0, 1.0),
                ];
                let [u, v] = independent_velocity(field, mid, time + 0.0125);
                close(speed, u.hypot(v));
                close(x, projected[step + 1].0[0]);
                close(y, projected[step + 1].0[1]);
            }
        }
        let mut stale = request(seeds.to_vec(), 0, 1);
        stale.expected_field.clear();
        assert_eq!(canvas_batch(stale, &mut rows).unwrap_err().code, "E_STALE");
        let mut invalid = request(seeds.to_vec(), 0, 1);
        invalid.positions[0][0] = f64::NAN;
        assert_eq!(
            canvas_batch(invalid, &mut rows).unwrap_err().code,
            "E_FLOW_PROFILE"
        );
        assert_eq!(
            canvas_batch(request(seeds.to_vec(), 1200, 1), &mut rows)
                .unwrap_err()
                .code,
            "E_FLOW_PROFILE"
        );
        assert_eq!(
            canvas_batch(request(vec![[0.0, 0.0]; 128], 0, 33), &mut rows)
                .unwrap_err()
                .code,
            "E_FLOW_PROFILE"
        );
    }
}
