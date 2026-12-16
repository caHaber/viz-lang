#![forbid(unsafe_code)]

use arrow_format::ipc::planus::ReadAsRoot;
use arrow_format::ipc::{MessageHeaderRef, TypeRef};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    I32,
    I64,
    F32,
    F64,
    Bool,
    Utf8,
}

#[derive(Debug)]
pub struct Column<'a> {
    pub name: String,
    pub kind: Kind,
    pub validity: &'a [u8],
    pub values: &'a [u8],
    pub offsets: &'a [u8],
    pub metadata: std::collections::BTreeMap<String, String>,
}

impl Column<'_> {
    pub fn is_valid(&self, index: usize) -> bool {
        if self.validity.is_empty() {
            return true;
        }
        let byte = match self.validity.get(index / 8) {
            Some(b) => b,
            None => return false,
        };
        byte & (1 << (index % 8)) != 0
    }
    pub fn text(&self, index: usize) -> Option<&str> {
        if self.kind != Kind::Utf8 || !self.is_valid(index) {
            return None;
        }
        let lo = read_i32(self.offsets, index.checked_mul(4)?)?;
        let hi = read_i32(self.offsets, index.checked_add(1)?.checked_mul(4)?)?;
        if lo < 0 || hi < lo {
            return None;
        }
        std::str::from_utf8(
            self.values
                .get(usize::try_from(lo).ok()?..usize::try_from(hi).ok()?)?,
        )
        .ok()
    }
}

#[derive(Debug)]
pub struct Batch<'a> {
    pub rows: usize,
    pub columns: Vec<Column<'a>>,
    pub metadata: std::collections::BTreeMap<String, String>,
}

fn read_i32(b: &[u8], p: usize) -> Option<i32> {
    Some(i32::from_le_bytes(
        b.get(p..p.checked_add(4)?)?.try_into().ok()?,
    ))
}
fn u32at(b: &[u8], p: usize) -> Result<u32, String> {
    Ok(u32::from_le_bytes(
        b.get(p..p.checked_add(4).ok_or("length overflow")?)
            .ok_or("truncated stream framing")?
            .try_into()
            .unwrap(),
    ))
}
type Record<'a> = (&'a [u8], &'a [u8]);
type Records<'a> = Vec<Record<'a>>;
type Metadata = std::collections::BTreeMap<String, String>;

fn stream_records(bytes: &[u8]) -> Result<Records<'_>, String> {
    let mut pos = 0usize;
    let mut out = Vec::new();
    let mut ended = false;
    while pos < bytes.len() {
        let first = u32at(bytes, pos)?;
        pos += 4;
        let ml = if first == u32::MAX {
            let n = u32at(bytes, pos)? as usize;
            pos += 4;
            n
        } else {
            first as usize
        };
        if ml == 0 {
            if pos != bytes.len() {
                return Err("trailing bytes after end marker".into());
            }
            ended = true;
            break;
        }
        let me = pos.checked_add(ml).ok_or("metadata length overflow")?;
        let meta = bytes.get(pos..me).ok_or("truncated message metadata")?;
        pos = me;
        let m = arrow_format::ipc::MessageRef::read_as_root(meta).map_err(err)?;
        let bl = usize::try_from(m.body_length().map_err(err)?)
            .map_err(|_| "negative message body length")?;
        let be = pos.checked_add(bl).ok_or("body length overflow")?;
        let body = bytes.get(pos..be).ok_or("truncated message body")?;
        pos = be;
        out.push((meta, body));
    }
    if !ended {
        return Err("stream is missing its end marker".into());
    }
    Ok(out)
}

