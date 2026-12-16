//! Borrow IPC buffers for the duration of a single operation. The eligible GPU
//! path reads cells directly into a storage buffer. Only the reference path
//! needs an owned row table; no Arrow row travels through JSON text.
use serde_json::{Value, json};
use std::{borrow::Cow, collections::HashMap};
pub use viz_lang_arrow::StreamDecoder;
use viz_lang_arrow::{Batch, Column, Kind};
use viz_lang_compiler::{webgpu::MAX_GPU_PAIRS, *};

#[derive(Clone, Copy)]
enum Cell<'a> {
    I(i64),
    F(f64),
    B(bool),
    S(&'a str),
    Null,
}
impl<'a> Cell<'a> {
    fn owned(self) -> Value {
        match self {
            Self::I(x) => x.into(),
            Self::F(x) => x.into(),
            Self::B(x) => x.into(),
            Self::S(x) => x.into(),
            Self::Null => Value::Null,
        }
    }
    fn key(self) -> Cow<'a, str> {
        match self {
            Self::S(s) => Cow::Borrowed(s),
            Self::F(0.0) => Cow::Borrowed("0"),
            Self::F(x) => Cow::Owned(x.to_string()),
            Self::I(x) => Cow::Owned(x.to_string()),
            Self::B(x) => Cow::Borrowed(if x { "true" } else { "false" }),
            Self::Null => Cow::Borrowed(""),
        }
    }
}

fn fixed<const N: usize>(c: &Column<'_>, i: usize) -> [u8; N] {
    c.values[i * N..(i + 1) * N]
        .try_into()
        .expect("validated IPC buffer")
}
fn read<'a>(c: &'a Column<'_>, i: usize) -> Cell<'a> {
    if !c.is_valid(i) {
        return Cell::Null;
    }
    match c.kind {
        Kind::I32 => Cell::I(i32::from_le_bytes(fixed(c, i)) as i64),
        Kind::I64 => Cell::I(i64::from_le_bytes(fixed(c, i))),
        Kind::F32 => Cell::F(f32::from_le_bytes(fixed(c, i)) as f64),
        Kind::F64 => Cell::F(f64::from_le_bytes(fixed(c, i))),
        Kind::Bool => Cell::B(c.values[i / 8] & (1 << (i % 8)) != 0),
        Kind::Utf8 => Cell::S(c.text(i).expect("validated IPC string")),
    }
}

// Keep the numeric Arrow packing path in the source type. In particular this
// avoids converting i64 through f64 (which would lose low bits) and avoids
// routing f32 through f64 when it is already the GPU input type.
fn numeric_word(c: &Column<'_>, i: usize, precision: Precision) -> Result<u32, &'static str> {
    if !c.is_valid(i) {
        return Err("Missing value needs reference evaluation");
    }
    match (precision, c.kind) {
        (Precision::I32, Kind::I32) => Ok(i32::from_le_bytes(fixed(c, i)) as u32),
        (Precision::I32, Kind::I64) => i32::try_from(i64::from_le_bytes(fixed(c, i)))
            .map(|v| v as u32)
            .map_err(|_| "Input exceeds i32"),
        (Precision::F32, Kind::F32) => {
            let v = f32::from_le_bytes(fixed(c, i));
            if !v.is_finite() || (v != 0.0 && v.abs() < f32::MIN_POSITIVE) {
                Err("Input outside normal f32 range")
            } else {
                Ok(v.to_bits())
            }
        }
        (Precision::F32, Kind::F64) => {
            let v = f64::from_le_bytes(fixed(c, i));
            let f = v as f32;
            if !f.is_finite() || (v != 0.0 && f.abs() < f32::MIN_POSITIVE) {
                Err("Input outside normal f32 range")
            } else {
                Ok(f.to_bits())
            }
        }
        _ => Err("Missing value needs reference evaluation"),
    }
}

struct ArrowRows<'a> {
    batches: Vec<Batch<'a>>,
    mapping: Vec<usize>,
    positions: Vec<(u32, u32)>,
}

pub struct Frame<'a> {
    pub table: Table,
    pub count: usize,
    pub metadata: Value,
    arrow: Option<ArrowRows<'a>>,
}
pub struct Packed {
    pub words: Vec<u32>,
    pub labels: Vec<String>,
    pub counts: Vec<usize>,
}

