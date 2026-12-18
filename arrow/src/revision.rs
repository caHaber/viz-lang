//! Bounded, borrowed IPC input for comparing independent batch boundaries.
use super::{Batch, Column, Fields, Kind, Metadata, decode_batch, parse_schema, u32at};
use arrow_format::ipc::{
    KeyValueRef, MessageHeaderRef, MessageRef,
    planus::{Error as FlatError, ReadAsRoot, Vector},
};

mod keyed;
pub use keyed::{
    KeyedCellChanges, KeyedRevision, KeyedRevisionError, KeyedRowChanges, RevisionPositions,
    RevisionSide, review_keyed,
};

#[derive(Clone, Copy)]
pub struct RevisionLimits {
    pub input_bytes: usize,
    pub metadata_bytes: usize,
    pub columns: usize,
    pub rows: usize,
    pub batches: usize,
}

/// The largest bounds either revision review accepts for each input.
/// Callers may request smaller limits.
pub const REVIEW_LIMITS: RevisionLimits = RevisionLimits {
    input_bytes: 1_048_576,
    metadata_bytes: 32 * 1024,
    columns: 64,
    rows: 20_000,
    batches: 128,
};

/// Each reported change category samples at most this many positions.
pub const MAX_POSITIONS: usize = 8;

/// Compare two valid cells of columns with the same kind. IEEE values compare
/// by bits, so signed zeros and NaN payloads stay distinct.
pub fn same_cell(a: &Column<'_>, i: usize, b: &Column<'_>, j: usize) -> bool {
    match a.kind {
        Kind::I32 | Kind::F32 => fixed(a, i, 4) == fixed(b, j, 4),
        Kind::I64 | Kind::F64 => fixed(a, i, 8) == fixed(b, j, 8),
        Kind::Bool => (a.values[i / 8] >> (i % 8)) & 1 == (b.values[j / 8] >> (j % 8)) & 1,
        Kind::Utf8 => a.text(i) == b.text(j),
    }
}

fn fixed<'a>(column: &Column<'a>, row: usize, width: usize) -> &'a [u8] {
    &column.values[row * width..(row + 1) * width]
}

/// Redacted by construction. Decode errors may contain column names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevisionStreamError {
    Invalid,
    Limit,
}

use RevisionStreamError::{Invalid, Limit};

pub struct RevisionStream<'a> {
    remaining: &'a [u8],
    fields: Fields,
    metadata: Metadata,
    nullable: Vec<bool>,
    limits: RevisionLimits,
    rows: usize,
    batches: usize,
    ended: bool,
}

impl<'a> RevisionStream<'a> {
    pub fn new(bytes: &'a [u8], limits: RevisionLimits) -> Result<Self, RevisionStreamError> {
        if bytes.len() > limits.input_bytes {
            return Err(Limit);
        }
        let mut remaining = bytes;
        if bytes.starts_with(b"ARROW1") {
            return Err(Invalid);
        }
        let Some((message, body)) = record(&mut remaining, limits.metadata_bytes)? else {
            return Err(Invalid);
        };
        let Some(MessageHeaderRef::Schema(schema)) = message.header().map_err(|_| Invalid)? else {
            return Err(Invalid);
        };
        if !body.is_empty() {
            return Err(Invalid);
        }
        let schema_fields = schema.fields().map_err(|_| Invalid)?.ok_or(Invalid)?;
        if schema_fields.len() > limits.columns {
            return Err(Limit);
        }
        // FlatBuffer fields can alias the same string or metadata vector.
        // Bound decoded metadata independently of the framed byte length.
        let mut budget = limits.metadata_bytes;
        charge_metadata(&mut budget, schema.custom_metadata().map_err(|_| Invalid)?)?;
        for field in schema_fields.iter() {
            let field = field.map_err(|_| Invalid)?;
            let name = field.name().map_err(|_| Invalid)?.ok_or(Invalid)?;
            budget = budget
                .checked_sub(name.len().saturating_add(16))
                .ok_or(Limit)?;
            charge_metadata(&mut budget, field.custom_metadata().map_err(|_| Invalid)?)?;
        }
        let (fields, metadata) = parse_schema(schema).map_err(|_| Invalid)?;
        let nullable = schema_fields
            .iter()
            .map(|field| {
                field
                    .and_then(|field| field.nullable())
                    .map_err(|_| Invalid)
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            remaining,
            fields,
            metadata,
            nullable,
            limits,
            rows: 0,
            batches: 0,
            ended: false,
        })
    }

