use serde_json::{Map, Value, json, to_value};
use viz_lang_compiler::{Callout, CalloutAnchor, Interaction};
use viz_runtime::{Chart, bind};

const SOURCE: &str = r#"
pub chart c(x:f64,y:f64) {
    missing gap;
    interact select;
    callout "Peak" at mark(0, 1);
    callout "Current sample" at selection;
    animate selection 320 ms smoothstep;
    line(x,y);
}
"#;

#[test]
fn checked_bind_and_layout_preserve_selection_and_place_only_static_callouts() {
    let chart = bind(
        SOURCE,
        "c",
        &[json!([0., 0.]), json!([1., 1.]), json!([2., 0.])],
        vec![],
    )
    .unwrap();
    let encoded = to_value(&chart).unwrap();
    let interaction = &encoded["interaction"];
    assert_eq!(interaction["select"], true);
    assert_eq!(
        interaction["animation"],
        json!({"duration_ms":320,"easing":"smoothstep"})
    );
    assert_eq!(
        interaction["callouts"][1],
        json!({"label":"Current sample","anchor":{"kind":"selection"}})
    );

    let decoded: Chart = serde_json::from_value(encoded).unwrap();
    let scene = decoded.layout(480., 360.).unwrap();
    assert_eq!(scene.callouts.len(), 1);
    let callout = &scene.callouts[0];
    let hit = scene.hits.iter().find(|hit| hit.index == 1).unwrap();
    assert_eq!(callout.point, [hit.pos[0], hit.pos[1]]);
    let obj: Map<String, Value> = to_value(callout).unwrap().as_object().unwrap().clone();
    assert_eq!(
        obj.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "bounds", "index", "label", "leader", "point", "series", "text"
        ]
    );
    let resized = decoded.layout(280., 240.).unwrap();
    assert_ne!(resized.callouts[0].point, callout.point);
}

#[test]
fn crowded_anchors_fit_at_minimum_viewport_and_keep_full_labels() {
    let rows: Vec<_> = (0..8).map(|_| json!([1., 1.])).collect();
    let mut chart = bind(
        "chart c(x:f64,y:f64){missing reject;scatter(x,y);}",
        "c",
        &rows,
        vec![],
    )
    .unwrap();
    let label = "Wide 漢字 label ".repeat(6);
    chart.interaction = Some(Interaction {
        select: false,
        callouts: (0..8)
            .map(|index| Callout {
                label: label.clone(),
                anchor: CalloutAnchor::Mark { series: 0, index },
            })
            .collect(),
        animation: None,
    });
    let scene = chart.layout(280., 240.).unwrap();
    assert_eq!(scene.callouts.len(), 8);
    for (i, callout) in scene.callouts.iter().enumerate() {
        assert_eq!(callout.label, label);
        assert!(callout.text.ends_with('…'));
        let [l, t, r, b] = callout.bounds;
        let [x, y] = callout.leader;
        assert!(l >= 0. && t >= 0. && r <= 280. && b <= 240.);
        assert!((l..=r).contains(&x) && (t..=b).contains(&y));
        assert!(x == l || x == r || y == t || y == b);
        for previous in &scene.callouts[..i] {
            let [pl, pt, pr, pb] = previous.bounds;
            assert!(r <= pl || l >= pr || b <= pt || t >= pb);
        }
    }
}

#[test]
fn raw_charts_and_bound_rows_cannot_bypass_callout_validation() {
    let invalid = bind(SOURCE, "c", &[json!([0., 0.]), json!([1., null])], vec![]).unwrap_err();
    assert_eq!(invalid.code, "E_INTERACTION");
    assert!(invalid.message.contains("gap"));

    let chart = bind(
        "chart c(x:f64,y:f64){missing reject;scatter(x,y);}",
        "c",
        &[json!([0., 0.])],
        vec![],
    )
    .unwrap();
    let legacy = to_value(&chart).unwrap();
    assert!(legacy.get("interaction").is_none());
    assert!(
        to_value(chart.layout(280., 240.).unwrap())
            .unwrap()
            .get("callouts")
            .is_none()
    );

    for metadata in [
        json!({"select":true,"callouts":[{"label":"Missing","anchor":{"kind":"mark","series":2,"index":0}}],"animation":null}),
        json!({"select":true,"callouts":[{"label":"A\nB","anchor":{"kind":"mark","series":0,"index":0}}],"animation":null}),
        json!({"select":true,"callouts":[],"animation":{"duration_ms":10001,"easing":"linear"}}),
        json!({"select":false,"callouts":[{"label":"Selection","anchor":{"kind":"selection"}}],"animation":null}),
    ] {
        let mut document = legacy.clone();
        document["interaction"] = metadata;
        let parsed: Chart = serde_json::from_value(document).unwrap();
        assert_eq!(parsed.layout(280., 240.).unwrap_err().code, "E_INTERACTION");
    }
}
