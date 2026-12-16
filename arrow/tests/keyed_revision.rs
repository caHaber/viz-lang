use arrow_format::ipc::{MessageRef, planus::ReadAsRoot};
use std::collections::BTreeMap;
use viz_lang_arrow::{
    DenseStream, KeyedRevisionError, Kind, RevisionLimits, RevisionSide, RevisionStreamError,
    review_keyed,
};

const LIMITS: RevisionLimits = RevisionLimits {
    input_bytes: 1_048_576,
    metadata_bytes: 32768,
    columns: 64,
    rows: 20_000,
    batches: 128,
};
const BEFORE: &[u8] = include_bytes!("../fixtures/buoy-before.arrows");
const AFTER: &[u8] = include_bytes!("../fixtures/buoy-after.arrows");
const SIGNED: &[u8] = include_bytes!("../fixtures/signed.arrows");

fn dense(names: &[&str], words: &[u32], batch_rows: usize, kind: Kind) -> Vec<u8> {
    let columns: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
    DenseStream {
        kind,
        columns: &columns,
        words,
        metadata: BTreeMap::new(),
        field_metadata: BTreeMap::new(),
        batch_rows: Some(batch_rows),
    }
    .encode()
    .unwrap()
}

#[test]
fn insertion_and_deletion_do_not_count_as_reordering() {
    let first = dense(
        &["private-key", "private-value"],
        &[10, 1, 20, 2, 30, 3, 40, 4],
        3,
        Kind::I32,
    );
    let after = [50, 5, 10, 1, 30, 31, 40, 4];
    for batch_rows in [1, 2, 4] {
        let second = dense(
            &["private-key", "private-value"],
            &after,
            batch_rows,
            Kind::I32,
        );
        let report = review_keyed(&first, &second, "private-key", LIMITS).unwrap();
        assert_eq!(report.rows.added.sample, [0]);
        assert_eq!(report.rows.removed.sample, [1]);
        assert_eq!(report.rows.reordered.count, 0);
        assert_eq!(report.rows.values.sample, [[2, 2]]);
        assert_eq!(report.cells.values.sample, [[2, 2, 1]]);
        assert!(!report.logical_equal && !report.keyed_equal);
        assert!(!format!("{report:?}").contains("private-"));
    }
}

#[test]
fn matching_rows_can_be_reordered_and_changed_independently() {
    let names = ["key", "value"];
    let before = dense(&names, &[1, 10, 2, 20, 3, 30, 4, 40], 2, Kind::I32);
    let after = dense(&names, &[2, 21, 1, 10, 5, 50, 4, 40], 3, Kind::I32);
    let report = review_keyed(&before, &after, "key", LIMITS).unwrap();
    assert_eq!(report.rows.reordered.sample, [[0, 1], [1, 0]]);
    assert_eq!(report.rows.values.sample, [[1, 0]]);
    assert_eq!(report.cells.values.sample, [[1, 0, 1]]);
    assert_eq!(report.rows.added.sample, [2]);
    assert_eq!(report.rows.removed.sample, [2]);
    assert_eq!(report.rows.missingness.count, 0);

    let repacked = dense(&names, &[1, 10, 2, 20, 3, 30, 4, 40], 1, Kind::I32);
    let report = review_keyed(&before, &repacked, "key", LIMITS).unwrap();
    assert!(report.logical_equal && report.keyed_equal && !report.bytes_equal);
}

fn next_message(stream: &[u8], offset: usize) -> usize {
    assert_eq!(&stream[offset..offset + 4], &[255; 4]);
    let metadata_len = u32::from_le_bytes(stream[offset + 4..offset + 8].try_into().unwrap());
    let metadata_start = offset + 8;
    let body_start = metadata_start + metadata_len as usize;
    let message = MessageRef::read_as_root(&stream[metadata_start..body_start]).unwrap();
    body_start + message.body_length().unwrap() as usize
}

#[test]
fn text_key_reordering_keeps_values_and_reports_exact_source_slots() {
    // Retain every individual batch and swap their order without modifying
    // any cell. Buoy input partitions the four observations into 1 and 3.
    let schema_end = next_message(BEFORE, 0);
    let first_end = next_message(BEFORE, schema_end);
    let second_end = next_message(BEFORE, first_end);
    let reverse = [
        &BEFORE[..schema_end],
        &BEFORE[first_end..second_end],
        &BEFORE[schema_end..first_end],
        &BEFORE[second_end..],
    ]
    .concat();
    let report = review_keyed(BEFORE, &reverse, "station", LIMITS).unwrap();
    assert!(report.keyed_equal);
    assert!(!report.logical_equal && !report.bytes_equal);
    assert_eq!(
        report.rows.reordered.sample,
        [[0, 3], [1, 0], [2, 1], [3, 2]]
    );
    assert_eq!(report.rows.values.count + report.rows.missingness.count, 0);
    let mut changed_text = BEFORE.to_vec();
    let offset = changed_text
        .windows(4)
        .position(|word| word == b"B-12")
        .unwrap();
    changed_text[offset] = b'b';
    let changed = review_keyed(BEFORE, &changed_text, "station", LIMITS).unwrap();
    assert_eq!(changed.rows.added.sample, [0]);
    assert_eq!(changed.rows.removed.sample, [0]);
    assert_eq!(changed.rows.reordered.count, 0);
    let raw = format!("{report:?}");
    for private in ["station", "B-12", "H-06"] {
        assert!(!raw.contains(private));
    }
}

