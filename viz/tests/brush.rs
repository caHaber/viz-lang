use serde_json::{Value, json, to_value};
use viz_runtime::{
    BrushEndpoint::{End, Start},
    BrushPlacement, Chart, GuideVisibility, bind, brush_endpoint, brush_step,
};

fn chart(region: &str, step: &str, rows: &[Value]) -> Chart {
    bind(
        &format!(
            r#"chart c(x:f64,y:f64) {{
                missing reject;
                axes "Time", "Measurement";
                region "Interval" at x({region});
                interact brush "Interval" step {step};
                line(x,y);
            }}"#
        ),
        "c",
        rows,
        vec![],
    )
    .unwrap()
}

#[test]
fn receipt_matches_full_desktop_and_phone_domains() {
    let chart = chart(
        "20.0,60.0",
        "5.0",
        &[
            json!([0., 0.]),
            json!([20., 1.]),
            json!([60., 3.]),
            json!([100., 5.]),
        ],
    );
    for (width, height) in [(900., 540.), (280., 240.)] {
        let scene = chart.layout(width, height).unwrap();
        let brush = scene.brush.as_ref().unwrap();
        assert_eq!(brush.guide_index, 0);
        assert_eq!(brush.domain, scene.ranges[0]);
        assert_eq!(brush.range, [20., 60.]);
        assert_eq!(brush.limits, [Some([0., 55.]), Some([25., 100.])]);
        let [l, t, r, b] = brush.bounds;
        assert_eq!(l, scene.hits[0].pos[0]);
        assert_eq!(r, scene.hits[3].pos[0]);
        assert!(0. <= l && l < r && r <= width && 0. <= t && t < b && b <= height);
        let [guide_l, guide_t, guide_r, guide_b] = scene.guides[0].bounds.unwrap();
        assert_eq!(
            [guide_l, guide_r],
            [scene.hits[1].pos[0], scene.hits[2].pos[0]]
        );
        assert_eq!([guide_t, guide_b], [t, b]);
        let wire = to_value(&scene).unwrap();
        let restored: BrushPlacement = serde_json::from_value(wire["brush"].clone()).unwrap();
        let middle = brush_endpoint(&restored, Start, 37.5).unwrap();
        assert_eq!(middle.range, [35., 60.]); // Exact tie selects lower.
        assert!(middle.changed);
        assert_eq!(
            brush_endpoint(&restored, End, 0.).unwrap().range,
            [20., 25.]
        );
        assert_eq!(
            brush_endpoint(&restored, Start, 100.).unwrap().range,
            [55., 60.]
        );
    }
}

#[test]
fn clipped_and_out_of_view_guides_keep_original_endpoints() {
    let visible = chart("20.0,60.0", "3.0", &[json!([35., 1.]), json!([80., 2.])]);
    let scene = visible
        .layout_with_domains(640., 420., Some([[35., 80.], [0., 3.]]))
        .unwrap();
    let brush = scene.brush.unwrap();
    assert_eq!(scene.guides[0].visibility, GuideVisibility::Clipped);
    assert_eq!(brush.range, [20., 60.]);
    assert_eq!(brush.limits, [Some([35., 59.]), Some([36., 78.])]);
    assert_eq!(
        brush_endpoint(&brush, Start, 35.).unwrap().range,
        [35., 60.]
    );
    assert_eq!(brush_endpoint(&brush, End, 80.).unwrap().range, [20., 78.]);
    assert_eq!(
        brush_endpoint(&brush, Start, 34.).unwrap_err().code,
        "E_INTERACTION"
    );

    let outside = chart("20.0,60.0", "1.0", &[json!([-10., 1.]), json!([0., 2.])])
        .layout(640., 420.)
        .unwrap();
    assert_eq!(outside.guides[0].visibility, GuideVisibility::Outside);
    let outside = outside.brush.unwrap();
    assert_eq!(outside.limits, [Some([-10., 0.]), None]);
    assert_eq!(
        brush_endpoint(&outside, End, 0.).unwrap_err().code,
        "E_INTERACTION"
    );
}

