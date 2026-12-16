use serde_json::{Value, json, to_value};
use viz_runtime::{
    BrushEndpoint::{End, Start},
    BrushPlacement, Chart, GuideVisibility, bind, brush_endpoint,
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
