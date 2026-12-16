//! Deterministic input normalization and grouped statistics shared by Rust and Wasm.
use crate::*;
use serde_json::{Value, json};

#[derive(Debug, Clone, Serialize, Default)]
pub struct Table {
    pub rows: Vec<Vec<Value>>,
    /// Original input row indices for rows kept by the missing-value policy.
    /// For summarized tables this remains the retained source-row mapping.
    pub retained: Vec<usize>,
    pub categories: Vec<String>,
    pub dropped: usize,
    pub counts: Vec<usize>,
}

/// Validate the whole declared schema before dropping rows. A typo in a
/// different column must remain visible even if one field is null.
pub fn prepare_table(d: &Def, rows: &[Value]) -> VizResult<Table> {
    let mut table = decode_table(d, rows)?;
    table.summarize_if_needed(d)?;
    Ok(table)
}

/// Scalar kernels take the same typed data as charts. Nulls are invalid
/// because a standalone kernel declares no omission policy.
pub fn input_shape(d: &Def) -> VizResult<(Missing, usize)> {
    match &d.body {
        Body::Chart(plot) => Ok((plot.missing, plot.marks.len())),
        Body::Kernel(_) => Ok((Missing::Reject, 1)),
        _ => Err(Diagnostic::new("E_CHART", "expected a chart or kernel").at(&d.name)),
    }
}

pub fn decode_table(d: &Def, rows: &[Value]) -> VizResult<Table> {
    let (missing, marks) = input_shape(d)?;
    if rows.len().saturating_mul(marks) > crate::webgpu::MAX_PAIRS {
        return Err(
            Diagnostic::new("E_LIMIT", "chart exceeds 50,000 row-series pairs").at(&d.name),
        );
    }
    let mut table = Table {
        rows: Vec::with_capacity(rows.len()),
        retained: Vec::with_capacity(rows.len()),
        categories: Vec::new(),
        dropped: 0,
        counts: Vec::new(),
    };
    for (i, row) in rows.iter().enumerate() {
        let error = |message: String| {
            Diagnostic::new("E_ROW", format!("row {i}: {message}"))
                .at(&d.name)
                .details(json!({"row":i}))
        };
        if !row.is_null()
            && !row.is_object()
            && row.as_array().is_none_or(|r| r.len() != d.params.len())
        {
            return Err(error(format!(
                "expected an object or an array of {} columns",
                d.params.len()
            )));
        }
        let mut fields = Vec::with_capacity(d.params.len());
        let mut null = None;
        for (j, p) in d.params.iter().enumerate() {
            let v = if row.is_null() {
                &Value::Null
            } else if row.is_array() {
                &row[j]
            } else {
                row.get(&p.name)
                    .ok_or_else(|| error(format!("missing column {}", p.name)))?
            };
            if v.is_null() {
                null.get_or_insert(&p.name);
            } else {
                let matches = match p.ty {
                    Type::Bool => v.is_boolean(),
                    Type::String => v.is_string(),
                    Type::I64 => v.as_i64().is_some(),
                    Type::F64 => v.as_f64().is_some_and(f64::is_finite),
                    _ => false,
                };
                if !matches {
                    return Err(error(format!("column {} must be {}", p.name, p.ty))
                        .details(json!({"row":i,"column":p.name,"expected":p.ty.to_string()})));
                }
            }
            fields.push(v.clone());
        }
        if let Some(col) = null {
            match missing {
                Missing::Reject => {
                    return Err(error(format!("null in {col} under missing reject"))
                        .details(json!({"row":i,"column":col,"policy":"reject"})));
                }
                Missing::Drop => {
                    table.dropped += 1;
                    continue;
                }
                Missing::Gap => {}
            }
        }
        // Preserve a null row as a gap, even for a constant expression.
        if row.is_null() {
            fields.clear();
        }
        table.rows.push(fields);
        table.retained.push(i);
    }
    Ok(table)
}

