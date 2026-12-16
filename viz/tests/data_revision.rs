use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use viz_runtime::data_revision::{SnapshotInput, review_data};

fn snapshot(raw: String) -> SnapshotInput {
    let data_id = format!("{:x}", Sha256::digest(raw.as_bytes()));
    packet(raw, &data_id)
}

fn packet(raw: String, data_id: &str) -> SnapshotInput {
    serde_json::from_value(json!({"json":raw, "data_id":data_id})).unwrap()
}

fn data(rows: &str, categories: &str) -> SnapshotInput {
    snapshot(format!(r#"["viz-lang-data-1",{rows},{categories}]"#))
}

fn review(before: &SnapshotInput, after: &SnapshotInput) -> Value {
    serde_json::to_value(review_data(before, after).unwrap()).unwrap()
}

#[test]
fn compares_exact_rows_and_category_keys_without_private_values() {
    let before = data(
        r#"[[9007199254740993,0.0],[1,-0.0],{"x":3,"y":1.0}]"#,
        r#"["private-original","retained","retained"]"#,
    );
    let after = data(
        r#"[[9007199254740992,0.0],[1,0.0],{"x":3,"y":1.0},[4,1.0]]"#,
        r#"["retained","private-incoming","retained","private-incoming"]"#,
    );
    let diff = review(&before, &after);
    assert_eq!(
        diff,
        json!({
            "rows": {
                "before":3, "after":4,
                "changed":{"count":2,"sample":[0,1]},
                "removed":{"count":0,"sample":[]},
                "added":{"count":1,"sample":[3]}
            },
            "categories": {
                "before":3, "after":4,
                "changed":{"count":2,"sample":[0,1]},
                "removed":{"count":0,"sample":[]},
                "added":{"count":1,"sample":[3]},
                "keysRemoved":{"count":1,"sample":[0]},
                "keysAdded":{"count":1,"sample":[1]}
            }
        })
    );
    let rendered = diff.to_string();
    assert!(!rendered.contains("private"));
    assert!(!rendered.contains("900719925474099"));
}

#[test]
fn compares_canonical_identity_even_when_raw_spelling_differs() {
    let canonical = r#"["viz-lang-data-1",[{"x":1,"y":1.0}],["escaped"]]"#;
    let before = snapshot(canonical.to_owned());
    let rewritten = packet(
        r#"["viz-lang-data-1", [ { "y":1.00,"x":1 } ], ["\u0065scaped"] ]"#.into(),
        &format!("{:x}", Sha256::digest(canonical.as_bytes())),
    );
    assert_eq!(review(&before, &rewritten)["rows"]["changed"]["count"], 0);
    assert_eq!(
        review(&before, &rewritten)["categories"]["changed"]["count"],
        0
    );
}

#[test]
fn rejects_invalid_fingerprints_without_echoing_private_values() {
    let valid = data("[]", "[]");
    for altered in [
        packet(r#"["viz-lang-data-1",[],["secret-value"]]"#.into(), "stale"),
        packet(r#"["viz-lang-data-1",[],"secret-value"]"#.into(), "stale"),
    ] {
        let error = review_data(&valid, &altered).unwrap_err();
        assert_eq!(error.code, "E_SNAPSHOT_DATA");
        assert!(
            !serde_json::to_string(&error)
                .unwrap()
                .contains("secret-value")
        );
    }
}

#[test]
fn limits_input_work_and_report_positions() {
    let repeated = |value: &str, count| format!("[{}]", vec![value; count].join(","));
    let empty = data("[]", "[]");
    let old = data(&repeated("[0,0.0]", 12), "[]");
    let next = data(&repeated("[1,0.0]", 12), "[]");
    assert_eq!(
        review(&old, &next)["rows"]["changed"],
        json!({"count":12,"sample":[0,1,2,3,4,5,6,7]})
    );
    for large in [
        packet("é".repeat(600_000), "invalid-fingerprint"),
        data(&repeated("[0,0.0]", 20_001), "[]"),
        data("[]", &repeated(r#""hidden""#, 2_001)),
    ] {
        assert!(
            review(&empty, &large)["unavailable"]
                .as_str()
                .unwrap()
                .contains("limit")
        );
    }
}
