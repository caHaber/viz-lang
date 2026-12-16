use super::{ContourSpec, IsolineMath, contours, contours_with};
use serde_json::Value;
use std::{hint::black_box, time::Instant};

struct Handwritten;

impl IsolineMath for Handwritten {
    const IMPLEMENTATION: &'static str = "handwritten control";
    const PLACEMENT: &'static str = "handwritten CPU";
    const FRACTION_ID: &'static str = "handwritten fraction";
    const DETERMINANT_ID: &'static str = "handwritten determinant";

    fn fraction(a: f64, b: f64, level: f64) -> f64 {
        if level == a {
            0.0
        } else if level == b {
            1.0
        } else {
            (level - a) / (b - a)
        }
    }

    fn determinant(a: f64, b: f64, c: f64, d: f64, level: f64) -> f64 {
        let [a, b, c, d] = [a, b, c, d].map(|v| v - level);
        a * c - b * d
    }
}

type Field = (&'static str, ContourSpec, Vec<f32>);

fn fields() -> [Field; 2] {
    const N: u32 = 128;
    let spec = ContourSpec {
        dimensions: [N, N],
        origin: [-32.0, 12.5],
        spacing: [0.25, 1.5],
        spatial_units: "km".into(),
        value_units: "K anomaly".into(),
        level: 100.125,
    };
    let affine = (0..N * N)
        .map(|i| (i % N) as f32 + 1.75 * (i / N) as f32)
        .collect();
    let saddle = (0..N * N)
        .map(|i| match (i % N % 2, i / N % 2) {
            (0, 0) => 5.0,
            (1, 0) => -2.0,
            (0, 1) => -3.0,
            (1, 1) => 1.0,
            _ => unreachable!(),
        })
        .collect();
    [
        ("affine", spec.clone(), affine),
        ("saddles", ContourSpec { level: 0.0, ..spec }, saddle),
    ]
}

fn segment_bits(receipt: &Value) -> Vec<[u64; 4]> {
    receipt["segments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|segment| std::array::from_fn(|index| segment[index].as_f64().unwrap().to_bits()))
        .collect()
}

fn check_parity(field: &Field) -> Value {
    let (name, spec, values) = field;
    let generated = contours(spec, values).unwrap();
    let handwritten = contours_with::<Handwritten>(spec, values).unwrap();
    assert_eq!(
        segment_bits(&generated),
        segment_bits(&handwritten),
        "field {name}"
    );
    assert_eq!(generated["stats"], handwritten["stats"]);
    assert_eq!(generated["sample_sha256"], handwritten["sample_sha256"]);
    assert_ne!(generated["identity"], handwritten["identity"]);
    assert_eq!(handwritten["placement"], "handwritten CPU");
    assert!(generated["stats"]["segments"].as_u64().unwrap() > 0);
    assert_eq!(
        generated["stats"]["ambiguous_cells"].as_u64().unwrap() > 0,
        *name == "saddles"
    );
    generated
}

#[test]
fn contour_paired_controls_match_segment_bits_and_receipt() {
    for field in &fields() {
        check_parity(field);
    }
}

#[test]
#[ignore = "paired wall-clock benchmark, run in release on an idle machine"]
fn contour_paired_timings() {
    const WARMUP: usize = 3;
    const PAIRS: usize = 31;
    type Extract = fn(&ContourSpec, &[f32]) -> viz_lang_compiler::VizResult<Value>;
    let implementations: [Extract; 2] = [contours, contours_with::<Handwritten>];
    for field in &fields() {
        let (name, spec, values) = field;
        let correctness = check_parity(field);
        let mut samples = [Vec::with_capacity(PAIRS), Vec::with_capacity(PAIRS)];
        for pair in 0..WARMUP + PAIRS {
            for variant in [pair % 2, 1 - pair % 2] {
                let start = Instant::now();
                let receipt = implementations[variant](black_box(spec), black_box(values)).unwrap();
                black_box(&receipt);
                let elapsed = start.elapsed();
                if pair >= WARMUP {
                    samples[variant].push(elapsed.as_secs_f64() * 1000.0);
                }
            }
        }
        let mut delta: Vec<_> = samples[0]
            .iter()
            .zip(&samples[1])
            .map(|(generated, handwritten)| generated - handwritten)
            .collect();
        delta.sort_unstable_by(f64::total_cmp);
        for (variant, mut durations) in ["generated", "handwritten"].into_iter().zip(samples) {
            durations.sort_unstable_by(f64::total_cmp);
            eprintln!(
                "field={name} helpers={variant} samples={} segments={} ambiguousCells={} pairs={PAIRS} p50Ms={:.4} p95Ms={:.4}",
                values.len(),
                correctness["stats"]["segments"],
                correctness["stats"]["ambiguous_cells"],
                durations[PAIRS / 2],
                durations[(PAIRS * 95).div_ceil(100) - 1],
            );
        }
        eprintln!(
            "field={name} pairedMedianGeneratedMinusHandwrittenMs={:.4}",
            delta[PAIRS / 2]
        );
    }
}

#[test]
fn adjacent_cell_deduplication_covers_both_axes_and_rounded_edges() {
    // Every two-cell arrangement over a ternary alphabet. The second
    // geometry has just one f64 step between adjacent sample centres.
    // Debug builds compare every emission with a global segment set.
    let mut segments = Vec::new();
    for dimensions in [[2, 3], [3, 2]] {
        for (origin, spacing) in [(0.0, 1.0), (2.0f64.powi(39), 2.0f64.powi(-13))] {
            let spec = ContourSpec {
                dimensions,
                origin: [origin; 2],
                spacing: [spacing; 2],
                spatial_units: "m".into(),
                value_units: "K".into(),
                level: 0.0,
            };
            for mut id in 0..3u32.pow(6) {
                let values: [f32; 6] = std::array::from_fn(|_| {
                    let value = (id % 3) as f32 - 1.0;
                    id /= 3;
                    value
                });
                let receipt =
                    super::extract::<super::Checked>(&spec, &values, &mut segments).unwrap();
                assert_eq!(receipt["stats"]["segments"], segments.len());
                for (i, &line) in segments.iter().enumerate() {
                    let [x0, y0, x1, y1] = line;
                    assert_ne!([x0, y0], [x1, y1]);
                    assert!(!segments[..i].contains(&line));
                    assert!(!segments[..i].contains(&[x1, y1, x0, y0]));
                }
            }
        }
    }
}