fn file_records(bytes: &[u8]) -> Result<(Records<'_>, Option<Fields>, Metadata), String> {
    if bytes.len() < 18 || !bytes.starts_with(b"ARROW1") || !bytes.ends_with(b"ARROW1") {
        return Err("invalid Arrow IPC file magic".into());
    }
    let footer_len = usize::try_from(u32at(bytes, bytes.len() - 10)?).map_err(err)?;
    let footer_end = bytes.len() - 10;
    let footer_start = footer_end
        .checked_sub(footer_len)
        .ok_or("invalid Arrow footer length")?;
    let footer = arrow_format::ipc::FooterRef::read_as_root(
        bytes
            .get(footer_start..footer_end)
            .ok_or("truncated Arrow footer")?,
    )
    .map_err(err)?;
    let s = footer
        .schema()
        .map_err(err)?
        .ok_or("Arrow file footer has no schema")?;
    let (fields, metadata) = parse_schema(s)?;
    if footer
        .dictionaries()
        .map_err(err)?
        .is_some_and(|v| !v.is_empty())
    {
        return Err("dictionary batches are unsupported".into());
    }
    let mut records = Vec::new();
    if let Some(blocks) = footer.record_batches().map_err(err)? {
        for block in blocks.iter() {
            let b = block;
            let offset =
                usize::try_from(b.offset()).map_err(|_| "negative record batch block offset")?;
            let ml = usize::try_from(b.meta_data_length())
                .map_err(|_| "negative record batch metadata length")?;
            let bl = usize::try_from(b.body_length())
                .map_err(|_| "negative record batch body length")?;
            if offset < 6 || offset >= footer_start {
                return Err("record batch block offset is outside the file data section".into());
            }
            let prefix = u32at(bytes, offset)?;
            let (meta_start, declared) = if prefix == u32::MAX {
                (
                    offset.checked_add(8).ok_or("offset overflow")?,
                    u32at(bytes, offset.checked_add(4).ok_or("offset overflow")?)? as usize,
                )
            } else {
                (
                    offset.checked_add(4).ok_or("offset overflow")?,
                    prefix as usize,
                )
            };
            if declared
                .checked_add(meta_start - offset)
                .ok_or("metadata length overflow")?
                != ml
            {
                return Err("Arrow file block metadata length mismatch".into());
            }
            let meta_end = meta_start
                .checked_add(declared)
                .ok_or("metadata length overflow")?;
            let meta = bytes
                .get(meta_start..meta_end)
                .ok_or("truncated record batch metadata")?;
            let body_start = offset.checked_add(ml).ok_or("body offset overflow")?;
            let body_end = body_start.checked_add(bl).ok_or("body length overflow")?;
            if body_end > footer_start {
                return Err("record batch body overlaps the file footer".into());
            }
            let body = bytes
                .get(body_start..body_end)
                .ok_or("truncated record batch body")?;
            records.push((meta, body));
        }
    }
    Ok((records, Some(fields), metadata))
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn read_metadata<'a>(
    items: Option<
        arrow_format::ipc::planus::Vector<
            'a,
            Result<arrow_format::ipc::KeyValueRef<'a>, arrow_format::ipc::planus::Error>,
        >,
    >,
) -> Result<std::collections::BTreeMap<String, String>, String> {
    let mut out = std::collections::BTreeMap::new();
    if let Some(items) = items {
        for item in items.iter() {
            let kv = item.map_err(err)?;
            let key = kv
                .key()
                .map_err(err)?
                .ok_or("metadata entry missing key")?
                .to_owned();
            let val = kv.value().map_err(err)?.unwrap_or("").to_owned();
            if out.insert(key.clone(), val).is_some() {
                return Err(format!("duplicate metadata key: {key}"));
            }
        }
    }
    Ok(out)
}

type Fields = Vec<(String, Kind, std::collections::BTreeMap<String, String>)>;

