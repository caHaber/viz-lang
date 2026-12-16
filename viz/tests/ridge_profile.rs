//! Independent grid-index oracle from the paired synthetic JSON fixture.
use serde_json::{Value, json};
use viz_runtime::ridge_profile::{RidgeProfileRequest, public_profile};

fn call(request: Value) -> viz_lang_compiler::VizResult<Value> {
    public_profile(serde_json::from_value(request).unwrap())
}

#[test]
fn exact_east_and_north_transactions_replay_the_same_original_point() {
    let raw: Vec<[f32; 3]> =
        serde_json::from_str(include_str!("../examples/normalized.json")).unwrap();
    assert_eq!(raw.len(), 49 * 49);
    for ordinal in [0, 47, 48, 49, 101, 511, 512, 2048, 2400] {
        let positions = [ordinal % 49, ordinal / 49];
        let mut cuts = Vec::new();
        for (axis, name) in ["ridge_east", "ridge_north"].into_iter().enumerate() {
            let receipt = call(json!({"axis":axis,"ordinal":ordinal})).unwrap();
            assert_eq!(receipt["format"], "viz-lang:ridge-profile@1");
            assert_eq!(receipt["chart"], name);
            assert_eq!(receipt["axis"], axis);
            assert_eq!(receipt["ordinal"], ordinal);
            assert_eq!(receipt["selected_row"], positions[axis]);
            assert_eq!(receipt["metadata"]["frame"], "local-enu");
            assert_eq!(receipt["metadata"]["data_kind"], "synthetic");
            assert_eq!(
                receipt["metadata"]["batch_rows"],
                json!([512, 512, 512, 512, 353])
            );
            assert_eq!(receipt["columns"], json!(["position", "elevation_cm"]));
            assert_eq!(receipt["input_units"], json!(["km", "cm"]));
            assert_eq!(receipt["units"], json!(["km", "m"]));
            assert_eq!(receipt["rows"].as_array().unwrap().len(), 49);
            assert_eq!(receipt["ordinals"].as_array().unwrap().len(), 49);
            let [east, north, elevation] = raw[ordinal].map(f64::from);
            assert_eq!(
                receipt["selected"],
                json!({"ordinal":ordinal,"east_km":east,"north_km":north,
                "elevation_cm":elevation,"elevation_m":elevation/100.0})
            );
            for i in 0..49 {
                let [east, north] = if axis == 0 {
                    [i, positions[1]]
                } else {
                    [positions[0], i]
                };
                let input_ordinal = north * 49 + east;
                let point = raw[input_ordinal];
                assert_eq!(receipt["ordinals"][i], input_ordinal);
                assert_eq!(
                    receipt["rows"][i],
                    json!([f64::from(point[axis]), f64::from(point[2])])
                );
            }
            assert_eq!(call(receipt["request"].clone()).unwrap(), receipt);
            cuts.push(receipt);
        }
        assert_eq!(cuts[0]["selected"], cuts[1]["selected"]);
        assert_eq!(cuts[0]["grid"], cuts[1]["grid"]);
        assert_ne!(cuts[0]["identity"], cuts[1]["identity"]);
    }
}

#[test]
fn request_guards_refuse_unchecked_axes_ordinals_and_identity_drift() {
    for malformed in [
        json!({"axis":0.5,"ordinal":101}),
        json!({"axis":"0","ordinal":101}),
        json!({"axis":0,"ordinal":-1}),
        json!({"axis":0,"ordinal":101.5}),
        json!({"axis":0,"ordinal":4294967296u64}),
        json!({"axis":0,"ordinal":101,"frame":"WGS84"}),
        json!({"axis":0}),
    ] {
        assert!(serde_json::from_value::<RidgeProfileRequest>(malformed).is_err());
    }
    for invalid in [
        json!({"axis":2,"ordinal":101}),
        json!({"axis":0,"ordinal":2401}),
    ] {
        assert_eq!(call(invalid).unwrap_err().code, "E_RIDGE_PROFILE");
    }
    let original = call(json!({"axis":0,"ordinal":101})).unwrap();
    for (key, changed) in [
        ("axis", json!(1)),
        ("ordinal", json!(102)),
        ("expected_grid", json!("wrong-grid")),
        ("expected_identity", json!("wrong-cut")),
    ] {
        let mut request = original["request"].clone();
        request[key] = changed;
        let diagnostic = call(request).unwrap_err();
        assert_eq!(diagnostic.code, "E_STALE");
        assert_ne!(
            diagnostic.details.as_ref().unwrap()["expected"],
            diagnostic.details.as_ref().unwrap()["actual"]
        );
    }
}
