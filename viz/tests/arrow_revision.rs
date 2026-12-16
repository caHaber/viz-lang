use serde_json::{Value, json};
use std::collections::BTreeMap;
use viz_lang_arrow::{DenseStream, Kind, decode};
use viz_runtime::arrow_revision::{
    MAX_BATCHES, MAX_COLUMNS, MAX_IPC_BYTES, MAX_ROWS, arrow_ipc_id, review_arrow,
};

const SIGNED: &[u8] = include_bytes!("../../arrow/fixtures/signed.arrows");
const RIDGE: &[u8] = include_bytes!("../../arrow/fixtures/normalized.arrows");
const FILE: &[u8] = include_bytes!("../../arrow/fixtures/iris.arrow");

fn review(before: &[u8], after: &[u8]) -> Value {
    serde_json::to_value(
        review_arrow(before, &arrow_ipc_id(before), after, &arrow_ipc_id(after)).unwrap(),
    )
    .unwrap()
}

fn dense(names: &[&str], words: &[u32], batch_rows: usize) -> Vec<u8> {
    DenseStream {
        kind: Kind::I32,
        columns: &names
            .iter()
            .map(|name| name.to_string())
            .collect::<Vec<_>>(),
        words,
        metadata: BTreeMap::new(),
        field_metadata: BTreeMap::new(),
        batch_rows: Some(batch_rows),
    }
    .encode()
    .unwrap()
}

fn empty_as(bytes: &[u8]) -> Vec<u8> {
    let meta = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
    [
        bytes[..8 + meta].to_vec(),
        bytes[bytes.len() - 8..].to_vec(),
    ]
    .concat()
}

fn position(bytes: &[u8], part: &[u8]) -> usize {
    part.as_ptr().addr() - bytes.as_ptr().addr()
}

