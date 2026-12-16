use serde_json::{Value, json};
use std::collections::BTreeMap;
use viz_lang_compiler::{stdlib, verify};
use viz_runtime::contour::{ContourSpec, contours};

fn spec(dimensions: [u32; 2], level: f64) -> ContourSpec {
    ContourSpec {
        dimensions,
        origin: [0.0; 2],
        spacing: [1.0; 2],
        spatial_units: "m".into(),
        value_units: "K".into(),
        level,
    }
}

fn segments(receipt: &Value) -> Vec<[f64; 4]> {
    serde_json::from_value(receipt["segments"].clone()).unwrap()
}

fn close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() <= 1e-12, "{actual} vs {expected}");
}

#[test]
fn the_plane_oracle_meets_shared_edges_exactly_in_physical_coordinates() {
    let [nx, ny] = [6, 4];
    let values = (0..ny)
        .flat_map(|y| (0..nx).map(move |x| (x + 2 * y) as f32 - 4.0))
        .collect::<Vec<_>>();
    let mut grid = spec([nx, ny], 0.5);
    grid.origin = [-4.0, -7.5];
    grid.spacing = [0.25, 1.5];
    grid.spatial_units = "km".into();
    grid.value_units = "\u{feff} K anomaly ".into();
    let receipt = contours(&grid, &values).unwrap();
    assert_eq!(receipt["format"], "viz-contours@1");
    assert_eq!(receipt["origin"], json!(grid.origin));
    assert_eq!(receipt["spatial_units"], "km");
    assert_eq!(receipt["value_units"], "K anomaly");
    assert_eq!(receipt["automatic_readback_bytes"], 0);
    assert_eq!(receipt["stats"]["ambiguous_cells"], 0);
    assert_eq!(receipt["stats"]["duplicate_segments"], 0);
    assert_eq!(receipt["stats"]["zero_length_segments"], 0);
    let mut degree = BTreeMap::<[u64; 2], usize>::new();
    for [x0, y0, x1, y1] in segments(&receipt) {
        for p in [[x0, y0], [x1, y1]] {
            let x = (p[0] - grid.origin[0]) / grid.spacing[0];
            let y = (p[1] - grid.origin[1]) / grid.spacing[1];
            close(x + 2.0 * y - 4.0, grid.level);
            *degree.entry(p.map(f64::to_bits)).or_default() += 1;
        }
    }
    let boundary = degree
        .into_iter()
        .filter_map(|(bits, degree)| {
            assert!((1..=2).contains(&degree));
            (degree == 1).then_some(bits.map(f64::from_bits))
        })
        .collect::<Vec<_>>();
    assert_eq!(
        boundary.len(),
        2,
        "shared edge vertices must match bit-for-bit"
    );
    assert!(boundary.contains(&[-4.0, -7.5 + 1.5 * 2.25]));
    assert!(boundary.contains(&[-4.0 + 0.25 * 4.5, -7.5]));

    for (helper, symbol) in receipt["helpers"]
        .as_array()
        .unwrap()
        .iter()
        .zip(["isoline_fraction", "isoline_determinant"])
    {
        let p = stdlib::linked("geometry", symbol).unwrap();
        let checked = verify(&p).unwrap();
        assert_eq!(helper["name"], format!("std::geometry::{symbol}"));
        assert_eq!(helper["definition_id"], checked.facts[symbol].id);
    }
}

#[test]
fn bilinear_saddle_decides_connectivity_and_has_a_deterministic_tie() {
    let grid = spec([2, 2], 0.0);
    // A=5,B=-2,C=1,D=-3, so determinant A*C-B*D is negative,
    // even though the arithmetic center average is positive.
    let scored = contours(&grid, &[5.0, -2.0, -3.0, 1.0]).unwrap();
    let complement = contours(&grid, &[-5.0, 2.0, 3.0, -1.0]).unwrap();
    let actual = segments(&scored);
    assert_eq!(scored["stats"]["ambiguous_cells"], 1);
    assert_eq!(scored["stats"]["saddle_ties"], 0);
    assert_eq!(actual, segments(&complement));
    let expected = [
        [0.0, 5.0 / 8.0, 5.0 / 7.0, 0.0],
        [1.0, 2.0 / 3.0, 0.75, 1.0],
    ];
    for (actual, expected) in actual.iter().flatten().zip(expected.iter().flatten()) {
        close(*actual, *expected);
    }

    let tie = contours(&grid, &[1.0, -1.0, -1.0, 1.0]).unwrap();
    assert_eq!(tie["stats"]["saddle_ties"], 1);
    assert_eq!(segments(&tie), [[0.5, 0.0, 1.0, 0.5], [0.5, 1.0, 0.0, 0.5]]);
    let positive = contours(&grid, &[4.0, -1.0, -2.0, 2.0]).unwrap();
    assert_eq!(positive["stats"]["saddle_ties"], 0);
    assert_eq!(positive["stats"]["ambiguous_cells"], 1);
    let paired = segments(&positive);
    assert_eq!(paired[0][2], 1.0);
    assert_eq!(paired[1][2], 0.0);
}

