use serde_json::json;
use viz_lang_compiler::{parse, run, stdlib, verify, visual_graph};
use viz_runtime::plane::{cartesian_domain_endpoint, spatial_domain_endpoint};

fn previous(low: f64, high: f64, upper: bool, spatial: bool) -> f64 {
    let [lo, hi] = if low < high {
        [low, high]
    } else {
        let pad = if spatial {
            (0.05 * low.abs()).max(1.0)
        } else if low == 0.0 {
            1.0
        } else {
            (low.abs() * 0.1).max(f64::from_bits(1))
        };
        [(low - pad).max(f64::MIN), (high + pad).min(f64::MAX)]
    };
    if upper { hi } else { lo }
}

#[test]
fn generated_domains_match_rust_and_interpreter_bitwise() {
    let subnormal = f64::from_bits(1);
    let mut constants = vec![
        -0.0,
        0.0,
        -subnormal,
        subnormal,
        -f64::MIN_POSITIVE,
        f64::MIN_POSITIVE,
        -20.0,
        20.0,
        f64::MIN,
        f64::MAX,
    ];
    for factor in [1.05_f64, 1.1] {
        let limit = (f64::MAX / factor).to_bits();
        for bits in limit - 128..=limit + 128 {
            let n = f64::from_bits(bits);
            constants.extend([n, -n]);
        }
    }
    let mut state = 0xa097_9d4e_67c8_f12du64;
    for _ in 0..1024 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let candidate = f64::from_bits(state);
        if candidate.is_finite() {
            constants.push(candidate);
        }
    }
    let spans = [
        [-0.0, 1.0],
        [-1.0, -0.0],
        [f64::MIN, f64::MAX],
        [0.0, subnormal],
        [f64::from_bits(f64::MAX.to_bits() - 1), f64::MAX],
        [-0.0, 0.0],
        [0.0, -0.0],
    ];
    for (name, spatial, generated) in [
        (
            "cartesian_domain_endpoint",
            false,
            cartesian_domain_endpoint as fn(f64, f64, bool) -> f64,
        ),
        ("spatial_domain_endpoint", true, spatial_domain_endpoint),
    ] {
        let program = stdlib::linked("viz", name).unwrap();
        verify(&program).unwrap();
        for [lo, hi] in constants.iter().map(|&n| [n, n]).chain(spans) {
            for upper in [false, true] {
                let expected = previous(lo, hi, upper, spatial).to_bits();
                assert_eq!(
                    generated(lo, hi, upper).to_bits(),
                    expected,
                    "{name}: [{lo}, {hi}] {upper}"
                );
                let reference =
                    run(&program, name, vec![json!(lo), json!(hi), json!(upper)]).unwrap();
                assert_eq!(
                    reference.as_f64().unwrap().to_bits(),
                    expected,
                    "{name}: [{lo}, {hi}] {upper}"
                );
            }
        }
        for [lo, hi] in [[1.0, -1.0], [f64::NAN, 1.0], [1.0, f64::INFINITY]] {
            assert!(run(&program, name, vec![json!(lo), json!(hi), json!(true)]).is_err());
        }
    }
}

#[test]
fn reference_scenes_bind_the_distinct_domain_operations() {
    for (name, points, expected, op) in [
        (
            "histogram",
            vec![json!([20.0])],
            [18.0, 22.0],
            stdlib::LayoutOp::CartesianDomain,
        ),
        (
            "cloud",
            vec![json!([20.0, 1.0, 2.0])],
            [19.0, 21.0],
            stdlib::LayoutOp::SpatialDomain,
        ),
    ] {
        let source = format!("use std::charts::{name};");
        let program = parse(&source).unwrap();
        let report = verify(&program).unwrap();
        let chart = viz_runtime::bind_checked(&program, name, &points, vec![]).unwrap();
        assert_eq!(chart.layout(640.0, 480.0).unwrap().ranges[0], expected);
        let graph = visual_graph(&program, &report.facts, name).unwrap();
        let helpers = viz_runtime::reference_layout_helpers(chart.kind);
        assert_eq!(helpers[&op.qualified()], op.fact().unwrap().id);
        assert_eq!(
            graph.nodes["backend/layout_domain"].metadata["definition_id"],
            helpers[&op.qualified()]
        );
        assert_eq!(
            graph.dependency_groups.unwrap().layout.definitions[&op.qualified()],
            helpers[&op.qualified()]
        );
    }
}

#[test]
fn changing_the_padding_helper_invalidates_the_checked_closure() {
    let op = stdlib::LayoutOp::CartesianDomain;
    let mut program = stdlib::linked("viz", op.name()).unwrap();
    program.extend(
        parse("fn padded_domain_endpoint(value:f64,pad:f64,upper:bool)->f64 { value }").unwrap(),
    );
    let report = verify(&program).unwrap();
    assert_ne!(report.facts[op.name()].id, op.fact().unwrap().id);
}