fn parse_schema(
    s: arrow_format::ipc::SchemaRef<'_>,
) -> Result<(Fields, std::collections::BTreeMap<String, String>), String> {
    if s.endianness().map_err(err)? != arrow_format::ipc::Endianness::Little {
        return Err("big-endian schemas are unsupported".into());
    }
    let schema_metadata = read_metadata(s.custom_metadata().map_err(err)?)?;
    let mut cols = Vec::new();
    let mut names = HashSet::new();
    for fr in s
        .fields()
        .map_err(err)?
        .ok_or("schema has no fields")?
        .iter()
    {
        let f = fr.map_err(err)?;
        let name = f
            .name()
            .map_err(err)?
            .ok_or("field is missing name")?
            .to_owned();
        if !names.insert(name.clone()) {
            return Err(format!("duplicate column name: {name}"));
        }
        if f.dictionary().map_err(err)?.is_some() {
            return Err(format!("dictionary column {name} is unsupported"));
        }
        if f.children().map_err(err)?.is_some_and(|v| !v.is_empty()) {
            return Err(format!("nested column {name} is unsupported"));
        }
        let kind = match f.type_().map_err(err)?.ok_or("field has no type")? {
            TypeRef::Int(t) => match (t.bit_width().map_err(err)?, t.is_signed().map_err(err)?) {
                (32, true) => Kind::I32,
                (64, true) => Kind::I64,
                _ => return Err(format!("unsupported integer type in {name}")),
            },
            TypeRef::FloatingPoint(t) => match t.precision().map_err(err)? {
                arrow_format::ipc::Precision::Single => Kind::F32,
                arrow_format::ipc::Precision::Double => Kind::F64,
                _ => return Err(format!("unsupported float type in {name}")),
            },
            TypeRef::Bool(_) => Kind::Bool,
            TypeRef::Utf8(_) => Kind::Utf8,
            _ => return Err(format!("unsupported Arrow type in {name}")),
        };
        let metadata = read_metadata(f.custom_metadata().map_err(err)?)?;
        cols.push((name, kind, metadata));
    }
    Ok((cols, schema_metadata))
}

