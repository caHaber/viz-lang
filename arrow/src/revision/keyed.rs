//! Opt-in exact-key comparison. Only zero-based source positions leave the
//! comparison. Results are ordered by their original ordinal within the
//! relevant input and are independent of record-batch boundaries.
use super::{
    MAX_POSITIONS, REVIEW_LIMITS, RevisionLimits, RevisionStream, RevisionStreamError, fixed,
    same_cell,
};
use crate::{Column, Kind};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevisionSide {
    Before,
    After,
}

/// Diagnostics contain input roles and ordinals, without field names,
/// source bytes or the duplicate key value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyedRevisionError {
    Stream {
        side: RevisionSide,
        error: RevisionStreamError,
    },
    MissingColumn {
        side: RevisionSide,
    },
    UnsupportedKey {
        side: RevisionSide,
        column: usize,
        kind: Kind,
    },
    IncompatibleKey {
        before: Kind,
        after: Kind,
    },
    SchemaMismatch,
    MissingKey {
        side: RevisionSide,
        row: usize,
        column: usize,
    },
    DuplicateKey {
        side: RevisionSide,
        row: usize,
        first_row: usize,
        column: usize,
    },
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct RevisionPositions<T> {
    pub count: usize,
    pub sample: Vec<T>,
}

impl<T> RevisionPositions<T> {
    pub fn record(&mut self, position: T) {
        self.count += 1;
        if self.sample.len() < MAX_POSITIONS {
            self.sample.push(position);
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct KeyedRowChanges {
    pub before: usize,
    pub after: usize,
    /// Ordinals in the after input.
    pub added: RevisionPositions<usize>,
    /// Ordinals in the before input.
    pub removed: RevisionPositions<usize>,
    /// Matched rows whose rank among shared keys changed, sampled as
    /// `[before, after]` in before order. Insertions and removals alone do
    /// not change shared-key ranks.
    pub reordered: RevisionPositions<[usize; 2]>,
    pub values: RevisionPositions<[usize; 2]>,
    pub missingness: RevisionPositions<[usize; 2]>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct KeyedCellChanges {
    /// Coordinates `[before, after, column]` in before-row, then schema order.
    pub values: RevisionPositions<[usize; 3]>,
    pub missingness: RevisionPositions<[usize; 3]>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct KeyedRevision {
    pub bytes_equal: bool,
    /// Matched keys, cell values and nullness agree regardless of row order.
    pub keyed_equal: bool,
    /// Keyed equality with unchanged row order, independently of packing.
    pub logical_equal: bool,
    pub columns: usize,
    pub key_column: usize,
    pub rows: KeyedRowChanges,
    pub cells: KeyedCellChanges,
}

/// Compare two uncompressed IPC streams by one explicitly named key column.
/// Ordered schemas must agree, including nullability and metadata. Key identity
/// uses exact signed I32/I64 or UTF-8 values. Nulls and duplicate keys reject
/// the review, including in rows absent from the other input.
///
/// The caller can request smaller limits. Each side is capped at 1 MiB of IPC,
/// 32 KiB of metadata, 64 columns, 20,000 rows and 128 batches. Indexes own
/// row locations, not values. Only eight positions per change are reported.
/// The caller binds these bytes to any external snapshot fingerprints.
pub fn review_keyed(
    before: &[u8],
    after: &[u8],
    key: &str,
    limits: RevisionLimits,
) -> Result<KeyedRevision, KeyedRevisionError> {
    let limits = RevisionLimits {
        input_bytes: limits.input_bytes.min(REVIEW_LIMITS.input_bytes),
        metadata_bytes: limits.metadata_bytes.min(REVIEW_LIMITS.metadata_bytes),
        columns: limits.columns.min(REVIEW_LIMITS.columns),
        rows: limits.rows.min(REVIEW_LIMITS.rows),
        batches: limits.batches.min(REVIEW_LIMITS.batches),
    };
    let left = RevisionStream::new(before, limits).map_err(stream_error(RevisionSide::Before))?;
    let right = RevisionStream::new(after, limits).map_err(stream_error(RevisionSide::After))?;
    let (key_column, left_kind) = key_field(&left, key, RevisionSide::Before)?;
    let (right_column, right_kind) = key_field(&right, key, RevisionSide::After)?;
    if left_kind != right_kind {
        return Err(KeyedRevisionError::IncompatibleKey {
            before: left_kind,
            after: right_kind,
        });
    }
    if !left.same_schema(&right) {
        return Err(KeyedRevisionError::SchemaMismatch);
    }
    let columns = left.columns();
    let left = IndexedRows::read(left, key_column, RevisionSide::Before)?;
    let right = IndexedRows::read(right, right_column, RevisionSide::After)?;
    let (rows, cells) = compare(&left, &right);
    let keyed_equal = rows.added.count == 0
        && rows.removed.count == 0
        && rows.values.count == 0
        && rows.missingness.count == 0;
    Ok(KeyedRevision {
        bytes_equal: before == after,
        keyed_equal,
        logical_equal: keyed_equal && rows.reordered.count == 0,
        columns,
        key_column,
        rows,
        cells,
    })
}

fn stream_error(side: RevisionSide) -> impl Fn(RevisionStreamError) -> KeyedRevisionError {
    move |error| KeyedRevisionError::Stream { side, error }
}

fn key_field(
    stream: &RevisionStream<'_>,
    key: &str,
    side: RevisionSide,
) -> Result<(usize, Kind), KeyedRevisionError> {
    let (column, (_, kind, _)) = stream
        .fields
        .iter()
        .enumerate()
        .find(|(_, (name, _, _))| name == key)
        .ok_or(KeyedRevisionError::MissingColumn { side })?;
    if !matches!(kind, Kind::I32 | Kind::I64 | Kind::Utf8) {
        return Err(KeyedRevisionError::UnsupportedKey {
            side,
            column,
            kind: *kind,
        });
    }
    Ok((column, *kind))
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
enum Key<'a> {
    Integer(i64),
    Text(&'a str),
}

impl<'a> Key<'a> {
    fn read(column: &Column<'a>, row: usize) -> Option<Self> {
        if !column.is_valid(row) {
            return None;
        }
        match column.kind {
            Kind::I32 => Some(Self::Integer(i64::from(i32::from_le_bytes(
                fixed(column, row, 4).try_into().ok()?,
            )))),
            Kind::I64 => Some(Self::Integer(i64::from_le_bytes(
                fixed(column, row, 8).try_into().ok()?,
            ))),
            Kind::Utf8 => column.text(row).map(Self::Text),
            _ => None,
        }
    }
}

struct Row<'a> {
    batch: usize,
    slot: usize,
    key: Key<'a>,
}

#[derive(Default)]
struct IndexedRows<'a> {
    batches: Vec<Vec<Column<'a>>>,
    rows: Vec<Row<'a>>,
    by_key: HashMap<Key<'a>, usize>,
}

impl<'a> IndexedRows<'a> {
    fn read(
        mut stream: RevisionStream<'a>,
        column: usize,
        side: RevisionSide,
    ) -> Result<Self, KeyedRevisionError> {
        let mut indexed = Self::default();
        while let Some(batch) = stream.next_batch().map_err(stream_error(side))? {
            if batch.rows == 0 {
                continue;
            }
            for slot in 0..batch.rows {
                let row = indexed.rows.len();
                let key = Key::read(&batch.columns[column], slot)
                    .ok_or(KeyedRevisionError::MissingKey { side, row, column })?;
                if let Some(first_row) = indexed.by_key.insert(key, row) {
                    return Err(KeyedRevisionError::DuplicateKey {
                        side,
                        row,
                        first_row,
                        column,
                    });
                }
                indexed.rows.push(Row {
                    batch: indexed.batches.len(),
                    slot,
                    key,
                });
            }
            // The stream already checked the schema. Retain only the borrowed
            // value/offset/validity buffers, avoiding per-batch metadata copies.
            indexed.batches.push(
                batch
                    .columns
                    .into_iter()
                    .map(|column| Column {
                        name: String::new(),
                        metadata: Default::default(),
                        ..column
                    })
                    .collect(),
            );
        }
        Ok(indexed)
    }
}

fn compare<'a>(
    left: &IndexedRows<'a>,
    right: &IndexedRows<'a>,
) -> (KeyedRowChanges, KeyedCellChanges) {
    let mut rows = KeyedRowChanges {
        before: left.rows.len(),
        after: right.rows.len(),
        ..Default::default()
    };
    let mut cells = KeyedCellChanges::default();
    let mut rank = 0;
    let after_ranks: Vec<_> = right
        .rows
        .iter()
        .enumerate()
        .map(|(after, row)| {
            if left.by_key.contains_key(&row.key) {
                let current = rank;
                rank += 1;
                Some(current)
            } else {
                rows.added.record(after);
                None
            }
        })
        .collect();
    let mut before_rank = 0;
    for (before, row) in left.rows.iter().enumerate() {
        let Some(&after) = right.by_key.get(&row.key) else {
            rows.removed.record(before);
            continue;
        };
        if after_ranks[after] != Some(before_rank) {
            rows.reordered.record([before, after]);
        }
        before_rank += 1;
        let other = &right.rows[after];
        let columns = left.batches[row.batch]
            .iter()
            .zip(&right.batches[other.batch]);
        let mut values = false;
        let mut missingness = false;
        for (column, (a, b)) in columns.enumerate() {
            match (a.is_valid(row.slot), b.is_valid(other.slot)) {
                (true, true) if !same_cell(a, row.slot, b, other.slot) => {
                    values = true;
                    cells.values.record([before, after, column]);
                }
                (false, true) | (true, false) => {
                    missingness = true;
                    cells.missingness.record([before, after, column]);
                }
                _ => {}
            }
        }
        if values {
            rows.values.record([before, after]);
        }
        if missingness {
            rows.missingness.record([before, after]);
        }
    }
    (rows, cells)
}