fn arrow_err(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_ARROW", message)
}
fn describe(batches: &[Batch<'_>], size: Option<usize>) -> Value {
    let columns: Vec<_> = batches
        .first()
        .into_iter()
        .flat_map(|b| &b.columns)
        .map(|c| json!({"name":c.name,"type":format!("{:?}",c.kind),"metadata":c.metadata}))
        .collect();
    json!({"format":"Arrow IPC","bytes":size,"batches":batches.len(),"rows":batches.iter().map(|b|b.rows).sum::<usize>(),
        "columns":columns,"metadata":batches.first().map(|b|&b.metadata)})
}
pub fn inspect_arrow(bytes: &[u8]) -> VizResult<Value> {
    let batches = viz_lang_arrow::decode(bytes).map_err(arrow_err)?;
    Ok(describe(&batches, Some(bytes.len())))
}
impl<'a> Frame<'a> {
    pub fn json(d: &Def, rows: &[Value]) -> VizResult<Self> {
        let table = decode_table(d, rows)?;
        Ok(Self {
            table,
            count: rows.len(),
            metadata: json!({"format":"JSON","rows":rows.len()}),
            arrow: None,
        })
    }
    pub fn arrow(d: &Def, bytes: &'a [u8]) -> VizResult<Self> {
        let shape = input_shape(d)?;
        let batches = viz_lang_arrow::decode(bytes).map_err(arrow_err)?;
        Self::arrow_batches(d, shape, batches, Some(bytes.len()))
    }

    /// Apply the chart's input and missing-value policy to one decoded batch.
    pub fn arrow_batch(d: &Def, batch: Batch<'a>) -> VizResult<Self> {
        Self::arrow_batches(d, input_shape(d)?, vec![batch], None)
    }

    fn arrow_batches(
        d: &Def,
        (missing, marks): (Missing, usize),
        batches: Vec<Batch<'a>>,
        stream_bytes: Option<usize>,
    ) -> VizResult<Self> {
        let schema = batches
            .first()
            .ok_or_else(|| arrow_err("expected a record batch"))?;
        let mut mapping = Vec::with_capacity(d.params.len());
        for param in &d.params {
            let j = schema
                .columns
                .iter()
                .position(|c| c.name == param.name)
                .ok_or_else(|| arrow_err(format!("missing column {}", param.name)))?;
            let kind = schema.columns[j].kind;
            if !matches!(
                (&param.ty, kind),
                (Type::I64, Kind::I32 | Kind::I64)
                    | (Type::F64, Kind::F32 | Kind::F64)
                    | (Type::String, Kind::Utf8)
                    | (Type::Bool, Kind::Bool)
            ) {
                return Err(arrow_err(format!(
                    "{} needs {}, found {kind:?}",
                    param.name, param.ty
                )));
            }
            mapping.push(j);
        }
        let count = batches
            .iter()
            .try_fold(0usize, |sum, b| sum.checked_add(b.rows))
            .ok_or_else(|| arrow_err("row count overflow"))?;
        if count.saturating_mul(marks) > MAX_GPU_PAIRS {
            return Err(Diagnostic::new(
                "E_LIMIT",
                "Arrow chart exceeds the 1,048,576 row-series GPU input limit",
            ));
        }
        let mut table = Table::default();
        table.retained.reserve(count);
        let mut positions = Vec::with_capacity(count);
        let mut index = 0;
        for (b, batch) in batches.iter().enumerate() {
            for i in 0..batch.rows {
                let mut null = None;
                for &j in &mapping {
                    let c = &batch.columns[j];
                    if !c.is_valid(i) {
                        null.get_or_insert(&c.name);
                    } else if matches!(c.kind, Kind::F32 | Kind::F64)
                        && matches!(read(c,i),Cell::F(x) if !x.is_finite())
                    {
                        return Err(arrow_err(format!("non-finite {} at row {index}", c.name)));
                    }
                }
                match (null, missing) {
                    (Some(col), Missing::Reject) => {
                        return Err(Diagnostic::new(
                            "E_ROW",
                            format!("null in {col} under missing reject"),
                        )
                        .at(&d.name)
                        .details(json!({"column":col,"row":index})));
                    }
                    (Some(_), Missing::Drop) => table.dropped += 1,
                    _ => {
                        table.retained.push(index);
                        positions.push((b as u32, i as u32));
                    }
                }
                index += 1;
            }
        }
        let metadata = describe(&batches, stream_bytes);
        Ok(Self {
            count,
            table,
            metadata,
            arrow: Some(ArrowRows {
                batches,
                mapping,
                positions,
            }),
        })
    }

    fn cell(&self, d: &Def, i: usize, j: usize) -> Cell<'_> {
        if let Some(src) = &self.arrow {
            let (b, r) = src.positions[i];
            return read(&src.batches[b as usize].columns[src.mapping[j]], r as usize);
        }
        let Some(v) = self.table.rows[i].get(j).filter(|v| !v.is_null()) else {
            return Cell::Null;
        };
        match d.params[j].ty {
            Type::I64 => Cell::I(v.as_i64().unwrap()),
            Type::F64 => Cell::F(v.as_f64().unwrap()),
            Type::Bool => Cell::B(v.as_bool().unwrap()),
            Type::String => Cell::S(v.as_str().unwrap()),
            _ => unreachable!(),
        }
    }

    pub fn reference(mut self, d: &Def) -> VizResult<Table> {
        if self.arrow.is_some()
            && self.table.retained.len().saturating_mul(input_shape(d)?.1)
                > viz_lang_compiler::reference_pair_limit(d)
        {
            return Err(Diagnostic::new(
                "E_LIMIT",
                "Arrow input is too large for reference materialization; use a resident GPU kernel",
            )
            .at(&d.name));
        }
        if self.arrow.is_some() {
            self.table.rows = (0..self.table.retained.len())
                .map(|i| {
                    (0..d.params.len())
                        .map(|j| self.cell(d, i, j).owned())
                        .collect()
                })
                .collect();
        }
        crate::summarize_table(d, &mut self.table)?;
        Ok(self.table)
    }

    pub fn pack(&self, d: &Def, k: &GpuKernel) -> Result<Packed, &'static str> {
        let count = self.table.retained.len();
        if count == 0 {
            return Err("Empty input");
        }
        let mut words = Vec::with_capacity(count * k.columns);
        let mut labels = Vec::new();
        let mut counts = Vec::new();
        if k.stage == Stage::Reduce {
            let Body::Chart(plot) = &d.body else {
                return Err("Expected a chart");
            };
            let plan = plot.summary.as_ref().ok_or("Expected a summary")?;
            let col = |n: &str| {
                d.params
                    .iter()
                    .position(|p| p.name == n)
                    .ok_or("Missing column")
            };
            let key = plan.group.as_deref().map(col).transpose()?;
            let measures = plan
                .measures()
                .into_iter()
                .map(col)
                .collect::<Result<Vec<_>, _>>()?;
            let mut map = HashMap::new();
            let mut partitions: Vec<Vec<usize>> = Vec::new();
            for i in 0..count {
                let value = key.map_or(Cow::Borrowed("All"), |j| self.cell(d, i, j).key());
                let next = partitions.len();
                let slot = *map.entry(value.clone()).or_insert_with(|| {
                    labels.push(value.into_owned());
                    partitions.push(Vec::new());
                    next
                });
                partitions[slot].push(i);
            }
            // Offset prefix occupies the first word of the first G records.
            // Its values are exact integers below 2^24. Only G outputs return.
            let mut end = 0;
            for (group, indices) in partitions.iter().enumerate() {
                counts.push(indices.len());
                end += indices.len();
                for &i in indices {
                    words.push(0);
                    for &j in &measures {
                        let Cell::F(x) = self.cell(d, i, j) else {
                            return Err("Missing measure");
                        };
                        words.push(
                            reduction_word(x)
                                .ok_or("Measure outside the safe f32 reduction range")?,
                        );
                    }
                }
                words[group * k.columns] = (end as f32).to_bits();
            }
        } else {
            if let Some(src) = &self.arrow {
                // Resolve the row location once, then pack directly from the
                // selected typed Arrow buffers. positions is ordered by source
                // row, including gaps from dropped rows.
                for &(b, r) in &src.positions {
                    let batch = &src.batches[b as usize];
                    for j in 0..k.columns {
                        words.push(numeric_word(
                            &batch.columns[src.mapping[j]],
                            r as usize,
                            k.precision,
                        )?);
                    }
                }
            } else {
                for i in 0..count {
                    for j in 0..k.columns {
                        let word = match (k.precision, self.cell(d, i, j)) {
                            (Precision::I32, Cell::I(v)) => {
                                i32::try_from(v).map_err(|_| "Input exceeds i32")? as u32
                            }
                            (Precision::F32, Cell::F(v)) => {
                                let f = v as f32;
                                if !f.is_finite() || (v != 0.0 && f.abs() < f32::MIN_POSITIVE) {
                                    return Err("Input outside normal f32 range");
                                }
                                f.to_bits()
                            }
                            _ => return Err("Missing value needs reference evaluation"),
                        };
                        words.push(word);
                    }
                }
            }
        }
        Ok(Packed {
            words,
            labels,
            counts,
        })
    }
}