#[test]
fn signed_zero_anchor_and_wide_finite_domain_are_portable() {
    let zero = chart("-0.0,2.0", "0.5", &[json!([-1., 1.]), json!([3., 2.])])
        .layout(640., 420.)
        .unwrap()
        .brush
        .unwrap();
    let wire = serde_json::to_string(&zero).unwrap();
    let restored: BrushPlacement = serde_json::from_str(&wire).unwrap();
    assert_eq!(restored.range[0].to_bits(), (-0.0f64).to_bits());
    for candidate in [0., -0., 0.125] {
        let result = brush_endpoint(&restored, Start, candidate).unwrap();
        assert_eq!(result.range[0].to_bits(), (-0.0f64).to_bits());
        assert!(!result.changed);
    }

    let max = f64::MAX;
    let extreme = chart(
        "-8e307,8e307",
        "8e307",
        &[json!([-max, 1.]), json!([max, 2.])],
    )
    .layout_with_domains(640., 420., Some([[-max, max], [0., 3.]]))
    .unwrap()
    .brush
    .unwrap();
    let [start, end] = extreme.limits.map(Option::unwrap);
    assert!(start.into_iter().chain(end).all(f64::is_finite));
    assert_eq!(
        brush_endpoint(&extreme, Start, max).unwrap().range,
        [0., 8e307]
    );
    assert_eq!(
        brush_endpoint(&extreme, End, max).unwrap().range,
        [-8e307, 1.6e308]
    );
}

#[test]
fn malformed_receipts_and_nonadvancing_steps_are_refused() {
    let chart = chart("20.0,60.0", "5.0", &[json!([0., 1.]), json!([100., 2.])]);
    let ordinary = chart.layout(640., 420.).unwrap().brush.unwrap();
    for candidate in [f64::NAN, f64::INFINITY, -1., 101.] {
        assert_eq!(
            brush_endpoint(&ordinary, Start, candidate)
                .unwrap_err()
                .code,
            "E_INTERACTION"
        );
    }
    let mut forged = ordinary.clone();
    forged.limits[0] = Some([0., 100.]);
    assert_eq!(
        brush_endpoint(&forged, Start, 20.).unwrap_err().code,
        "E_INTERACTION"
    );
    let mut forged = ordinary.clone();
    forged.bounds.swap(0, 2);
    assert_eq!(
        brush_endpoint(&forged, Start, 20.).unwrap_err().code,
        "E_INTERACTION"
    );
    let mut forged = ordinary.clone();
    forged.guide_index = 4;
    assert_eq!(
        brush_endpoint(&forged, Start, 20.).unwrap_err().code,
        "E_INTERACTION"
    );
    let mut forged = ordinary.clone();
    forged.range = [1e30, 1e31];
    forged.step = 1.;
    assert_eq!(
        brush_endpoint(&forged, Start, 20.).unwrap_err().code,
        "E_INTERACTION"
    );

    let mut doc = to_value(chart).unwrap();
    doc["interaction"]["brush"]["label"] = json!("Unknown");
    let forged: Chart = serde_json::from_value(doc).unwrap();
    assert_eq!(forged.layout(640., 420.).unwrap_err().code, "E_INTERACTION");
}

fn checked_replay(range: [f64; 2], step: f64, domain: [f64; 2], siblings: &str) -> BrushPlacement {
    let [start, end] = range;
    let source = format!(
        r#"chart c(x:f64,y:f64){{
        missing reject;
        region "Interval" at x({start:?},{end:?});
        interact brush "Interval" step {step:?};
        {siblings}
        line(x,y);
    }}"#
    );
    let program = viz_lang_compiler::parse(&source).unwrap();
    viz_lang_compiler::verify(&program).unwrap();
    let model = bind(
        &source,
        "c",
        &[json!([domain[0], 1.]), json!([domain[1], 2.])],
        vec![],
    )
    .unwrap();
    let scene = model
        .layout_with_domains(640., 420., Some([domain, [0., 3.]]))
        .unwrap();
    scene.brush.unwrap()
}

