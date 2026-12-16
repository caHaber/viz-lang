//! An explicit CPU export of an owned numeric block. The source remains
//! row-major. Each record batch is transposed directly into the Arrow sink.
use super::{Kind, Metadata};
use arrow_format::ipc::{
    self, Buffer, Endianness, Field, FieldNode, FloatingPoint, Int, KeyValue, Message,
    MessageHeader, MetadataVersion, Precision, RecordBatch, Schema, Type,
};
use std::collections::BTreeMap;
use std::io::Write;

const MAX_MESSAGE: usize = 64 * 1024;
const MAX_BODY: usize = 1024 * 1024;
const MAX_BYTES: usize = 128 * 1024 * 1024;
const MAX_BATCHES: usize = 4096;
const END: &[u8] = &[255, 255, 255, 255, 0, 0, 0, 0];

/// A row-major table of non-null signed i32 or IEEE f32 words. The writer
/// emits little-endian Arrow IPC V5, with zero padding to 8-byte boundaries.
pub struct DenseStream<'a> {
    pub kind: Kind,
    pub columns: &'a [String],
    pub words: &'a [u32],
    pub metadata: Metadata,
    pub field_metadata: BTreeMap<String, Metadata>,
    /// Desired maximum rows per record batch. The writer also enforces the
    /// one MiB message body limit used by the browser stream decoder.
    pub batch_rows: Option<usize>,
}

fn custom(metadata: &Metadata) -> Option<Vec<KeyValue>> {
    (!metadata.is_empty()).then(|| {
        metadata
            .iter()
            .map(|(k, v)| KeyValue {
                key: Some(k.clone()),
                value: Some(v.clone()),
            })
            .collect()
    })
}

fn message(header: MessageHeader, body: usize) -> Result<Vec<u8>, String> {
    let mut builder = ipc::planus::Builder::new();
    let metadata = builder.finish(
        &Message {
            version: MetadataVersion::V5,
            header: Some(header),
            body_length: body as i64,
            custom_metadata: None,
        },
        None,
    );
    let len = metadata.len().next_multiple_of(8);
    if len > MAX_MESSAGE {
        return Err("Arrow metadata exceeds 64 KiB".into());
    }
    let mut output = Vec::with_capacity(len + 8);
    output.extend_from_slice(&[255; 4]);
    output.extend_from_slice(&(len as u32).to_le_bytes());
    output.extend_from_slice(metadata);
    output.resize(8 + len, 0);
    Ok(output)
}

struct Layout {
    schema: Vec<u8>,
    rows: usize,
    full: Vec<u8>,
    tail: Vec<u8>,
    bytes: usize,
}

fn body_size(columns: usize, rows: usize) -> usize {
    columns * (rows * 4).next_multiple_of(8)
}

fn batch(columns: usize, rows: usize) -> Result<Vec<u8>, String> {
    let length = (rows * 4) as i64;
    let stride = (rows * 4).next_multiple_of(8);
    let mut buffers = Vec::with_capacity(columns * 2);
    for col in 0..columns {
        let offset = (col * stride) as i64;
        buffers.push(Buffer { offset, length: 0 }); // no validity bitmap
        buffers.push(Buffer { offset, length });
    }
    let nodes = (0..columns)
        .map(|_| FieldNode {
            length: rows as i64,
            null_count: 0,
        })
        .collect();
    message(
        MessageHeader::RecordBatch(Box::new(RecordBatch {
            length: rows as i64,
            nodes: Some(nodes),
            buffers: Some(buffers),
            compression: None,
        })),
        body_size(columns, rows),
    )
}