pub fn decode(bytes: &[u8]) -> Result<Vec<Batch<'_>>, String> {
    let is_file = bytes.starts_with(b"ARROW1");
    let (records, initial_schema, initial_metadata) = if is_file {
        file_records(bytes)?
    } else {
        (
            stream_records(bytes)?,
            None,
            std::collections::BTreeMap::new(),
        )
    };
    let mut schema = initial_schema;
    let mut schema_metadata = initial_metadata;
    let mut batches = Vec::new();
    for (meta, body) in records {
        let msg = arrow_format::ipc::MessageRef::read_as_root(meta).map_err(err)?;
        let expected_body_len = usize::try_from(msg.body_length().map_err(err)?)
            .map_err(|_| "negative message body length")?;
        if expected_body_len != body.len() {
            return Err("message body length mismatch".into());
        }
        match msg.header().map_err(err)?.ok_or("message has no header")? {
            MessageHeaderRef::Schema(s) => {
                if schema.is_some() {
                    return Err("multiple schemas in stream".into());
                }
                (schema, schema_metadata) = {
                    let (f, m) = parse_schema(s)?;
                    (Some(f), m)
                };
            }
            MessageHeaderRef::RecordBatch(rb) => {
                let fields = schema
                    .as_ref()
                    .ok_or("record batch arrived before schema")?;
                if rb.compression().map_err(err)?.is_some() {
                    return Err("compressed record batches are unsupported".into());
                }
                let rows = usize::try_from(rb.length().map_err(err)?)
                    .map_err(|_| "negative record batch row count")?;
                let nodes = rb
                    .nodes()
                    .map_err(err)?
                    .ok_or("record batch has no field nodes")?;
                let buffers = rb
                    .buffers()
                    .map_err(err)?
                    .ok_or("record batch has no buffers")?;
                if nodes.len() != fields.len() {
                    return Err("record batch field node count does not match schema".into());
                }
                let expected = fields
                    .iter()
                    .try_fold(0usize, |n, (_, k, _)| {
                        n.checked_add(if *k == Kind::Utf8 { 3 } else { 2 })
                    })
                    .ok_or("buffer count overflow")?;
                if buffers.len() != expected {
                    return Err(format!(
                        "record batch has {} buffers; expected {expected}",
                        buffers.len()
                    ));
                }
                let mut slices = Vec::with_capacity(expected);
                for b in buffers.iter() {
                    let off = usize::try_from(b.offset()).map_err(|_| "negative buffer offset")?;
                    let len = usize::try_from(b.length()).map_err(|_| "negative buffer length")?;
                    let end = off.checked_add(len).ok_or("buffer bounds overflow")?;
                    if off % 8 != 0 {
                        return Err("misaligned Arrow buffer offset".into());
                    }
                    slices.push(
                        body.get(off..end)
                            .ok_or("Arrow buffer is outside message body")?,
                    );
                }
                let mut columns = Vec::with_capacity(fields.len());
                let mut bi = 0;
                for (i, (name, kind, field_metadata)) in fields.iter().enumerate() {
                    let n = nodes.get(i).ok_or("missing field node")?;
                    if n.length() < 0
                        || n.length() as usize != rows
                        || n.null_count() < 0
                        || n.null_count() as usize > rows
                    {
                        return Err("invalid field node length/null count".into());
                    }
                    let validity = slices[bi];
                    bi += 1;
                    let (values, offsets) = if *kind == Kind::Utf8 {
                        let off = slices[bi];
                        bi += 1;
                        let val = slices[bi];
                        bi += 1;
                        (val, off)
                    } else {
                        let val = slices[bi];
                        bi += 1;
                        (val, &[][..])
                    };
                    let validity_need = rows.checked_add(7).ok_or("row count overflow")? / 8;
                    if !validity.is_empty() && validity.len() < validity_need {
                        return Err(format!("validity bitmap too short for {name}"));
                    }
                    if n.null_count() > 0 && validity.is_empty() {
                        return Err(format!("missing validity bitmap for nullable {name}"));
                    }
                    if !validity.is_empty() {
                        let nulls = (0..rows)
                            .filter(|j| validity[j / 8] & (1 << (j % 8)) == 0)
                            .count();
                        if nulls != n.null_count() as usize {
                            return Err(format!("validity bitmap null count mismatch for {name}"));
                        }
                    }
                    let value_need = match kind {
                        Kind::I32 | Kind::F32 => {
                            Some(rows.checked_mul(4).ok_or("value buffer size overflow")?)
                        }
                        Kind::I64 | Kind::F64 => {
                            Some(rows.checked_mul(8).ok_or("value buffer size overflow")?)
                        }
                        Kind::Bool => Some(validity_need),
                        Kind::Utf8 => None,
                    };
                    if value_need.is_some_and(|need| need > values.len()) {
                        return Err(format!("value buffer too short for {name}"));
                    }
                    if *kind == Kind::Utf8 {
                        let offset_need = rows
                            .checked_add(1)
                            .and_then(|x| x.checked_mul(4))
                            .ok_or("offset buffer size overflow")?;
                        if offsets.len() < offset_need {
                            return Err(format!("offset buffer too short for {name}"));
                        }
                        let mut prev = read_i32(offsets, 0).ok_or("truncated string offsets")?;
                        if prev != 0 {
                            return Err(format!("string offsets for {name} do not start at zero"));
                        }
                        for j in 0..rows {
                            let next =
                                read_i32(offsets, (j + 1) * 4).ok_or("truncated string offsets")?;
                            if next < prev || next < 0 || next as usize > values.len() {
                                return Err(format!("invalid string offset for {name}"));
                            }
                            std::str::from_utf8(
                                values
                                    .get(prev as usize..next as usize)
                                    .ok_or("invalid string range")?,
                            )
                            .map_err(err)?;
                            prev = next;
                        }
                    }
                    columns.push(Column {
                        name: name.clone(),
                        kind: *kind,
                        validity,
                        values,
                        offsets,
                        metadata: field_metadata.clone(),
                    });
                }
                batches.push(Batch {
                    rows,
                    columns,
                    metadata: schema_metadata.clone(),
                });
            }
            MessageHeaderRef::DictionaryBatch(_) => {
                return Err("dictionary batches are unsupported".into());
            }
            _ => return Err("unsupported Arrow IPC message header".into()),
        }
    }
    if schema.is_none() {
        return Err("empty input or missing schema".into());
    }
    Ok(batches)
}
