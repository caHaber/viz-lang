use serde_json::json;
use sha2::{Digest, Sha256};
use viz_runtime::flow_seed::FlowSeedRecipe;

#[test]
fn seed_recipes_emit_ordered_bounded_and_digestible_xy_words() {
    let grid = FlowSeedRecipe::Grid { grid: [2, 2] }.seeds().unwrap();
    assert_eq!(
        grid.points,
        [[0.5, 0.25], [1.5, 0.25], [0.5, 0.75], [1.5, 0.75]]
    );

    let first_halton = [
        [1.0, 0.01 + 0.98 / 3.0],
        [0.505, 0.01 + 0.98 * 2.0 / 3.0],
        [1.495, 0.01 + 0.98 / 9.0],
        [0.2575, 0.01 + 0.98 * 4.0 / 9.0],
    ];
    let halton = FlowSeedRecipe::Halton { count: 4 }.seeds().unwrap();
    assert_eq!(halton.points, first_halton);
    let payload = first_halton
        .into_iter()
        .flatten()
        .flat_map(f32::to_le_bytes)
        .collect::<Vec<_>>();
    assert_eq!(halton.sha256, format!("{:x}", Sha256::digest(payload)));
    assert_ne!(halton.sha256, grid.sha256);

    // Points at a margin clip to the domain, and every ray still starts at
    // the requested center. Index 2 has a three-quarter turn (downward).
    for center in [[0.0, 0.0], [0.0, 1.0], [2.0, 0.0], [2.0, 1.0], [1.2, 0.4]] {
        let recipe = FlowSeedRecipe::Cluster { count: 257, center };
        let cluster = recipe.seeds().unwrap();
        assert_eq!(cluster.points[0], center.map(|at| at as f32));
        assert_eq!(cluster.sha256, recipe.seeds().unwrap().sha256);
        assert!(cluster.points.iter().all(|&[x, y]| {
            (0.0..=2.0).contains(&x)
                && (0.0..=1.0).contains(&y)
                && (f64::from(x) - center[0]).hypot(f64::from(y) - center[1]) <= 0.320_001
        }));
        let y = (center[1] - (1.0f64 / 9.0).sqrt() * 0.32).max(0.0) as f32;
        assert_eq!(cluster.points[2], [center[0] as f32, y]);
    }
    let signed_zero = FlowSeedRecipe::Cluster {
        count: 1,
        center: [-0.0, 0.0],
    }
    .seeds()
    .unwrap();
    assert_eq!(signed_zero.points[0][0].to_bits(), (-0.0f32).to_bits());
    assert_ne!(
        signed_zero.sha256,
        FlowSeedRecipe::Cluster {
            count: 1,
            center: [0.0; 2]
        }
        .seeds()
        .unwrap()
        .sha256
    );
}

#[test]
fn rejected_recipes_cannot_allocate_unbounded_seed_arrays() {
    for recipe in [
        FlowSeedRecipe::Grid {
            grid: [u32::MAX, 2],
        },
        FlowSeedRecipe::Grid { grid: [0, 10] },
        FlowSeedRecipe::Halton { count: 1_048_577 },
        FlowSeedRecipe::Cluster {
            count: 1,
            center: [f64::NAN, 0.0],
        },
        FlowSeedRecipe::Cluster {
            count: 1,
            center: [0.0, 1.000_001],
        },
    ] {
        assert!(recipe.seeds().is_err());
    }
    for request in [
        json!({"kind":"halton","count":0}),
        json!({"kind":"cluster","count":1,"center":[2.01,0]}),
    ] {
        let recipe: FlowSeedRecipe = serde_json::from_value(request).unwrap();
        assert!(recipe.seeds().is_err());
    }
    for request in [
        json!({"kind":"bad","count":1}),
        json!({"kind":"halton","count":1,"center":[0,0]}),
        json!({"kind":"cluster","count":1,"centre":[0,0]}),
    ] {
        assert!(serde_json::from_value::<FlowSeedRecipe>(request).is_err());
    }
}
