//! Zero-copy validation for dense, row-major numeric blocks.
//!
//! Each cell occupies one `u32`: signed two's-complement bits for i32 input,
//! or IEEE-754 bits for f32 input. Rows are contiguous in declaration order.
use serde_json::Value;
use viz_lang_compiler::{
    Body, Def, Diagnostic, GpuKernel, Precision, Stage, Table, Type, VizResult,
    webgpu::MAX_GPU_PAIRS,
};

fn error(d: &Def, code: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(code, message).at(&d.name)
}

/// Validate the dense block against a non-reduction GPU kernel without
/// allocating storage proportional to the number of rows.
pub fn validate(
    def: &Def,
    kernel: &GpuKernel,
    words: &[u32],
    precision: Precision,
    columns: &[String],
) -> VizResult<()> {
    validate_schema_shape(def, words, precision, columns)?;
    let Body::Chart(plot) = &def.body else {
        return Err(error(
            def,
            "E_CHART",
            "dense chart input requires a chart definition",
        ));
    };
    let rows = words.len() / def.params.len();
    if plot.summary.is_some() || kernel.stage == Stage::Reduce {
        return Err(error(
            def,
            "E_DENSE",
            "dense row input does not support summary/reduction charts",
        ));
    }
    if kernel.stage == Stage::Reduce
        || kernel.precision != precision
        || kernel.columns != def.params.len()
        || kernel.marks != plot.marks.len()
    {
        return Err(error(
            def,
            "E_DENSE",
            "GPU kernel shape or precision does not match the dense chart",
        ));
    }
    if rows.saturating_mul(kernel.marks) > MAX_GPU_PAIRS {
        return Err(error(
            def,
            "E_LIMIT",
            format!("dense input exceeds the {MAX_GPU_PAIRS} row-series GPU input limit"),
        ));
    }
    validate_values(def, words, precision)
}

/// Validate schema and representable values for numeric definitions, without
/// requiring a compiled GPU kernel. The block must contain whole rows.
pub fn validate_layout(
    def: &Def,
    words: &[u32],
    precision: Precision,
    columns: &[String],
) -> VizResult<()> {
    validate_schema_shape(def, words, precision, columns)?;
    validate_values(def, words, precision)
}

fn validate_schema_shape(
    def: &Def,
    words: &[u32],
    precision: Precision,
    columns: &[String],
) -> VizResult<()> {
    if def.params.is_empty() {
        return Err(error(
            def,
            "E_DENSE",
            "dense input requires at least one column",
        ));
    }
    if columns.len() != def.params.len()
        || columns.iter().zip(&def.params).any(|(n, p)| n != &p.name)
    {
        return Err(error(
            def,
            "E_DENSE_SCHEMA",
            "dense columns must match the complete definition schema and order",
        ));
    }
    if !words.len().is_multiple_of(def.params.len()) {
        return Err(error(
            def,
            "E_DENSE_SHAPE",
            "dense input must contain a whole number of rows",
        ));
    }
    if def
        .params
        .iter()
        .any(|p| !matches!(p.ty, Type::I64 | Type::F64))
    {
        return Err(error(
            def,
            "E_DENSE_TYPE",
            "dense input supports numeric columns only; strings, booleans, and nulls are unsupported",
        ));
    }
    if def.params.iter().any(|p| {
        !matches!(
            (precision, &p.ty),
            (Precision::I32, Type::I64) | (Precision::F32, Type::F64)
        )
    }) {
        return Err(error(
            def,
            "E_DENSE_PRECISION",
            "i32 blocks require i64 columns; f32 blocks require f64 columns",
        ));
    }
    Ok(())
}

fn validate_values(def: &Def, words: &[u32], precision: Precision) -> VizResult<()> {
    for (i, &word) in words.iter().enumerate() {
        if precision == Precision::F32 {
            let v = f32::from_bits(word);
            if !v.is_finite() || (v != 0.0 && v.abs() < f32::MIN_POSITIVE) {
                let col = &def.params[i % def.params.len()].name;
                let row = i / def.params.len();
                return Err(error(
                    def,
                    "E_DENSE_VALUE",
                    format!("{col} at row {row} is outside normal f32 range"),
                ));
            }
        }
    }
    Ok(())
}

/// Materialize a small dense block as the compiler's reference `Table`.
/// This intentionally refuses more than 50,000 row-series pairs.
pub fn reference(
    def: &Def,
    words: &[u32],
    precision: Precision,
    columns: &[String],
) -> VizResult<Table> {
    validate_layout(def, words, precision, columns)?;
    let Body::Chart(plot) = &def.body else {
        return Err(error(
            def,
            "E_CHART",
            "dense reference input requires a chart definition",
        ));
    };
    let rows = words.len() / def.params.len();
    let limit = viz_lang_compiler::reference_pair_limit(def);
    if rows.saturating_mul(plot.marks.len()) > limit {
        return Err(error(
            def,
            "E_LIMIT",
            format!("dense reference table exceeds {limit} row-series pairs"),
        )
        .hint("Use the GPU dense path for larger inputs."));
    }
    let mut table = Table {
        rows: Vec::with_capacity(rows),
        retained: Vec::with_capacity(rows),
        ..Table::default()
    };
    for (row_idx, row) in words.chunks_exact(def.params.len()).enumerate() {
        let values = row
            .iter()
            .map(|&word| match precision {
                Precision::I32 => Value::from((word as i32) as i64),
                Precision::F32 => Value::from(f32::from_bits(word) as f64),
            })
            .collect();
        table.rows.push(values);
        table.retained.push(row_idx);
    }
    Ok(table)
}
