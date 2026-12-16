//! Local bounded comparison of caller-pinned Arrow IPC streams.
//! Identities are lowercase SHA-256 of the exact original bytes, including
//! message framing, padding and record batch packing. Logical equality
//! compares ordered schema and positional cells independently of that packing.
//! Schema and field custom metadata participate, with order-independent keys.
//! Message-level metadata belongs to the exact byte identity.
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use sha2::{Digest, Sha256};
use viz_lang_arrow::{
    Batch, Column, KeyedRevisionError, Kind, RevisionLimits, RevisionPositions, RevisionSide,
    RevisionStream, RevisionStreamError, review_keyed,
};
use viz_lang_compiler::{Diagnostic, VizResult};

pub const MAX_IPC_BYTES: usize = 1_048_576;
pub const MAX_ROWS: usize = 20_000;
pub const MAX_COLUMNS: usize = 64;
pub const MAX_BATCHES: usize = 128;
pub const MAX_METADATA_BYTES: usize = 32 * 1024;
pub const MAX_POSITIONS: usize = 8;

const LIMITS: RevisionLimits = RevisionLimits {
    input_bytes: MAX_IPC_BYTES,
    metadata_bytes: MAX_METADATA_BYTES,
    columns: MAX_COLUMNS,
    rows: MAX_ROWS,
    batches: MAX_BATCHES,
};

const BUDGET: &str = "Arrow input exceeds the bounded revision review limits.";
const SCHEMA: &str = "Arrow inputs have different ordered logical schemas.";

#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum ArrowRevisionReview {
    Compared {
        bytes_equal: bool,
        logical_equal: bool,
        columns: usize,
        rows: ArrowRowChanges,
        cells: ArrowCellChanges,
    },
    /// Exact-key comparison. Ordinal pairs refer to the before and after rows.
    Keyed {
        bytes_equal: bool,
        keyed_equal: bool,
        logical_equal: bool,
        columns: usize,
        key_column: usize,
        rows: KeyedRows,
        cells: KeyedCells,
    },
    Unavailable {
        unavailable: &'static str,
    },
}

#[derive(Debug, Default, Serialize)]
pub struct Positions<T> {
    pub count: usize,
    pub sample: Vec<T>,
}

