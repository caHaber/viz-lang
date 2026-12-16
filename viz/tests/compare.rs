use serde_json::json;
use viz_lang_compiler::{parse, verify};
use viz_runtime::compare::{Spec, compare};

const SOURCE: &str = include_str!("../examples/paired.viz");
fn fixture() -> Spec {
    serde_json::from_value(json!({
        "left":{"chart":"sepals","key":"id","group":"species","rows":[
            {"id":"a","length":1.0,"width":2.0,"species":"iris"},
            {"id":"drop","length":null,"width":2.0,"species":"iris"},
            {"id":"b","length":4.0,"width":5.0,"species":"iris"},
            {"id":"c","length":8.0,"width":9.0,"species":"other"}
        ]},
        "right":{"chart":"petals","key":"sample","group":"kind","rows":[
            {"sample":"c","length":2.5,"width":3.0,"kind":"other"},
            {"sample":"a","length":1.0,"width":0.5,"kind":"iris"},
            {"sample":"drop","length":3.0,"width":2.0,"kind":"iris"}
        ]},
        "shared":[true,true]
    }))
    .unwrap()
}

#[test]
fn stable_keys_survive_drop_filter_shuffle_and_viewport_changes() {
    let p = parse(SOURCE).unwrap();
    let report = verify(&p).unwrap();
    let result = compare(&p, &report, &fixture()).unwrap();
    assert_eq!(
        (result.matched, result.only_left, result.only_right),
        (2, 1, 1)
    );
    assert_eq!(result.left.retained, [0, 2, 3]);
    assert_eq!(result.left.keys, ["a", "b", "c"]);
    assert_eq!(result.left.peer, [Some(1), None, Some(0)]);
    assert_eq!(result.right.peer, [Some(2), Some(0), None]);
    assert_eq!(result.left.model.axes[0], "Length (cm)");
    assert_eq!(result.left.units, ["cm", "cm"]);
    assert_eq!(result.left.domains, result.right.domains);
    let left = result
        .left
        .model
        .layout_with_domains(520., 330., Some(result.left.domains))
        .unwrap();
    let mut hidden = result.right.model;
    hidden.series[0].points.fill(None);
    let right = hidden
        .layout_with_domains(310., 264., Some(result.right.domains))
        .unwrap();
    assert_eq!(left.ranges, right.ranges);
    assert_eq!(left.hits.len(), 3);
    assert!(right.hits.is_empty());
    assert!(
        result
            .left
            .model
            .layout_with_domains(520., 330., Some([[3., 5.], [1., 3.]]))
            .is_err()
    );
    let p = parse(&SOURCE.replace("as \"Sepal\";", "as \"Sepal\" when length < 8.0;")).unwrap();
    let filtered = compare(&p, &verify(&p).unwrap(), &fixture()).unwrap();
    assert_eq!(filtered.matched, 1);
    assert_eq!(filtered.right.peer[0], None);
}

#[test]
fn incoherent_keys_and_cross_unit_scales_are_rejected() {
    let p = parse(SOURCE).unwrap();
    let report = verify(&p).unwrap();
    for (row, key, value) in [(1, "id", "a"), (0, "id", ""), (0, "species", "rose")] {
        let mut spec = fixture();
        spec.left.rows[row][key] = json!(value);
        assert_eq!(compare(&p, &report, &spec).unwrap_err().code, "E_COMPARE");
    }
    let p = parse(&SOURCE.replacen("units \"cm\"", "units \"mm\"", 1)).unwrap();
    let report = verify(&p).unwrap();
    let mut spec = fixture();
    assert_eq!(
        compare(&p, &report, &spec).unwrap_err().code,
        "E_COMPARE_UNIT"
    );
    spec.shared = [false, true];
    let different = compare(&p, &report, &spec).unwrap();
    assert_ne!(different.left.domains[0], different.right.domains[0]);
    assert_eq!(different.left.domains[1], different.right.domains[1]);
}