#[test]
fn equality_drops_zero_length_and_duplicate_segments() {
    let grid = spec([2, 2], 0.0);
    for values in [[0.0; 4], [1.0; 4], [-1.0; 4], [-0.0, 0.0, -0.0, 0.0]] {
        let receipt = contours(&grid, &values).unwrap();
        assert!(segments(&receipt).is_empty());
        assert_eq!(receipt["stats"]["scanned_cells"], 0);
    }
    let corner = contours(&grid, &[0.0, -1.0, -1.0, -1.0]).unwrap();
    assert!(segments(&corner).is_empty());
    assert_eq!(corner["stats"]["zero_length_segments"], 1);
    let ridge = contours(&spec([3, 3], 0.0), &[-1.0, 0.0, -1.0].repeat(3)).unwrap();
    assert_eq!(
        segments(&ridge),
        [[1.0, 0.0, 1.0, 1.0], [1.0, 1.0, 1.0, 2.0]]
    );
    assert_eq!(ridge["stats"]["duplicate_segments"], 2);

    let lowest = contours(&spec([2, 2], -1.0), &[0.0, -1.0, 0.0, -1.0]).unwrap();
    assert!(segments(&lowest).is_empty());
    let highest = contours(&grid, &[0.0, -1.0, 0.0, -1.0]).unwrap();
    assert_eq!(segments(&highest), [[0.0, 0.0, 0.0, 1.0]]);
}

#[test]
fn the_maximal_checkerboard_stays_inside_the_segment_budget() {
    let side = 128_u32;
    let values = (0..side * side)
        .map(|index| {
            if ((index / side) + (index % side)).is_multiple_of(2) {
                -1.0
            } else {
                1.0
            }
        })
        .collect::<Vec<_>>();
    let result = contours(&spec([side; 2], 0.0), &values).unwrap();
    let cells = (side - 1).pow(2);
    assert_eq!(result["stats"]["cells"], cells);
    assert_eq!(result["stats"]["ambiguous_cells"], cells);
    assert_eq!(result["stats"]["saddle_ties"], cells);
    assert_eq!(result["stats"]["zero_length_segments"], 0);
    assert_eq!(result["stats"]["duplicate_segments"], 0);
    assert_eq!(result["stats"]["segments"], 2 * cells);
    assert_eq!(segments(&result).len(), (2 * cells) as usize);
}

#[test]
fn validation_and_identity_preserve_source_words_and_the_level() {
    let grid = spec([2, 2], 0.0);
    for bad in [
        spec([1, 2], 0.0),
        spec([129, 2], 0.0),
        spec([2, 2], f64::INFINITY),
        ContourSpec {
            origin: [1e12, 0.0],
            spacing: [1e-9, 1.0],
            ..grid.clone()
        },
        ContourSpec {
            origin: [f64::NAN, 0.0],
            ..grid.clone()
        },
        ContourSpec {
            spatial_units: "pixels".into(),
            ..grid.clone()
        },
        ContourSpec {
            value_units: "\u{feff}\u{00a0}".into(),
            ..grid.clone()
        },
        ContourSpec {
            value_units: "🧊".repeat(17),
            ..grid.clone()
        },
    ] {
        assert_eq!(contours(&bad, &[0.0; 4]).unwrap_err().code, "E_CONTOUR");
    }
    for bad in [f32::INFINITY, f32::NAN, 1.1e18_f32] {
        assert!(contours(&grid, &[0.0, 0.0, 0.0, bad]).is_err());
    }
    assert!(contours(&grid, &[0.0; 3]).is_err());
    let mut with_unknown = serde_json::to_value(&grid).unwrap();
    with_unknown["stride"] = json!(2);
    assert!(serde_json::from_value::<ContourSpec>(with_unknown).is_err());

    let recipe = |spec: &ContourSpec, values: &[f32]| contours(spec, values).unwrap();
    let first = recipe(&grid, &[0.0; 4]);
    assert_eq!(recipe(&grid, &[0.0; 4]), first);
    let negative_zero_sample = recipe(&grid, &[-0.0; 4]);
    assert_ne!(
        negative_zero_sample["sample_sha256"],
        first["sample_sha256"]
    );
    assert_ne!(negative_zero_sample["identity"], first["identity"]);
    let negative_zero_level = recipe(&spec([2, 2], -0.0), &[0.0; 4]);
    assert_ne!(negative_zero_level["identity"], first["identity"]);
    let upper = recipe(&spec([2, 2], f64::MAX), &[0.0; 4]);
    assert_eq!(upper["sample_sha256"], first["sample_sha256"]);
    assert_ne!(upper["identity"], first["identity"]);
    assert!(segments(&upper).is_empty());
}