impl<T> From<RevisionPositions<T>> for Positions<T> {
    fn from(positions: RevisionPositions<T>) -> Self {
        Self {
            count: positions.count,
            sample: positions.sample,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct KeyedRows {
    pub before: usize,
    pub after: usize,
    pub added: Positions<usize>,
    pub removed: Positions<usize>,
    pub reordered: Positions<[usize; 2]>,
    pub values: Positions<[usize; 2]>,
    pub missingness: Positions<[usize; 2]>,
}

#[derive(Debug, Serialize)]
pub struct KeyedCells {
    pub values: Positions<[usize; 3]>,
    pub missingness: Positions<[usize; 3]>,
}

impl<T> Positions<T> {
    fn record(&mut self, position: T) {
        self.count += 1;
        if self.sample.len() < MAX_POSITIONS {
            self.sample.push(position);
        }
    }
}

#[derive(Debug, Default, Serialize)]
pub struct ArrowRowChanges {
    pub before: usize,
    pub after: usize,
    /// Rows with at least one changed non-null value.
    pub values: Positions<usize>,
    /// Rows with at least one cell that changed validity.
    pub missingness: Positions<usize>,
    pub added: Positions<usize>,
    pub removed: Positions<usize>,
}

#[derive(Debug, Default, Serialize)]
pub struct ArrowCellChanges {
    /// Sample coordinates are zero-based `[row, column]`.
    pub values: Positions<[usize; 2]>,
    pub missingness: Positions<[usize; 2]>,
}

/// Hash exact original IPC bytes, in the same format as stream IPC receipts.
pub fn arrow_ipc_id(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Review aligned input rows, without inferring joins after row insertion.
/// A row can count in both change categories if different cells differ.
/// IEEE values compare by bits, so signed zeros and NaN payloads stay distinct.
/// Bytes under null cells and padding do not affect logical equality.
/// Reports contain counts, ordinal samples and equality flags only.
pub fn review_arrow(
    before: &[u8],
    before_id: &str,
    after: &[u8],
    after_id: &str,
) -> VizResult<ArrowRevisionReview> {
    if before.len().max(after.len()) > MAX_IPC_BYTES {
        return Ok(ArrowRevisionReview::Unavailable {
            unavailable: BUDGET,
        });
    }
    verify_pins(before, before_id, after, after_id)?;
    match compare(before, after) {
        Ok(review) => Ok(review),
        Err(RevisionStreamError::Limit) => Ok(ArrowRevisionReview::Unavailable {
            unavailable: BUDGET,
        }),
        Err(RevisionStreamError::Invalid) => Err(Diagnostic::new(
            "E_ARROW_REVISION",
            "Expected valid uncompressed Arrow IPC streams in the supported scalar subset.",
        )),
    }
}

/// Review two exact IPC snapshots by an explicitly chosen integer or text key.
/// Reordering is measured by relative rank among shared keys. The report only
/// exposes ordinals, counts and equality flags. Both byte identities are checked.
pub fn review_arrow_keyed(
    before: &[u8],
    before_id: &str,
    after: &[u8],
    after_id: &str,
    key: &str,
) -> VizResult<ArrowRevisionReview> {
    validate_review_key(key)?;
    if before.len().max(after.len()) > MAX_IPC_BYTES {
        return Ok(ArrowRevisionReview::Unavailable {
            unavailable: BUDGET,
        });
    }
    verify_pins(before, before_id, after, after_id)?;
    let review = match review_keyed(before, after, key, LIMITS) {
        Ok(review) => review,
        Err(KeyedRevisionError::Stream {
            error: RevisionStreamError::Limit,
            ..
        }) => {
            return Ok(ArrowRevisionReview::Unavailable {
                unavailable: BUDGET,
            });
        }
        Err(error) => return Err(keyed_error(error)),
    };
    Ok(ArrowRevisionReview::Keyed {
        bytes_equal: review.bytes_equal,
        keyed_equal: review.keyed_equal,
        logical_equal: review.logical_equal,
        columns: review.columns,
        key_column: review.key_column,
        rows: KeyedRows {
            before: review.rows.before,
            after: review.rows.after,
            added: review.rows.added.into(),
            removed: review.rows.removed.into(),
            reordered: review.rows.reordered.into(),
            values: review.rows.values.into(),
            missingness: review.rows.missingness.into(),
        },
        cells: KeyedCells {
            values: review.cells.values.into(),
            missingness: review.cells.missingness.into(),
        },
    })
}

fn keyed_error(error: KeyedRevisionError) -> Diagnostic {
    let side_name = |side| match side {
        RevisionSide::Before => "Before",
        RevisionSide::After => "After",
    };
    let message = match error {
        KeyedRevisionError::Stream { side, .. } => {
            format!(
                "{} input must be an uncompressed Arrow IPC stream in the supported scalar subset.",
                side_name(side)
            )
        }
        KeyedRevisionError::MissingColumn { side } => {
            format!("{} input lacks the requested key column.", side_name(side))
        }
        KeyedRevisionError::UnsupportedKey { side, column, .. } => {
            format!(
                "{} input column {column} must have a signed integer or UTF-8 key type.",
                side_name(side)
            )
        }
        KeyedRevisionError::IncompatibleKey { .. } => {
            "Arrow key columns have different logical types.".into()
        }
        KeyedRevisionError::SchemaMismatch => SCHEMA.into(),
        KeyedRevisionError::MissingKey { side, row, column } => {
            format!(
                "{} input has a null key at row {row}, column {column}.",
                side_name(side)
            )
        }
        KeyedRevisionError::DuplicateKey {
            side,
            row,
            first_row,
            column,
        } => {
            format!(
                "{} input has a duplicate key at row {row}, column {column}, first seen at row {first_row}.",
                side_name(side)
            )
        }
    };
    Diagnostic::new("E_ARROW_REVISION", message)
}

fn verify_pins(before: &[u8], before_id: &str, after: &[u8], after_id: &str) -> VizResult<()> {
    if !valid_id(before_id)
        || !valid_id(after_id)
        || arrow_ipc_id(before) != before_id
        || arrow_ipc_id(after) != after_id
    {
        return Err(Diagnostic::new(
            "E_ARROW_REVISION",
            "Arrow bytes differ from their pinned SHA-256 identity",
        ));
    }
    Ok(())
}

fn validate_review_key(key: &str) -> VizResult<()> {
    if key.is_empty() || key.len() > MAX_METADATA_BYTES {
        return Err(Diagnostic::new(
            "E_ARROW_REVISION",
            "Arrow review requires a nonempty key within the metadata size limit.",
        ));
    }
    Ok(())
}

/// Use with a serde default on the request field. A present JSON value must
/// be a string, so explicit null cannot silently switch to positional review.
pub fn deserialize_review_key<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer)
        .map(Some)
        .map_err(|_| D::Error::custom("Arrow review key must be a string"))
}

/// Base64 transport used by the native and Wasm JSON request interfaces.
/// Only the original IPC bytes are hashed, never the encoded wrapper.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArrowSnapshotInput {
    ipc: String,
    data_id: String,
}

/// Keep serde shape errors from echoing arbitrary snapshot fields or values.
pub fn deserialize_arrow_snapshot<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<ArrowSnapshotInput, D::Error> {
    ArrowSnapshotInput::deserialize(deserializer)
        .map_err(|_| D::Error::custom("Expected an Arrow snapshot with ipc and data_id strings"))
}

pub fn review_arrow_snapshots(
    before: &ArrowSnapshotInput,
    after: &ArrowSnapshotInput,
) -> VizResult<ArrowRevisionReview> {
    review_arrow_snapshots_with_key(before, after, None)
}

/// Same pinned snapshot transport for positional and exact-key review.
pub fn review_arrow_snapshots_with_key(
    before: &ArrowSnapshotInput,
    after: &ArrowSnapshotInput,
    key: Option<&str>,
) -> VizResult<ArrowRevisionReview> {
    if let Some(key) = key {
        validate_review_key(key)?;
    }
    const MAX_BASE64_BYTES: usize = MAX_IPC_BYTES.div_ceil(3) * 4;
    if before.ipc.len().max(after.ipc.len()) > MAX_BASE64_BYTES {
        return Ok(ArrowRevisionReview::Unavailable {
            unavailable: BUDGET,
        });
    }
    let decode = |input: &ArrowSnapshotInput| {
        STANDARD.decode(&input.ipc).map_err(|_| {
            Diagnostic::new(
                "E_ARROW_REVISION",
                "Expected standard base64 Arrow IPC snapshot bytes.",
            )
        })
    };
    let left = decode(before)?;
    let right = decode(after)?;
    match key {
        Some(key) => review_arrow_keyed(&left, &before.data_id, &right, &after.data_id, key),
        None => review_arrow(&left, &before.data_id, &right, &after.data_id),
    }
}

fn valid_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn next_nonempty<'a>(
    stream: &mut RevisionStream<'a>,
) -> Result<Option<Batch<'a>>, RevisionStreamError> {
    while let Some(batch) = stream.next_batch()? {
        if batch.rows != 0 {
            return Ok(Some(batch));
        }
    }
    Ok(None)
}