#[test]
fn narrowed_decimal_and_sibling_collisions_remain_checked_after_redraw() {
    let domain = [0., 2.];
    let receipt = checked_replay([0., 1.5], 1., domain, "");
    let close = brush_endpoint(&receipt, Start, 1.).unwrap();
    assert_eq!(close.range, [1., 1.5]);
    let replay = checked_replay(close.range, receipt.step, domain, "");
    assert_eq!(replay.range, close.range);
    assert_eq!(brush_endpoint(&replay, Start, 0.).unwrap().range, [0., 1.5]);

    let receipt = checked_replay([0.1, 0.4], 0.1, [0., 1.], "");
    let close = brush_endpoint(&receipt, Start, 0.4).unwrap();
    assert_eq!(close.range, [0.30000000000000004, 0.4]);
    checked_replay(close.range, receipt.step, receipt.domain, "");
    let receipt = checked_replay([0.1, 0.9], 0.1, [0., 1.], "");
    // 0.1*5 + 0.1 double-rounds to 0.6. The portable tick uses one rounding.
    assert_eq!(
        brush_endpoint(&receipt, Start, 0.6).unwrap().range[0].to_bits(),
        0.6_f64.next_up().to_bits()
    );

    let siblings = r#"
        region "Occupied start" at x(1.0, 3.0);
        region "Occupied end" at x(0.0, 2.0);
    "#;
    let receipt = checked_replay([0., 3.], 1., [0., 3.], siblings);
    assert_eq!(receipt.other_ranges, [[1., 3.], [0., 2.]]);
    let moved = brush_endpoint(&receipt, Start, 1.).unwrap();
    assert_eq!(moved.range, [0., 3.]);
    let moved = brush_endpoint(&receipt, End, 2.).unwrap();
    assert_eq!(moved.range, [0., 1.]);
    checked_replay(moved.range, receipt.step, receipt.domain, siblings);
    let clipped = checked_replay([0., 3.], 1., [1., 1.5], siblings);
    assert_eq!(clipped.limits[0], None);
    assert_eq!(
        brush_endpoint(&clipped, Start, 1.).unwrap_err().code,
        "E_INTERACTION"
    );
    let clipped = checked_replay([0., 3.], 1., [1., 3.], siblings);
    assert_eq!(clipped.limits[0], Some([2., 2.]));
    assert_eq!(brush_endpoint(&clipped, Start, 1.).unwrap().range, [2., 3.]);
    let mut forged = receipt;
    forged.other_ranges.push([0., 3.]);
    assert_eq!(
        brush_endpoint(&forged, Start, 1.).unwrap_err().code,
        "E_INTERACTION"
    );
}