#[test]
fn exact_i64_keys_and_signed_zero_cell_changes_remain_distinct() {
    let numbers = review_keyed(BEFORE, AFTER, "sample_id", LIMITS).unwrap();
    // 9007199254740992 and 9007199254740993 are distinct IDs. A JS Number
    // conversion would incorrectly match these rows as changes.
    assert_eq!(numbers.key_column, 1);
    assert_eq!(numbers.rows.removed.sample, [0]);
    assert_eq!(numbers.rows.added.sample, [0, 4]);
    assert_eq!(numbers.rows.reordered.count, 0);
    assert_eq!(numbers.rows.values.sample, [[1, 1], [2, 2], [3, 3]]);
    assert_eq!(numbers.rows.missingness.sample, [[1, 1], [2, 2]]);
    assert!(!format!("{numbers:?}").contains("9007199254740992"));

    let stations = review_keyed(BEFORE, AFTER, "station", LIMITS).unwrap();
    assert!(stations.cells.values.sample.contains(&[0, 0, 1])); // exact i64 cell changed
    assert!(stations.cells.values.sample.contains(&[0, 0, 4])); // -0.0 became +0.0
    assert_eq!(stations.cells.missingness.sample, [[1, 1, 3], [2, 2, 3]]);
}

#[test]
fn diagnostics_reject_invalid_keys_and_inputs_without_disclosing_values() {
    assert_eq!(
        review_keyed(BEFORE, AFTER, "private-absent", LIMITS),
        Err(KeyedRevisionError::MissingColumn {
            side: RevisionSide::Before
        })
    );
    assert_eq!(
        review_keyed(BEFORE, AFTER, "temperature", LIMITS),
        Err(KeyedRevisionError::UnsupportedKey {
            side: RevisionSide::Before,
            column: 2,
            kind: Kind::F32
        })
    );
    assert_eq!(
        review_keyed(BEFORE, SIGNED, "station", LIMITS),
        Err(KeyedRevisionError::MissingColumn {
            side: RevisionSide::After
        })
    );
    assert_eq!(
        review_keyed(SIGNED, SIGNED, "i64", LIMITS),
        Err(KeyedRevisionError::MissingKey {
            side: RevisionSide::Before,
            row: 2,
            column: 1
        })
    );
    assert_eq!(
        review_keyed(SIGNED, SIGNED, "utf8", LIMITS),
        Err(KeyedRevisionError::MissingKey {
            side: RevisionSide::Before,
            row: 2,
            column: 5
        })
    );
    let mut duplicate = AFTER.to_vec();
    let offset = duplicate
        .windows(4)
        .position(|word| word == b"S-02")
        .unwrap();
    duplicate[offset..offset + 4].copy_from_slice(b"B-12");
    let error = review_keyed(BEFORE, &duplicate, "station", LIMITS).unwrap_err();
    assert_eq!(
        error,
        KeyedRevisionError::DuplicateKey {
            side: RevisionSide::After,
            row: 4,
            first_row: 0,
            column: 0
        }
    );
    assert!(!format!("{error:?}").contains("B-12"));

    let narrowed = dense(&["sample_id"], &[0], 1, Kind::I32);
    assert_eq!(
        review_keyed(BEFORE, &narrowed, "sample_id", LIMITS),
        Err(KeyedRevisionError::IncompatibleKey {
            before: Kind::I64,
            after: Kind::I32
        })
    );
    let before = dense(&["id", "payload"], &[0, 1, 1, 2], 1, Kind::I32);
    let changed = dense(&["id", "other"], &[0, 1, 1, 2], 1, Kind::I32);
    assert_eq!(
        review_keyed(&before, &changed, "id", LIMITS),
        Err(KeyedRevisionError::SchemaMismatch)
    );
    let tail = &before[..before.len() - 4];
    assert_eq!(
        review_keyed(&before, tail, "id", LIMITS),
        Err(KeyedRevisionError::Stream {
            side: RevisionSide::After,
            error: RevisionStreamError::Invalid
        })
    );
}

#[test]
fn positions_are_bounded_without_changing_total_counts() {
    let names = ["key", "payload"];
    let words: Vec<_> = (0..12).flat_map(|key| [key, 1]).collect();
    let reverse: Vec<_> = (0..12).rev().flat_map(|key| [key, 2]).collect();
    let first = dense(&names, &words, 4, Kind::I32);
    let second = dense(&names, &reverse, 5, Kind::I32);
    let result = review_keyed(&first, &second, "key", LIMITS).unwrap();
    assert_eq!(result.rows.reordered.count, 12);
    assert_eq!(
        result.rows.reordered.sample,
        (0..8).map(|i| [i, 11 - i]).collect::<Vec<_>>()
    );
    assert_eq!(result.cells.values.count, 12);
    assert_eq!(result.cells.values.sample.len(), 8);

    let limits = RevisionLimits { rows: 11, ..LIMITS };
    assert_eq!(
        review_keyed(&first, &second, "key", limits),
        Err(KeyedRevisionError::Stream {
            side: RevisionSide::Before,
            error: RevisionStreamError::Limit
        })
    );
}
