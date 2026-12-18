use serde_json::{Value, json, to_value};
use viz_runtime::{Chart, GuideVisibility, bind};

const TIMELINE: &str = r#"
chart c(elapsed:f64, value:f64) {
    missing gap;
    interact select;
    animate timeline by elapsed every 1000 ms;
    line(elapsed,value);
}
"#;

const GUIDES: &str = r#"
    rule "Target" at y(4.0);
    region "Survey" at x(-4.0,5.0);
    region "Upper band" at y(9.0,20.0);
    rule "Off plot" at x(22.0);
"#;

fn timeline_source(guides: &str) -> String {
    TIMELINE.replace("    line", &format!("{guides}    line"))
}

#[test]
fn guides_clip_to_fixed_domains_and_keep_original_series_layout() {
    let rows = [
        json!([0., 0.]),
        json!([2., 4.]),
        json!([3., null]),
        json!([5., 9.]),
        json!([10., 10.]),
    ];
    let chart = bind(&timeline_source(GUIDES), "c", &rows, vec![]).unwrap();
    let encoded = to_value(&chart).unwrap();
    let chart: Chart = serde_json::from_value(encoded).unwrap();
    let plain = bind(TIMELINE, "c", &rows, vec![]).unwrap();
    let domains = Some([[0., 10.], [0., 10.]]);
    let scene = chart.layout_with_domains(640., 420., domains).unwrap();
    let control = plain.layout_with_domains(640., 420., domains).unwrap();
    assert_eq!(scene.ranges, control.ranges);
    assert_eq!(
        to_value(&scene.hits).unwrap(),
        to_value(&control.hits).unwrap()
    );
    assert_eq!(
        to_value(&scene.labels).unwrap(),
        to_value(&control.labels).unwrap()
    );
    assert_eq!(scene.lines, control.lines);
    assert_eq!(scene.dots, control.dots);
    assert_eq!(chart.frame_times, plain.frame_times);
    assert_eq!(
        scene.hits.iter().map(|hit| hit.index).collect::<Vec<_>>(),
        [0, 1, 3, 4]
    );
    assert_eq!(scene.guides.len(), 4);
    assert!(to_value(&control).unwrap().get("guides").is_none());

    let rendered = to_value(&scene).unwrap();
    let target = &scene.guides[0];
    let [left, target_y, right, target_y_again] = target.bounds.unwrap();
    assert_eq!(target_y, target_y_again);
    assert_eq!(target_y, scene.hits[1].pos[1]);
    assert_eq!(
        rendered["guides"][0],
        json!({"label":"Target","axis":"y","start":4.,"end":null,"clipped":false,
            "bounds":[left,target_y,right,target_y],"visibility":"visible"})
    );

    let survey = &scene.guides[1];
    let [band_left, top, survey_right, bottom] = survey.bounds.unwrap();
    assert!(survey.clipped);
    assert_eq!(survey.visibility, GuideVisibility::Clipped);
    assert_eq!((survey.start, survey.end), (-4., Some(5.)));
    assert_eq!(band_left, left);
    assert_eq!(survey_right, scene.hits[2].pos[0]);

    let upper = &scene.guides[2];
    assert!(upper.clipped);
    assert_eq!((upper.start, upper.end), (9., Some(20.)));
    assert_eq!(upper.bounds, Some([left, top, right, scene.hits[2].pos[1]]));
    assert_eq!(
        rendered["guides"][3],
        json!({"label":"Off plot","axis":"x","start":22.,"end":null,"clipped":true,"bounds":null,"visibility":"outside"})
    );

    assert!(scene.triangles.ends_with(&control.triangles));
    let background = &scene.triangles[..scene.triangles.len() - control.triangles.len()];
    assert_eq!(background[3], 5.); // Band uses grid pigment.
    let pigment = background.as_chunks::<4>().0;
    assert!(pigment.iter().any(|vertex| vertex[3] == 6.)); // Grid contrast inside bands.
    assert!(
        pigment
            .iter()
            .all(|[x, y, _, _]| (left..=right).contains(x) && (top..=bottom).contains(y))
    );
    let dashes = background
        .as_chunks::<24>()
        .0
        .iter()
        .filter(|quad| {
            quad[3] == 7. && quad[1] < target_y && quad[5] < target_y && quad[9] > target_y
        })
        .collect::<Vec<_>>();
    assert!(dashes.len() >= 2);
    assert!(dashes.windows(2).any(|dash| dash[0][8] < dash[1][0]));
}

