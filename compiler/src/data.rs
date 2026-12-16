//! Deterministic input normalization and grouped statistics shared by Rust and Wasm.
mod extrema;
use crate::*;
pub use extrema::CompiledExtrema;
use serde_json::{Value, json};
use std::collections::btree_map::Entry;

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

type Interpolate = fn(f64, f64, f64, bool) -> f64;
type SampleDeviation = fn(f64, f64, bool) -> f64;

/// Trusted generated implementations of the reference finalizers. The IDs
/// bind each function to the checked bundled closure before summarization.
pub struct CompiledSummary<'a> {
    pub type7: (&'a str, Interpolate),
    pub sample_sd: (&'a str, SampleDeviation),
    pub sample_se: (&'a str, SampleDeviation),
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
        Body::Chart(plot) => {
            if plot.interaction.is_some() {
                plot.check_interaction_with_params(&d.params)
                    .map_err(|error| error.at(&d.name))?;
            }
            Ok((plot.missing, plot.marks.len()))
        }
        Body::Kernel(_) => Ok((Missing::Reject, 1)),
        _ => Err(Diagnostic::new("E_CHART", "expected a chart or kernel").at(&d.name)),
    }
}

pub fn reference_pair_limit(d: &Def) -> usize {
    if matches!(&d.body, Body::Chart(plot) if plot.sampling.is_some()) {
        MAX_SAMPLING_INPUT
    } else {
        webgpu::MAX_PAIRS
    }
}

pub fn decode_table(d: &Def, rows: &[Value]) -> VizResult<Table> {
    let (missing, marks) = input_shape(d)?;
    let limit = reference_pair_limit(d);
    if rows.len().saturating_mul(marks) > limit {
        return Err(
            Diagnostic::new("E_LIMIT", format!("chart exceeds {limit} row-series pairs"))
                .at(&d.name),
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
        self.summarize_with(d, None, stdlib::type7_interpolate, None, None)
    }

    /// Use a trusted, compiled scalar from the named checked type-7 closure.
    /// The ID checks build consistency. The host supplies the implementation,
    /// which must implement the selected closure.
    pub fn summarize_with_type7(
        &mut self,
        d: &Def,
        helper_id: &str,
        interpolate: impl Fn(f64, f64, f64, bool) -> f64 + Copy,
    ) -> VizResult<()> {
        self.summarize_with(
            d,
            Some(helper_id),
            |a, b, t, opposite| Ok(interpolate(a, b, t, opposite)),
            None,
            None,
        )
    }

    pub fn summarize_with_compiled(
        &mut self,
        d: &Def,
        compiled: &CompiledSummary<'_>,
    ) -> VizResult<()> {
        self.summarize_with_reducers(d, compiled, None)
    }

    /// Extend the generated reference path with optional checked pair folds.
    /// Existing callers can continue to provide just CompiledSummary.
    pub fn summarize_with_reducers(
        &mut self,
        d: &Def,
        compiled: &CompiledSummary<'_>,
        extrema: Option<&CompiledExtrema<'_>>,
    ) -> VizResult<()> {
        let (id, interpolate) = compiled.type7;
        self.summarize_with(
            d,
            Some(id),
            |a, b, t, opposite| Ok(interpolate(a, b, t, opposite)),
            Some(compiled),
            extrema,
        )
    }

    fn summarize_with(
        &mut self,
        d: &Def,
        helper_id: Option<&str>,
        interpolate: impl Fn(f64, f64, f64, bool) -> VizResult<f64> + Copy,
        compiled: Option<&CompiledSummary<'_>>,
        extrema: Option<&CompiledExtrema<'_>>,
    ) -> VizResult<()> {
        if let Body::Chart(plot) = &d.body
            && let Some(plan) = &plot.summary
        {
            if let Some(id) = helper_id
                && plan
                    .aggregates
                    .iter()
                    .any(|a| a.kind.probability().is_some())
                && id != stdlib::type7_id()?
            {
                return Err(Diagnostic::new(
                    "E_SUMMARY",
                    "compiled type-7 helper does not match the checked library definition",
                )
                .at(&d.name));
            }
            if let Some(compiled) = compiled {
                for (kind, id) in [
                    (Statistic::Sd, compiled.sample_sd.0),
                    (Statistic::Se, compiled.sample_se.0),
                ] {
                    if plan.aggregates.iter().any(|op| op.kind == kind)
                        && id != stdlib::deviation_id(kind)?
                    {
                        return Err(Diagnostic::new(
                            "E_SUMMARY",
                            "compiled sample deviation does not match the checked library definition",
                        ).at(&d.name));
                    }
                }
            }
            self.summarize(d, plan, interpolate, compiled, extrema)
                .map_err(|e| e.at(&d.name))?;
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
            let group_cell = |n| {
                row.get(n).filter(|v: &&Value| !v.is_null()).ok_or_else(|| {
                    Diagnostic::new("E_SUMMARY", "missing group value in input table")
                        .details(json!({"row":i}))
                })
            };
            let label = match group {
                None => "All".to_owned(),
                Some(n) if d.params[n].ty == Type::F64 => {
                    let x = group_cell(n)?.as_f64().ok_or_else(|| {
                        Diagnostic::new("E_SUMMARY", "expected a finite numeric group value")
                            .details(json!({"row":i}))
                    })?;
                    if x == 0.0 {
                        "0".to_owned()
                    } else {
                        x.to_string()
                    }
                }
                Some(n) => match group_cell(n)? {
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
    fn summarize(
        &mut self,
        d: &Def,
        plan: &Summary,
        interpolate: impl Fn(f64, f64, f64, bool) -> VizResult<f64> + Copy,
        compiled: Option<&CompiledSummary<'_>>,
        extrema: Option<&CompiledExtrema<'_>>,
    ) -> VizResult<()> {
        let mut extrema = extrema::bind(plan, extrema)?;
        let partitions = self.partitions(d, plan)?;
        let col = |name: &str| {
            d.params
                .iter()
                .position(|p| p.name == name)
                .ok_or_else(|| Diagnostic::new("E_SUMMARY", format!("unknown column {name}")))
        };
        let mut summary = Vec::new();
        let share_deviations = plan
            .aggregates
            .iter()
            .filter(|op| matches!(op.kind, Statistic::Sd | Statistic::Se))
            .take(2)
            .count()
            == 2;
        for (label, partition) in partitions {
            for fold in extrema.values_mut() {
                fold.reset();
            }
            let mut fields = vec![0.0];
            let mut ordered = BTreeMap::new();
            let mut deviations = BTreeMap::new();
            for op in &plan.aggregates {
                let value = if let Some(name) = op.column.as_deref() {
                    let n = col(name)?;
                    let measure = |i: &usize| {
                        self.rows[*i]
                            .get(n)
                            .and_then(Value::as_f64)
                            .filter(|v| v.is_finite())
                            .ok_or_else(|| {
                                Diagnostic::new(
                                    "E_SUMMARY",
                                    "expected a finite measure in input table",
                                )
                                .details(json!({"row":i,"column":name}))
                            })
                    };
                    let values = || partition.iter().map(measure).collect::<VizResult<Vec<_>>>();
                    let summary = if matches!(op.kind, Statistic::Min | Statistic::Max) {
                        extrema
                            .get_mut(name)
                            .expect("bound extremum column")
                            .value(op.kind, partition.iter().map(measure))
                    } else if matches!(op.kind, Statistic::Sd | Statistic::Se) {
                        let state = if share_deviations {
                            match deviations.entry(n) {
                                Entry::Occupied(entry) => Ok(*entry.get()),
                                Entry::Vacant(entry) => DeviationInput::from_values(&values()?)
                                    .map(|input| *entry.insert(input)),
                            }
                        } else {
                            DeviationInput::from_values(&values()?)
                        };
                        state.and_then(|state| {
                            state.finish(op.kind, partition.len() as f64, compiled)
                        })
                    } else if op.kind.probability().is_some() {
                        let sorted = match ordered.entry(n) {
                            Entry::Occupied(entry) => entry.into_mut(),
                            Entry::Vacant(entry) => {
                                let mut sorted = values()?;
                                sorted.sort_by(f64::total_cmp);
                                entry.insert(sorted)
                            }
                        };
                        statistic(op.kind, sorted, interpolate)
                    } else {
                        statistic(op.kind, &values()?, interpolate)
                    };
                    summary.map_err(|e| {
                        e.details(
                            json!({"group":label,"statistic":op.alias,"count":partition.len()}),
                        )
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

fn statistic(
    kind: Statistic,
    x: &[f64],
    interpolate: impl Fn(f64, f64, f64, bool) -> VizResult<f64> + Copy,
) -> VizResult<f64> {
    use Statistic::*;
    let n = x.len() as f64;
    let answer = match kind {
        Count => n,
        Sum | Mean => {
            // Neumaier compensated summation, with a scaled mean when a
            // finite average has an unrepresentable intermediate sum.
            let total = compensated_sum(x.iter().copied());
            if kind == Sum {
                total
            } else {
                mean_from_total(x, total, n)
            }
        }
        Min | Max => unreachable!("extrema share a checked pair fold"),
        Q1 | Median | Q3 | Quantile(_) => quantile(x, kind.probability().unwrap(), interpolate)?,
        Sd | Se => unreachable!("sample deviations share their own accumulator"),
    };
    if !answer.is_finite() {
        return Err(Diagnostic::new("E_SUMMARY", "non-finite aggregate"));
    }
    Ok(answer)
}

fn compensated_sum(values: impl Iterator<Item = f64>) -> f64 {
    let mut total: f64 = 0.0;
    let mut correction = 0.0;
    for value in values {
        let next = total + value;
        correction += if total.abs() >= value.abs() {
            (total - next) + value
        } else {
            (value - next) + total
        };
        total = next;
    }
    total + correction
}

fn mean_from_total(values: &[f64], total: f64, n: f64) -> f64 {
    if total.is_finite() {
        total / n
    } else {
        compensated_sum(values.iter().map(|value| *value / n))
    }
}

#[derive(Clone, Copy)]
struct DeviationInput {
    norm: f64,
    scale: f64,
    squared: bool,
}

impl DeviationInput {
    fn from_values(values: &[f64]) -> VizResult<Self> {
        if values.len() < 2 {
            return Err(Diagnostic::new(
                "E_SUMMARY",
                "sample standard deviation requires two or more observations per group",
            ));
        }
        let first = values[0];
        if values[1..].iter().all(|&value| value == first) {
            return Ok(Self {
                norm: 0.0,
                scale: 1.0,
                squared: false,
            });
        }
        let n = values.len() as f64;
        let mean = mean_from_total(values, compensated_sum(values.iter().copied()), n);
        let norm = values
            .iter()
            .fold(0.0_f64, |acc, value| acc.hypot(value - mean));
        // Preserve the previous order on the ordinary path. The guarded
        // fallback delays subnormal rounding and avoids a rounded center
        // swallowing the variation within a narrow group.
        if norm.is_finite()
            && norm >= f64::MIN_POSITIVE * n
            && norm >= mean.abs() * (4.0 * f64::EPSILON)
        {
            return Ok(Self {
                norm,
                scale: 1.0,
                squared: false,
            });
        }

        let magnitude = values.iter().copied().map(f64::abs).fold(0.0, f64::max);
        // Dividing by a power of two avoids rounding normal mantissas.
        let scale =
            f64::from_bits(magnitude.to_bits() & 0x7ff0_0000_0000_0000).max(f64::MIN_POSITIVE);
        let origin = first / scale;
        let shifted = || values.iter().map(|value| *value / scale - origin);
        let center = compensated_sum(shifted()) / n;
        // The scaled deviations are bounded. Divide their squared norm
        // before taking a square root to avoid rounding tiny SE twice.
        let norm = compensated_sum(shifted().map(|value| {
            let difference = value - center;
            difference * difference
        }));
        Ok(Self {
            norm,
            scale,
            squared: true,
        })
    }

    fn finish(
        self,
        kind: Statistic,
        n: f64,
        compiled: Option<&CompiledSummary<'_>>,
    ) -> VizResult<f64> {
        let value = if let Some(compiled) = compiled {
            let (_, finalize) = match kind {
                Statistic::Sd => compiled.sample_sd,
                Statistic::Se => compiled.sample_se,
                _ => unreachable!("sample deviation finalizer"),
            };
            finalize(self.norm, n, self.squared)
        } else {
            stdlib::deviation_from_norm(kind, self.norm, n, self.squared)?
        };
        if !value.is_finite() || value < 0.0 {
            return Err(Diagnostic::new(
                "E_SUMMARY",
                "invalid sample deviation finalizer result",
            ));
        }
        // Scale only after the checked standard-error divisor, when the
        // sample SD could overflow but the requested SE is representable.
        let result = value * self.scale;
        if !result.is_finite() {
            return Err(Diagnostic::new("E_SUMMARY", "non-finite aggregate"));
        }
        Ok(result)
    }
}

/// Type-7 quantile over the shared ascending buffer for this group and column.
fn quantile(
    sorted: &[f64],
    probability: f64,
    interpolate: impl Fn(f64, f64, f64, bool) -> VizResult<f64>,
) -> VizResult<f64> {
    Statistic::quantile(probability)?;
    let last = sorted.len().checked_sub(1).ok_or_else(|| {
        Diagnostic::new("E_SUMMARY", "quantile requires at least one observation")
    })?;
    let position = last as f64 * probability;
    let lower = position.floor() as usize;
    let upper = position.ceil() as usize;
    let a = sorted[lower];
    if lower == upper {
        return Ok(a);
    }
    let b = sorted[upper];
    let opposite_sign = a.is_sign_negative() != b.is_sign_negative();
    let value = interpolate(a, b, position.fract(), opposite_sign)?;
    if !(a..=b).contains(&value) {
        return Err(Diagnostic::new(
            "E_SUMMARY",
            "type-7 interpolation result is outside the enclosing observations",
        ));
    }
    Ok(value)
}

/// Select projected line slots without changing order or moving a coordinate.
/// Missing-value ingestion and mark filters must have run before sampling.
pub fn minmax_sample_indices(points: &[Option<[f64; 3]>], budget: usize) -> VizResult<Vec<usize>> {
    sample_indices(points, None, budget)
}

/// Select the joint line and interval envelope. A retained slot always
/// preserves both the center and the bounds from that original observation.
pub fn minmax_sample_band_indices(
    points: &[Option<[f64; 3]>],
    bounds: &[Option<[f64; 2]>],
    budget: usize,
) -> VizResult<Vec<usize>> {
    sample_indices(points, Some(bounds), budget)
}

fn sample_indices(
    points: &[Option<[f64; 3]>],
    bounds: Option<&[Option<[f64; 2]>]>,
    budget: usize,
) -> VizResult<Vec<usize>> {
    if !(1..=webgpu::MAX_PAIRS).contains(&budget) || points.len() > MAX_SAMPLING_INPUT {
        return Err(Diagnostic::new(
            "E_SAMPLE",
            "input or sample budget exceeds the supported range",
        ));
    }
    if let Some(bounds) = bounds
        && bounds.len() != points.len()
    {
        return Err(Diagnostic::new(
            "E_UNCERTAINTY",
            "uncertainty slots must align with the line series",
        ));
    }
    let mut last_x = f64::NEG_INFINITY;
    for (slot, point) in points.iter().enumerate() {
        if let Some([x, y, _]) = point {
            if !x.is_finite() || !y.is_finite() || *x < last_x {
                return Err(Diagnostic::new(
                    "E_SAMPLE",
                    "sampling requires finite points and nondecreasing projected x",
                )
                .details(json!({"slot": slot})));
            }
            last_x = *x;
        }
        if let Some(bounds) = bounds {
            match (point, bounds[slot]) {
                (None, None) => (),
                (Some([_, y, _]), Some([lo, hi]))
                    if lo.is_finite() && hi.is_finite() && lo <= *y && *y <= hi => {}
                _ => {
                    return Err(Diagnostic::new(
                        "E_UNCERTAINTY",
                        "expected matching gaps and finite lower ≤ center ≤ upper",
                    )
                    .details(json!({"slot":slot})));
                }
            }
        }
    }
    if points.len() <= budget {
        return Ok((0..points.len()).collect());
    }

    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut start = 0;
    let mut visible_runs = Vec::new();
    let line = |slot: usize| {
        let y = points[slot].unwrap()[1];
        [y, y]
    };
    for run in points.chunk_by(|a, b| a.is_some() == b.is_some()) {
        let end = start + run.len();
        if run[0].is_some() {
            keep[start] = true;
            keep[end - 1] = true;
            keep_extrema(start..end, line, &mut keep);
            if let Some(bounds) = bounds {
                keep_extrema(start..end, |slot| bounds[slot].unwrap(), &mut keep);
                visible_runs.push(start..end);
            }
        } else {
            // Preserve a separator in every gap run and reuse the overall
            // endpoint as the separator for a trailing gap.
            keep[if end == points.len() { end - 1 } else { start }] = true;
        }
        start = end;
    }
    let mandatory = keep.iter().filter(|slot| **slot).count();
    let remaining = budget.checked_sub(mandatory).ok_or_else(|| {
        Diagnostic::new(
            "E_SAMPLE_BUDGET",
            "sample budget cannot preserve the segment endpoints, extrema and gaps",
        )
        .details(json!({"budget": budget, "minimum_slots": mandatory}))
    })?;

    let available: Vec<_> = points
        .iter()
        .enumerate()
        .filter_map(|(slot, point)| (point.is_some() && !keep[slot]).then_some(slot))
        .collect();
    if available.len() <= remaining {
        for slot in available {
            keep[slot] = true;
        }
    } else if let Some(bounds) = bounds {
        let buckets = remaining / 4;
        if buckets != 0 {
            let mut start = 0;
            let mut previous = 0;
            for run in visible_runs {
                let end = start + available[start..].partition_point(|&slot| slot < run.end);
                // Take the difference in the cumulative allocation. Use a
                // wide product because the same limits apply on Wasm32.
                let assigned = (end as u64 * buckets as u64 / available.len() as u64) as usize;
                keep_buckets(&available[start..end], assigned - previous, |slots| {
                    keep_extrema(slots.iter().copied(), line, &mut keep);
                    keep_extrema(
                        slots.iter().copied(),
                        |slot| bounds[slot].unwrap(),
                        &mut keep,
                    );
                });
                start = end;
                previous = assigned;
            }
        }
    } else {
        keep_buckets(&available, remaining / 2, |slots| {
            keep_extrema(slots.iter().copied(), line, &mut keep);
        });
    }
    Ok(keep
        .into_iter()
        .enumerate()
        .filter_map(|(slot, selected)| selected.then_some(slot))
        .collect())
}

fn keep_buckets(slots: &[usize], count: usize, mut keep: impl FnMut(&[usize])) {
    if count == 0 {
        return;
    }
    let width = slots.len() / count;
    let extra = slots.len() % count;
    let mut start = 0;
    for bucket in 0..count {
        let end = start + width + usize::from(bucket < extra);
        keep(&slots[start..end]);
        start = end;
    }
}

fn keep_extrema(
    mut slots: impl Iterator<Item = usize>,
    ordinates: impl Fn(usize) -> [f64; 2],
    keep: &mut [bool],
) {
    let Some(first) = slots.next() else { return };
    let mut low = first;
    let mut high = first;
    let [mut min, mut max] = ordinates(first);
    for slot in slots {
        let [lower, upper] = ordinates(slot);
        if lower < min {
            low = slot;
            min = lower;
        }
        if upper > max {
            high = slot;
            max = upper;
        }
    }
    keep[low] = true;
    keep[high] = true;
}