impl DenseStream<'_> {
    fn layout(&self) -> Result<Layout, String> {
        let cols = self.columns.len();
        if !(1..=256).contains(&cols)
            || self.words.is_empty()
            || !self.words.len().is_multiple_of(cols)
        {
            return Err("Arrow export requires whole rows and 1 to 256 columns".into());
        }
        let count = self.words.len() / cols;
        if count > 1_048_576 || self.words.len() > MAX_BYTES / 4 {
            return Err("Arrow export exceeds 1,048,576 rows or 128 MiB".into());
        }
        let mut names = std::collections::BTreeSet::new();
        for col in self.columns {
            if col.trim().is_empty() || col.len() > 1024 || !names.insert(col) {
                return Err(
                    "Arrow export requires unique nonempty column names up to 1024 bytes".into(),
                );
            }
        }
        if self.field_metadata.keys().any(|name| !names.contains(name)) {
            return Err("Arrow field metadata names an unknown column".into());
        }
        let mut size = self.columns.iter().map(String::len).sum::<usize>();
        for (key, value) in self
            .metadata
            .iter()
            .chain(self.field_metadata.values().flatten())
        {
            size = size
                .saturating_add(16)
                .saturating_add(key.len())
                .saturating_add(value.len());
            if key.trim().is_empty() || size > MAX_MESSAGE {
                return Err("Arrow export requires nonempty metadata keys within 64 KiB".into());
            }
        }
        let ty = match self.kind {
            Kind::F32 => {
                if let Some(i) = self
                    .words
                    .iter()
                    .position(|&v| !f32::from_bits(v).is_finite())
                {
                    return Err(format!(
                        "non-finite f32 at row {}, column {}",
                        i / cols,
                        self.columns[i % cols]
                    ));
                }
                Type::FloatingPoint(Box::new(FloatingPoint {
                    precision: Precision::Single,
                }))
            }
            Kind::I32 => Type::Int(Box::new(Int {
                bit_width: 32,
                is_signed: true,
            })),
            _ => return Err("Arrow export supports i32 or f32 words".into()),
        };
        let fields = self
            .columns
            .iter()
            .map(|name| Field {
                name: Some(name.clone()),
                type_: Some(ty.clone()),
                nullable: false,
                children: None,
                dictionary: None,
                custom_metadata: self.field_metadata.get(name).and_then(custom),
            })
            .collect();
        let schema = message(
            MessageHeader::Schema(Box::new(Schema {
                endianness: Endianness::Little,
                fields: Some(fields),
                custom_metadata: custom(&self.metadata),
                features: None,
            })),
            0,
        )?;
        let max_rows = (MAX_BODY / cols / 8) * 2;
        let rows = self.batch_rows.unwrap_or(65_536).min(max_rows).min(count);
        if rows == 0 || count.div_ceil(rows) > MAX_BATCHES {
            return Err(
                "Arrow export requires a positive batch size and at most 4096 batches".into(),
            );
        }
        let full = batch(cols, rows)?;
        let last = count % rows;
        let tail = if last > 0 { batch(cols, last)? } else { vec![] };
        let bytes = schema.len()
            + count / rows * (full.len() + body_size(cols, rows))
            + tail.len()
            + body_size(cols, last)
            + END.len();
        if bytes > MAX_BYTES {
            return Err("Arrow IPC stream exceeds 128 MiB".into());
        }
        Ok(Layout {
            schema,
            rows,
            full,
            tail,
            bytes,
        })
    }

    /// Validate before writing, and use at most one column of a batch as
    /// scratch space. The returned size includes schema, padding and EOS.
    pub fn write(&self, sink: impl Write) -> Result<usize, String> {
        self.write_layout(sink, &self.layout()?)
    }

    /// Materialize one complete stream for an explicit browser download.
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        let layout = self.layout()?;
        let mut output = Vec::new();
        output
            .try_reserve_exact(layout.bytes)
            .map_err(|_| "cannot allocate Arrow IPC export")?;
        self.write_layout(&mut output, &layout)?;
        Ok(output)
    }

    fn write_layout(&self, mut sink: impl Write, plan: &Layout) -> Result<usize, String> {
        let cols = self.columns.len();
        let mut column = Vec::with_capacity((4 * plan.rows).next_multiple_of(8));
        let mut put = |data: &[u8]| sink.write_all(data).map_err(|e| e.to_string());
        put(&plan.schema)?;
        for chunk in self.words.chunks(cols * plan.rows) {
            put(if chunk.len() == cols * plan.rows {
                &plan.full
            } else {
                &plan.tail
            })?;
            for j in 0..cols {
                column.clear();
                for row in chunk.chunks_exact(cols) {
                    column.extend_from_slice(&row[j].to_le_bytes());
                }
                column.resize(column.len().next_multiple_of(8), 0);
                put(&column)?;
            }
        }
        put(END)?;
        Ok(plan.bytes)
    }
}