impl Table {
    pub fn summarize_if_needed(&mut self, d: &Def) -> VizResult<()> {
        if let Body::Chart(plot) = &d.body
            && let Some(plan) = &plot.summary
        {
            self.summarize(d, plan).map_err(|e| e.at(&d.name))?;
        }
        Ok(())
    }
    pub fn partitions(&self, d: &Def, plan: &Summary) -> VizResult<Vec<(String, Vec<usize>)>> {
        let col = |name: &str| {
            d.params
                .iter()
                .position(|p| p.name == name)
                .ok_or_else(|| Diagnostic::new("E_SUMMARY", format!("unknown column {name}")))
        };
        let group = plan.group.as_deref().map(col).transpose()?;
        let mut keys = BTreeMap::new();
        let mut partitions = Vec::<(String, Vec<usize>)>::new();
        for (i, row) in self.rows.iter().enumerate() {
            let label = match group {
                None => "All".to_owned(),
                Some(n) if d.params[n].ty == Type::F64 => {
                    let x = row[n].as_f64().unwrap();
                    if x == 0.0 {
                        "0".to_owned()
                    } else {
                        x.to_string()
                    }
                }
                Some(n) => match &row[n] {
                    Value::String(s) => s.clone(),
                    key => key.to_string(),
                },
            };
            let slot = *keys.entry(label.clone()).or_insert_with(|| {
                partitions.push((label, Vec::new()));
                partitions.len() - 1
            });
            partitions[slot].1.push(i);
        }
        Ok(partitions)
    }
    fn summarize(&mut self, d: &Def, plan: &Summary) -> VizResult<()> {
        let partitions = self.partitions(d, plan)?;
        let col = |name: &str| {
            d.params
                .iter()
                .position(|p| p.name == name)
                .ok_or_else(|| Diagnostic::new("E_SUMMARY", format!("unknown column {name}")))
        };
        let mut summary = Vec::new();
        for (label, partition) in partitions {
            let mut fields = vec![0.0];
            for op in &plan.aggregates {
                let value = if let Some(name) = op.column.as_deref() {
                    let n = col(name)?;
                    let mut values: Vec<_> = partition
                        .iter()
                        .map(|i| self.rows[*i][n].as_f64().unwrap())
                        .collect();
                    statistic(op.kind, &mut values).map_err(|e| {
                        e.details(json!({"group":label,"statistic":op.alias,"count":values.len()}))
                    })?
                } else {
                    partition.len() as f64
                };
                fields.push(value);
            }
            summary.push((label, fields, partition.len()));
        }
        self.finish_summary(plan, summary)
    }
    pub fn finish_summary(
        &mut self,
        plan: &Summary,
        mut summary: Vec<(String, Vec<f64>, usize)>,
    ) -> VizResult<()> {
        if summary.iter().any(|(_, values, n)| {
            *n == 0
                || values.len() != plan.aggregates.len() + 1
                || values.iter().any(|v| !v.is_finite())
        }) {
            return Err(Diagnostic::new("E_SUMMARY", "invalid summary buffer"));
        }
        self.categories.clear();
        self.counts.clear();
        if let Some(field) = plan.sort.as_ref() {
            let order = plan
                .columns()
                .iter()
                .position(|c| &c.name == field)
                .ok_or_else(|| Diagnostic::new("E_SUMMARY", "invalid sort field"))?;
            summary.sort_by(|a, b| a.1[order].total_cmp(&b.1[order]));
        }
        self.rows.clear();
        for (i, (label, mut fields, count)) in summary.into_iter().enumerate() {
            fields[0] = i as f64;
            self.rows
                .push(fields.into_iter().map(Value::from).collect());
            self.categories.push(label);
            self.counts.push(count);
        }
        Ok(())
    }
}

fn statistic(kind: Statistic, x: &mut [f64]) -> VizResult<f64> {
    use Statistic::*;
    let n = x.len() as f64;
    let answer = match kind {
        Count => n,
        Sum | Mean => {
            // Neumaier compensated summation, with a scaled mean when a
            // finite average has an unrepresentable intermediate sum.
            let sum = |scale: f64| {
                let mut total: f64 = 0.;
                let mut correction = 0.;
                for value in x.iter().map(|v| *v / scale) {
                    let t = total + value;
                    correction += if total.abs() >= value.abs() {
                        (total - t) + value
                    } else {
                        (value - t) + total
                    };
                    total = t;
                }
                total + correction
            };
            let total = sum(1.);
            if kind == Sum {
                total
            } else if total.is_finite() {
                total / n
            } else {
                sum(n)
            }
        }
        Min => x.iter().copied().fold(f64::INFINITY, f64::min),
        Max => x.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        Q1 | Median | Q3 => {
            x.sort_by(f64::total_cmp);
            let pos = (n - 1.)
                * match kind {
                    Q1 => 0.25,
                    Q3 => 0.75,
                    _ => 0.5,
                };
            let f = pos.fract();
            let (a, b) = (x[pos.floor() as usize], x[pos.ceil() as usize]);
            // Avoid overflowing b-a for opposite extremes, and avoid a
            // weighted sum that can round just beyond same-sign endpoints.
            if a.is_sign_negative() != b.is_sign_negative() {
                a * (1. - f) + b * f
            } else {
                a + (b - a) * f
            }
        }
        Sd | Se => {
            if n < 2.0 {
                return Err(Diagnostic::new(
                    "E_SUMMARY",
                    "sample standard deviation requires two or more observations per group",
                ));
            }
            let mean = statistic(Mean, x)?;
            let norm = x.iter().fold(0_f64, |acc, v| acc.hypot(v - mean));
            let sd = norm / (n - 1.).sqrt();
            if kind == Sd { sd } else { sd / n.sqrt() }
        }
    };
    if !answer.is_finite() {
        return Err(Diagnostic::new("E_SUMMARY", "non-finite aggregate"));
    }
    Ok(answer)
}