#[test]
fn accepted_wire_proposals_recheck_over_a_precision_and_clipping_corpus() {
    let big = (1u64 << 53) as f64;
    let tiny = f64::from_bits(1);
    let max = f64::MAX;
    for (range, step, domain, probe) in [
        ([0., 1.5], 1., [0., 2.], 1.25),
        ([0.1, 0.4], 0.1, [-0.2, 0.9], 0.3),
        ([-0., 3.], 0.125, [-2., 2.], -0.),
        ([-tiny, tiny], tiny, [-1., 1.], 0.),
        ([big - 4., big], 1., [big - 16., big + 16.], big),
        ([-big, -big + 4.], 1., [-big - 16., -big + 16.], -big),
        ([-8e307, 8e307], 8e307, [-max, max], 0.),
        ([20., 60.], 3., [35., 80.], 45.),
        ([20., 60.], 1., [-10., 0.], -5.),
    ] {
        let receipt = checked_replay(range, step, domain, "");
        let wire = serde_json::to_string(&receipt).unwrap();
        let receipt: BrushPlacement = serde_json::from_str(&wire).unwrap();
        if range[1] == big || range[0] == -big {
            assert!(
                receipt
                    .limits
                    .iter()
                    .flatten()
                    .flatten()
                    .all(|x| x.abs() <= big)
            );
        }
        for (slot, endpoint) in [Start, End].into_iter().enumerate() {
            for candidate in [domain[0], probe, domain[1]] {
                let result = brush_endpoint(&receipt, endpoint, candidate);
                let Some(limits) = receipt.limits[slot] else {
                    assert_eq!(result.unwrap_err().code, "E_INTERACTION");
                    continue;
                };
                let proposed = result.unwrap().range;
                assert_eq!(
                    proposed[1 - slot].to_bits(),
                    receipt.range[1 - slot].to_bits()
                );
                assert!((limits[0]..=limits[1]).contains(&proposed[slot]));
                let checked = checked_replay(proposed, step, domain, "");
                assert_eq!(checked.range.map(f64::to_bits), proposed.map(f64::to_bits));
            }
        }
    }
}

// Arrow and page keys stalled beside a sibling region: the keyboard reused
// nearest-tick snapping, whose lower-value tie rule returned the endpoint it
// started from when the next tick was a sibling's position. Each vector is
// worked out from the regions: a sibling that shares the fixed endpoint holds
// one position, and a key moves past it in the direction pressed.
#[test]
fn keyboard_steps_pass_sibling_positions_in_the_direction_pressed() {
    let one = r#"
        region "Occupied start" at x(1.0, 3.0);
        region "Occupied end" at x(0.0, 2.0);
    "#;
    let receipt = checked_replay([0., 3.], 1., [0., 3.], one);
    let right = brush_step(&receipt, Start, 1).unwrap();
    assert_eq!(right.range, [2., 3.]);
    assert!(right.changed);
    checked_replay(right.range, 1., [0., 3.], one);
    assert_eq!(brush_step(&receipt, End, -1).unwrap().range, [0., 1.]);
    // A pointer release halfway between keeps the lower tick, as before.
    assert_eq!(brush_endpoint(&receipt, Start, 1.).unwrap().range, [0., 3.]);

    let two = r#"
        region "First" at x(1.0, 4.0);
        region "Second" at x(2.0, 4.0);
    "#;
    let receipt = checked_replay([0., 4.], 1., [0., 4.], two);
    assert_eq!(brush_step(&receipt, Start, 1).unwrap().range, [3., 4.]);
    let back = checked_replay([3., 4.], 1., [0., 4.], two);
    assert_eq!(brush_step(&back, Start, -1).unwrap().range, [0., 4.]);
    // Page Up stops at the last admissible tick below the fixed end.
    assert_eq!(brush_step(&receipt, Start, 10).unwrap().range, [3., 4.]);
    let still = brush_step(&receipt, Start, -10).unwrap();
    assert_eq!((still.range, still.changed), ([0., 4.], false));

    // A start clipped by the plot domain moves inward to the first visible
    // tick and has no tick further outward.
    let clipped = checked_replay([20., 60.], 1., [35., 80.], "");
    assert_eq!(brush_step(&clipped, Start, 1).unwrap().range, [35., 60.]);
    let outward = brush_step(&clipped, Start, -1).unwrap();
    assert_eq!((outward.range, outward.changed), ([20., 60.], false));

    assert_eq!(
        brush_step(&receipt, Start, 0).unwrap_err().code,
        "E_INTERACTION"
    );
    let mut forged = receipt;
    forged.limits[0] = Some([0., 4.]);
    assert_eq!(
        brush_step(&forged, Start, 1).unwrap_err().code,
        "E_INTERACTION"
    );
}