fn compare(before: &[u8], after: &[u8]) -> Result<ArrowRevisionReview, RevisionStreamError> {
    let mut left = RevisionStream::new(before, LIMITS)?;
    let mut right = RevisionStream::new(after, LIMITS)?;
    if !left.same_schema(&right) {
        while left.next_batch()?.is_some() {}
        while right.next_batch()?.is_some() {}
        return Ok(ArrowRevisionReview::Unavailable {
            unavailable: SCHEMA,
        });
    }
    let mut rows = ArrowRowChanges::default();
    let mut cells = ArrowCellChanges::default();
    let mut a = next_nonempty(&mut left)?;
    let mut b = next_nonempty(&mut right)?;
    let (mut i, mut j, mut row) = (0, 0, 0);
    while let (Some(x), Some(y)) = (&a, &b) {
        let shared = (x.rows - i).min(y.rows - j);
        for offset in 0..shared {
            let mut value_change = false;
            let mut missing_change = false;
            for (column, (u, v)) in x.columns.iter().zip(&y.columns).enumerate() {
                let p = i + offset;
                let q = j + offset;
                match (u.is_valid(p), v.is_valid(q)) {
                    (true, true) if !same_value(u, p, v, q) => {
                        cells.values.record([row, column]);
                        value_change = true;
                    }
                    (true, false) | (false, true) => {
                        cells.missingness.record([row, column]);
                        missing_change = true;
                    }
                    _ => {}
                }
            }
            if value_change {
                rows.values.record(row);
            }
            if missing_change {
                rows.missingness.record(row);
            }
            row += 1;
        }
        i += shared;
        j += shared;
        if i == x.rows {
            a = next_nonempty(&mut left)?;
            i = 0;
        }
        if j == y.rows {
            b = next_nonempty(&mut right)?;
            j = 0;
        }
    }
    // The current partially consumed batches are already included in the
    // cursor counts. Validate the remainder before publishing any changes.
    while left.next_batch()?.is_some() {}
    while right.next_batch()?.is_some() {}
    rows.before = left.rows();
    rows.after = right.rows();
    let shared = rows.before.min(rows.after);
    for ordinal in shared..rows.before {
        rows.removed.record(ordinal);
    }
    for ordinal in shared..rows.after {
        rows.added.record(ordinal);
    }
    Ok(ArrowRevisionReview::Compared {
        bytes_equal: before == after,
        logical_equal: rows.before == rows.after
            && rows.values.count == 0
            && rows.missingness.count == 0,
        columns: left.columns(),
        rows,
        cells,
    })
}

fn same_value(left: &Column<'_>, a: usize, right: &Column<'_>, b: usize) -> bool {
    match left.kind {
        Kind::I32 | Kind::F32 => fixed_bytes(left, a, 4) == fixed_bytes(right, b, 4),
        Kind::I64 | Kind::F64 => fixed_bytes(left, a, 8) == fixed_bytes(right, b, 8),
        Kind::Bool => (left.values[a / 8] >> (a % 8)) & 1 == (right.values[b / 8] >> (b % 8)) & 1,
        Kind::Utf8 => left.text(a) == right.text(b),
    }
}

fn fixed_bytes<'a>(column: &Column<'a>, index: usize, width: usize) -> Option<&'a [u8]> {
    column.values.get(index * width..(index + 1) * width)
}
