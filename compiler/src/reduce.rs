//! Lower summary verbs to a parallel reduction over contiguous partitions.
//! Statistics that share a column also share one set of partial moments.
use crate::*;
use std::fmt::Write as _;

impl Summary {
    pub fn measures(&self) -> Vec<&str> {
        let mut out = Vec::new();
        for a in &self.aggregates {
            if let Some(c) = a.column.as_deref()
                && !out.contains(&c)
            {
                out.push(c);
            }
        }
        out
    }
    pub fn wgsl(&self) -> VizResult<String> {
        use Statistic::*;
        let cols = self.measures();
        let mut s = format!(
            "const width: u32 = {}u;\n{}",
            cols.len() + 1,
            include_str!("reduce.wgsl")
        );
        for i in 0..cols.len() {
            writeln!(s, "  let c{i} = moments(start, end, {}u, lane);", i + 1).unwrap();
        }
        writeln!(
            s,
            "  if (lane == 0u) {{\n    let base = g * {}u;",
            self.aggregates.len()
        )
        .unwrap();
        for (i, a) in self.aggregates.iter().enumerate() {
            let column = a
                .column
                .as_deref()
                .and_then(|c| cols.iter().position(|n| *n == c))
                .unwrap_or_default();
            let v = format!("c{column}");
            let formula = match a.kind {
                Count => "f32(end - start)".into(),
                Mean => format!("{v}.mean"),
                Sum => format!("{v}.total"),
                Min => format!("{v}.low"),
                Max => format!("{v}.high"),
                Sd => format!("spread({v})"),
                Se => format!("spread({v}) / sqrt(f32({v}.n))"),
                Q1 | Q3 | Median | Quantile(_) => {
                    return Err(Diagnostic::new(
                        "E_GPU_SUBSET",
                        "ordered quantiles use CPU sorting",
                    ));
                }
            };
            let min = if matches!(a.kind, Sd | Se) { 2 } else { 1 };
            writeln!(s,"    output[base + {i}u] = vec4f({formula}, 0.0, 0.0, select(-1.0, 1.0, end >= start + {min}u));").unwrap();
        }
        s.push_str("  }\n}\n");
        Ok(s)
    }
}

/// Bounds for finite f32 sums and second moments on the supported input sizes.
pub fn reduction_word(value: f64) -> Option<u32> {
    let v = value as f32;
    if !v.is_finite()
        || (value != 0.0 && !(2.0_f32.powi(-40)..=2.0_f32.powi(40)).contains(&v.abs()))
    {
        return None;
    }
    Some(v.to_bits())
}
