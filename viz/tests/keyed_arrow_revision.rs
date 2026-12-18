use serde_json::json;
use viz_runtime::arrow_revision::{MAX_METADATA_BYTES, arrow_ipc_id, review_arrow_keyed};

const BEFORE: &[u8] = include_bytes!("../../arrow/fixtures/buoy-before.arrows");
const AFTER: &[u8] = include_bytes!("../../arrow/fixtures/buoy-after.arrows");
const SIGNED: &[u8] = include_bytes!("../../arrow/fixtures/signed.arrows");

#[test]
fn keyed_report_preserves_large_ids_and_reports_only_ordinal_changes() {
    let report = review_arrow_keyed(
        BEFORE,
        &arrow_ipc_id(BEFORE),
        AFTER,
        &arrow_ipc_id(AFTER),
        "sample_id",
    )
    .unwrap();
    let report = serde_json::to_value(report).unwrap();
    assert_eq!(report["bytes_equal"], false);
    assert_eq!(report["keyed_equal"], false);
    assert_eq!(report["logical_equal"], false);
    assert_eq!(report["key_column"], 1);
    assert_eq!(report["rows"]["removed"], json!({"count":1,"sample":[0]}));
    assert_eq!(report["rows"]["added"], json!({"count":2,"sample":[0,4]}));
    assert_eq!(report["rows"]["reordered"], json!({"count":0,"sample":[]}));
    assert_eq!(
        report["rows"]["values"]["sample"],
        json!([[1, 1], [2, 2], [3, 3]])
    );
    assert!(
        report["cells"]["missingness"]["sample"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p == &json!([1, 1, 3]))
    );
    let output = report.to_string();
    assert!(!output.contains("sample_id"));
    assert!(!output.contains("9007199254740992"));
}

#[test]
fn invalid_key_review_reports_safe_roles_and_bounds() {
    for (before, after, key, description) in [
        (BEFORE, AFTER, "", "nonempty"),
        (BEFORE, AFTER, "private-key", "Before input lacks"),
        (BEFORE, AFTER, "temperature", "column 2"),
        (SIGNED, SIGNED, "i64", "row 2, column 1"),
        (BEFORE, &AFTER[..AFTER.len() - 4], "station", "After input"),
    ] {
        let error = review_arrow_keyed(
            before,
            &arrow_ipc_id(before),
            after,
            &arrow_ipc_id(after),
            key,
        )
        .unwrap_err();
        assert_eq!(error.code, "E_ARROW_REVISION");
        assert!(error.message.contains(description), "{error:?}");
        assert!(!error.message.contains(key) || key.is_empty(), "{error:?}");
    }
    let oversized_key = "k".repeat(MAX_METADATA_BYTES + 1);
    let error = review_arrow_keyed(
        BEFORE,
        &arrow_ipc_id(BEFORE),
        AFTER,
        &arrow_ipc_id(AFTER),
        &oversized_key,
    )
    .unwrap_err();
    assert_eq!(error.code, "E_ARROW_REVISION");
    assert!(error.message.contains("metadata size limit"));
}