    /// Fields are ordered. Metadata order in the IPC vectors is immaterial.
    pub fn same_schema(&self, other: &Self) -> bool {
        self.fields == other.fields
            && self.metadata == other.metadata
            && self.nullable == other.nullable
    }

    pub fn columns(&self) -> usize {
        self.fields.len()
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    /// A batch borrows the original stream, allowing independently chunked
    /// streams to be compared with only one active batch per input.
    pub fn next_batch(&mut self) -> Result<Option<Batch<'a>>, RevisionStreamError> {
        if self.ended {
            return Ok(None);
        }
        let mut remaining = self.remaining;
        let Some((message, body)) = record(&mut remaining, self.limits.metadata_bytes)? else {
            self.ended = true;
            return Ok(None);
        };
        let Some(MessageHeaderRef::RecordBatch(batch)) = message.header().map_err(|_| Invalid)?
        else {
            return Err(Invalid);
        };
        let length = batch.length().map_err(|_| Invalid)?;
        if length < 0 {
            return Err(Invalid);
        }
        let rows = usize::try_from(length).map_err(|_| Limit)?;
        let next_rows = self.rows.checked_add(rows).ok_or(Limit)?;
        if next_rows > self.limits.rows || self.batches >= self.limits.batches {
            return Err(Limit);
        }
        let checked =
            decode_batch(batch, body, &self.fields, &self.metadata).map_err(|_| Invalid)?;
        let nodes = batch.nodes().map_err(|_| Invalid)?.ok_or(Invalid)?;
        for (node, &nullable) in nodes.iter().zip(&self.nullable) {
            if !nullable && node.null_count() != 0 {
                return Err(Invalid);
            }
        }
        self.remaining = remaining;
        self.rows = next_rows;
        self.batches += 1;
        Ok(Some(checked))
    }
}

fn charge_metadata<'a>(
    budget: &mut usize,
    metadata: Option<Vector<'a, Result<KeyValueRef<'a>, FlatError>>>,
) -> Result<(), RevisionStreamError> {
    if let Some(metadata) = metadata {
        for pair in metadata.iter() {
            let pair = pair.map_err(|_| Invalid)?;
            let key = pair.key().map_err(|_| Invalid)?.ok_or(Invalid)?;
            let value = pair.value().map_err(|_| Invalid)?.unwrap_or("");
            let bytes = key.len().saturating_add(value.len()).saturating_add(16);
            *budget = budget.checked_sub(bytes).ok_or(Limit)?;
        }
    }
    Ok(())
}

fn take<'a>(remaining: &mut &'a [u8], len: usize) -> Result<&'a [u8], RevisionStreamError> {
    let (part, rest) = (*remaining).split_at_checked(len).ok_or(Invalid)?;
    *remaining = rest;
    Ok(part)
}

fn record<'a>(
    remaining: &mut &'a [u8],
    metadata_limit: usize,
) -> Result<Option<(MessageRef<'a>, &'a [u8])>, RevisionStreamError> {
    let mut len = u32at(take(remaining, 4)?, 0).map_err(|_| Invalid)?;
    if len == u32::MAX {
        len = u32at(take(remaining, 4)?, 0).map_err(|_| Invalid)?;
    }
    if len == 0 {
        return if remaining.is_empty() {
            Ok(None)
        } else {
            Err(Invalid)
        };
    }
    let len = usize::try_from(len).map_err(|_| Limit)?;
    if len > metadata_limit {
        return Err(Limit);
    }
    let metadata = take(remaining, len)?;
    let message = MessageRef::read_as_root(metadata).map_err(|_| Invalid)?;
    let len = usize::try_from(message.body_length().map_err(|_| Invalid)?).map_err(|_| Invalid)?;
    let body = take(remaining, len)?;
    Ok(Some((message, body)))
}