#[test]
fn exact_digest_and_logical_equality_are_independent_of_batch_packing() {
    assert_eq!(
        arrow_ipc_id(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let words = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9];
    let before = dense(&["private-a", "private-b"], &words, 2);
    let packed = dense(&["private-a", "private-b"], &words, 4);
    assert_eq!(review(&before, &before)["bytes_equal"], true);
    let revised = review(&before, &packed);
    assert_eq!(revised["logical_equal"], true);
    assert_eq!(revised["bytes_equal"], false);
    assert_eq!(revised["rows"]["before"], 5);
    assert_eq!(revised["rows"]["after"], 5);
    assert_eq!(revised["columns"], 2);

    let mut changed = words;
    changed[7] = 314;
    let altered = dense(&["private-a", "private-b"], &changed[..8], 3);
    let diff = review(&before, &altered);
    assert_eq!(diff["rows"]["values"], json!({"count":1,"sample":[3]}));
    assert_eq!(diff["cells"]["values"], json!({"count":1,"sample":[[3,1]]}));
    assert_eq!(diff["rows"]["removed"], json!({"count":1,"sample":[4]}));
    assert_eq!(
        review(&altered, &before)["rows"]["added"],
        json!({"count":1,"sample":[4]})
    );
    assert!(!diff.to_string().contains("private"));
    assert!(!diff.to_string().contains("314"));
}

#[test]
fn exact_signed_float_text_and_validity_changes_use_global_positions() {
    let batches = decode(SIGNED).unwrap();
    let mut revision = SIGNED.to_vec();
    let a = position(SIGNED, batches[0].columns[1].values);
    revision[a..a + 8].copy_from_slice(&i64::MIN.to_le_bytes());
    let a = position(SIGNED, batches[0].columns[2].values) + 4;
    revision[a..a + 4].copy_from_slice(&0f32.to_le_bytes());
    let a = position(SIGNED, batches[0].columns[3].values) + 8;
    revision[a..a + 8].copy_from_slice(&0f64.to_le_bytes());
    let a = position(SIGNED, batches[0].columns[5].text(1).unwrap().as_bytes());
    revision[a..a + 2].copy_from_slice("γ".as_bytes());
    let a = position(SIGNED, batches[1].columns[1].values);
    // This whole slot is null. Its payload contributes only to byte identity.
    let mut null_only = SIGNED.to_vec();
    null_only[a..a + 8].copy_from_slice(&98765i64.to_le_bytes());
    assert_eq!(review(SIGNED, &null_only)["logical_equal"], true);
    assert_eq!(review(SIGNED, &null_only)["bytes_equal"], false);
    let a = position(SIGNED, batches[2].columns[4].validity);
    revision[a] ^= 3;
    let a = position(SIGNED, batches[2].columns[3].values);
    let previous = u64::from_le_bytes(revision[a..a + 8].try_into().unwrap());
    revision[a..a + 8].copy_from_slice(&(previous + 1).to_le_bytes());
    let diff = review(SIGNED, &revision);
    assert_eq!(diff["rows"]["values"], json!({"count":3,"sample":[0,1,4]}));
    assert_eq!(
        diff["cells"]["values"],
        json!({"count":5,"sample":[[0,1],[1,2],[1,3],[1,5],[4,3]]})
    );
    assert_eq!(
        diff["cells"]["missingness"],
        json!({"count":2,"sample":[[4,4],[5,4]]})
    );
    assert_eq!(
        diff["rows"]["missingness"],
        json!({"count":2,"sample":[4,5]})
    );
}

#[test]
fn schema_comparison_checks_metadata_nullability_order_and_empty_inputs() {
    let batches = decode(RIDGE).unwrap();
    let first = &batches[0];
    let names: Vec<_> = first.columns.iter().map(|col| col.name.clone()).collect();
    let fields = first
        .columns
        .iter()
        .map(|col| (col.name.clone(), col.metadata.clone()))
        .collect();
    let data = DenseStream {
        kind: Kind::F32,
        columns: &names,
        words: &[0, 0, 0],
        metadata: first.metadata.clone(),
        field_metadata: fields,
        batch_rows: None,
    }
    .encode()
    .unwrap();
    let empty = empty_as(RIDGE);
    let dense_empty = empty_as(&data);
    assert_eq!(review(&empty, &empty)["logical_equal"], true);
    assert_eq!(review(&empty, &empty)["rows"]["before"], 0);
    assert!(
        review(&empty, &dense_empty)["unavailable"]
            .as_str()
            .unwrap()
            .contains("schemas")
    );
    let a = dense(&["private-a", "private-b"], &[0, 0], 1);
    let b = dense(&["private-b", "private-a"], &[0, 0], 1);
    assert!(
        review(&a, &b)["unavailable"]
            .as_str()
            .unwrap()
            .contains("schemas")
    );

    let mut metadata_changed = RIDGE.to_vec();
    let offset = RIDGE.windows(9).position(|w| w == b"local-enu").unwrap();
    metadata_changed[offset..offset + 9].copy_from_slice(b"other-enu");
    let mismatch = review(RIDGE, &metadata_changed).to_string();
    assert!(mismatch.contains("schemas"));
    assert!(!mismatch.contains("other-enu"));

    let mut metadata_changed = RIDGE.to_vec();
    let offset = RIDGE.windows(9).position(|w| w == b"elevation").unwrap();
    metadata_changed[offset..offset + 9].copy_from_slice(b"private-z");
    let mismatch = review(RIDGE, &metadata_changed).to_string();
    assert!(mismatch.contains("schemas"));
    assert!(!mismatch.contains("private-z"));

    let nonempty = review(&empty, RIDGE);
    assert_eq!(
        nonempty["rows"]["added"],
        json!({"count":2401,"sample":[0,1,2,3,4,5,6,7]})
    );
}

#[test]
fn pinning_validation_budgets_and_report_samples_fail_closed() {
    let base = dense(&["private-a"], &[0; 20], 4);
    let revision = dense(&["private-a"], &[1; 20], 9);
    assert_eq!(
        review(&base, &revision)["rows"]["values"],
        json!({"count":20,"sample":[0,1,2,3,4,5,6,7]})
    );
    for id in [
        "private-id".to_string(),
        arrow_ipc_id(&base).to_uppercase(),
        arrow_ipc_id(&revision),
    ] {
        let err = review_arrow(&base, &id, &revision, &arrow_ipc_id(&revision)).unwrap_err();
        assert_eq!(err.code, "E_ARROW_REVISION");
        assert!(!serde_json::to_string(&err).unwrap().contains("private"));
    }

    for stream in [
        FILE.to_vec(),
        base[..base.len() - 4].to_vec(),
        [base.clone(), vec![1]].concat(),
        [base.clone(), base.clone()].concat(),
    ] {
        assert_eq!(
            review_arrow(&base, &arrow_ipc_id(&base), &stream, &arrow_ipc_id(&stream))
                .unwrap_err()
                .code,
            "E_ARROW_REVISION"
        );
    }
    let mut private_schema = dense(&["private-a", "private-b"], &[0, 0], 1);
    let duplicate = private_schema
        .windows(9)
        .position(|w| w == b"private-b")
        .unwrap();
    private_schema[duplicate..duplicate + 9].copy_from_slice(b"private-a");
    let error = review_arrow(
        &base,
        &arrow_ipc_id(&base),
        &private_schema,
        &arrow_ipc_id(&private_schema),
    )
    .unwrap_err();
    assert_eq!(error.code, "E_ARROW_REVISION");
    assert!(!serde_json::to_string(&error).unwrap().contains("private-a"));
    let large_metadata = DenseStream {
        kind: Kind::I32,
        columns: &["private-a".into()],
        words: &[0],
        metadata: BTreeMap::from([("private-note".into(), "x".repeat(33 * 1024))]),
        field_metadata: BTreeMap::new(),
        batch_rows: None,
    }
    .encode()
    .unwrap();
    let wide = (0..=MAX_COLUMNS)
        .map(|i| format!("column{i}"))
        .collect::<Vec<_>>();
    let labels = wide.iter().map(String::as_str).collect::<Vec<_>>();
    for stream in [
        vec![0; MAX_IPC_BYTES + 1],
        large_metadata,
        dense(&["private-a"], &vec![0; MAX_ROWS + 1], 1024),
        dense(&["private-a"], &vec![0; MAX_BATCHES + 1], 1),
        dense(&labels, &vec![0; MAX_COLUMNS + 1], 1),
    ] {
        assert!(
            review(&base, &stream)["unavailable"]
                .as_str()
                .unwrap()
                .contains("limits")
        );
    }
}

#[test]
fn equal_nan_payloads_match_and_distinct_payloads_change_exact_cells() {
    let batches = decode(SIGNED).unwrap();
    let float32 = position(SIGNED, batches[0].columns[2].values);
    let float64 = position(SIGNED, batches[0].columns[3].values) + 8;
    let with_nan = |payload: u32| {
        let mut bytes = SIGNED.to_vec();
        bytes[float32..float32 + 4].copy_from_slice(&(0x7fc0_0000 | payload).to_le_bytes());
        bytes[float64..float64 + 8]
            .copy_from_slice(&(0x7ff8_0000_0000_0000 | u64::from(payload)).to_le_bytes());
        bytes
    };
    let first = with_nan(1);
    assert_eq!(review(&first, &first)["logical_equal"], true);
    let changed = review(&first, &with_nan(2));
    assert_eq!(changed["logical_equal"], false);
    assert_eq!(
        changed["cells"]["values"],
        json!({"count":2,"sample":[[0,2],[1,3]]})
    );
    assert_eq!(changed["cells"]["missingness"]["count"], 0);
}