#[test]
fn edge_rules_and_invisible_bands_keep_a_bounded_payload() {
    let base = "chart c(x:f64,y:f64) { missing reject; scatter(x,y); }";
    let visible_and_invisible = base.replace(
        "scatter",
        r#"
        rule "Right edge" at x(1.0);
        region "Touching only" at y(1.0,3.0);
        region "Entirely below" at y(-3.0,-2.0);
        scatter
    "#,
    );
    let rows = [json!([0., 0.]), json!([1., 1.])];
    let domains = Some([[0., 1.], [0., 1.]]);
    let scene = bind(&visible_and_invisible, "c", &rows, vec![])
        .unwrap()
        .layout_with_domains(16384., 16384., domains)
        .unwrap();
    let right = scene.hits[1].pos[0];
    assert!(scene.guides[0].bounds.is_some());
    assert!(!scene.guides[0].clipped);
    assert!(scene.guides[1..].iter().all(|guide| guide.bounds.is_none()
        && guide.clipped
        && guide.visibility == GuideVisibility::Outside));
    assert!(!scene.triangles.is_empty());
    assert!(scene.triangles.len() <= 128 * 24);
    assert!(
        scene
            .triangles
            .as_chunks::<4>()
            .0
            .iter()
            .all(|v| v[0] <= right)
    );

    let hidden = base.replace("scatter", r#"rule "Outside" at x(2.0); scatter"#);
    let hidden = bind(&hidden, "c", &rows, vec![])
        .unwrap()
        .layout(640., 420.)
        .unwrap();
    assert!(hidden.triangles.is_empty());
    assert!(hidden.guides[0].bounds.is_none());
}

#[test]
fn invalid_checked_and_materialized_guides_fail_closed() {
    let rows = [json!([0., 0.]), json!([1., 1.])];
    let source = timeline_source(GUIDES);
    for invalid in [
        source.replace("x(-4.0,5.0)", "x(5.0,-4.0)"),
        source.replace("x(-4.0,5.0)", "x(5.0,5.0)"),
        source.replace("    line", "    rule \"Fifth\" at x(1.0); line"),
        source.replace("    line", "    area"),
    ] {
        assert!(bind(&invalid, "c", &rows, vec![]).is_err());
    }
    let doc = to_value(bind(&source, "c", &rows, vec![]).unwrap()).unwrap();
    for (index, key, value) in [(1, "end", json!(-4.)), (0, "label", json!("\n"))] {
        let mut forged = doc.clone();
        forged["interaction"]["guides"][index][key] = value;
        let chart: Chart = serde_json::from_value(forged).unwrap();
        assert_eq!(chart.layout(640., 420.).unwrap_err().code, "E_INTERACTION");
    }
    let mut invalid_axis = doc.clone();
    invalid_axis["interaction"]["guides"][0]["axis"] = json!("z");
    assert!(serde_json::from_value::<Chart>(invalid_axis).is_err());
    let mut null_start = doc;
    null_start["interaction"]["guides"][0]["start"] = Value::Null;
    assert!(serde_json::from_value::<Chart>(null_start).is_err());
}

#[test]
fn subpixel_x_and_y_regions_report_intersection_independently_of_clipping() {
    let source = r#"
        chart c(x:f64,y:f64) {
            missing reject;
            region "Clipped width" at x(-10.0,1e-12);
            region "Clipped height" at y(999.9999999999999,1010.0);
            region "Unclipped width" at x(500.0,500.00000000000006);
            region "Unclipped height" at y(500.0,500.00000000000006);
            scatter(x,y);
        }
    "#;
    let chart = bind(
        source,
        "c",
        &[json!([0., 0.]), json!([1000., 1000.])],
        vec![],
    )
    .unwrap();
    let domains = Some([[0., 1000.], [0., 1000.]]);
    let scene = chart.layout_with_domains(640., 420., domains).unwrap();
    assert!(scene.triangles.is_empty());
    let states = scene
        .guides
        .iter()
        .map(|guide| (guide.visibility, guide.clipped, guide.bounds))
        .collect::<Vec<_>>();
    assert_eq!(
        states,
        [
            (GuideVisibility::BelowResolution, true, None),
            (GuideVisibility::BelowResolution, true, None),
            (GuideVisibility::BelowResolution, false, None),
            (GuideVisibility::BelowResolution, false, None),
        ]
    );
    assert_eq!(
        to_value(&scene.guides[0]).unwrap()["visibility"],
        "below_resolution"
    );
    for (w, h) in [
        (0., 420.),
        (640., 0.),
        (f32::INFINITY, 420.),
        (640., f32::NAN),
    ] {
        assert_eq!(
            chart.layout_with_domains(w, h, domains).unwrap_err().code,
            "E_LAYOUT"
        );
    }
}

#[test]
fn extreme_f64_guide_domain_keeps_finite_ordered_geometry() {
    let source = r#"
        chart c(x:f64,y:f64) {
            missing reject;
            region "Wide x" at x(-1.7976931348623157e308,1.0e308);
            region "Wide y" at y(-1.0e308,1.7976931348623157e308);
            rule "Centre" at x(0.0);
            scatter(x,y);
        }
    "#;
    let max = f64::MAX;
    let chart = bind(
        source,
        "c",
        &[json!([-max, -max]), json!([0., 0.]), json!([max, max])],
        vec![],
    )
    .unwrap();
    let scene = chart
        .layout_with_domains(640., 420., Some([[-max, max], [-max, max]]))
        .unwrap();
    assert!(scene.triangles.iter().all(|coord| coord.is_finite()));
    assert_eq!(
        (scene.guides[0].start, scene.guides[1].end),
        (-max, Some(max))
    );
    for guide in &scene.guides {
        let [l, t, r, b] = guide.bounds.unwrap();
        assert_eq!(guide.visibility, GuideVisibility::Visible);
        assert!([l, t, r, b].into_iter().all(f32::is_finite));
        assert!(0. <= l && l <= r && r <= 640. && 0. <= t && t <= b && b <= 420.);
    }
    let [l, _, r, _] = scene.guides[2].bounds.unwrap();
    assert_eq!(l, r);
    assert_eq!(l, scene.hits[1].pos[0]);
}
