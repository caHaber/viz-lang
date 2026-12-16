//! Pair materialized scatter charts by explicit source keys. Each chart
//! projects its own table. A dropped or filtered row never shifts a match.
use crate::{Chart, bind_table, prepare_table};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use viz_lang_compiler::{Body, Diagnostic, Kind, Program, Report, VizResult, hash};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Side {
    pub chart: String,
    pub key: String,
    pub group: Option<String>,
    pub rows: Vec<Value>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub left: Side,
    pub right: Side,
    pub shared: [bool; 2],
}

#[derive(Debug, Serialize)]
pub struct PlotSide {
    pub name: String,
    pub id: String,
    pub data_id: String,
    pub model: Chart,
    pub units: [String; 2],
    pub domains: [[f64; 2]; 2],
    pub keys: Vec<String>,
    pub groups: Vec<String>,
    pub retained: Vec<usize>,
    pub peer: Vec<Option<usize>>,
}

#[derive(Debug, Serialize)]
pub struct Comparison {
    pub left: PlotSide,
    pub right: PlotSide,
    pub matched: usize,
    pub only_left: usize,
    pub only_right: usize,
    pub categories: BTreeSet<String>,
    pub shared: [bool; 2],
    pub projection: &'static str,
}

fn bad(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_COMPARE", message)
}

impl PlotSide {
    fn new(program: &Program, report: &Report, input: &Side) -> VizResult<Self> {
        let name = &input.chart;
        let def = program
            .get(name)
            .ok_or_else(|| bad("unknown comparison chart").at(name))?;
        let Body::Chart(plot) = &def.body else {
            return Err(bad("expected a chart").at(name));
        };
        if plot.kind != Kind::Scatter
            || plot.marks.len() != 1
            || plot.summary.is_some()
            || plot.gpu
            || plot.performance.is_some()
        {
            return Err(bad("comparison requires one ungrouped reference scatter series per chart").at(name)
                .hint("Use materialized reference charts for keyed comparison. Keep resident GPU charts in their linked views."));
        }
        let units = plot
            .units
            .as_ref()
            .ok_or_else(|| bad("declare the two output units on each comparison chart").at(name))?;
        let table = prepare_table(def, &input.rows)?;
        let mut distinct = BTreeSet::new();
        let mut keys = Vec::with_capacity(table.retained.len());
        let mut groups = Vec::with_capacity(table.retained.len());
        let mut retained = table.retained.iter().copied().peekable();
        // Keys must also be unique on dropped rows. Otherwise changing the
        // missing policy might silently change which record a key selects.
        for (i, row) in input.rows.iter().enumerate() {
            let column = |key: &str| {
                row.get(key)
                    .and_then(Value::as_str)
                    .filter(|v| !v.trim().is_empty() && v.len() <= 256)
                    .ok_or_else(|| {
                        bad("comparison keys and groups must be nonempty strings up to 256 bytes")
                            .at(name)
                            .details(json!({"row":i,"column":key}))
                    })
            };
            let key = column(&input.key)?;
            if !distinct.insert(key) {
                return Err(bad("duplicate comparison key")
                    .at(name)
                    .details(json!({"row":i,"column":input.key})));
            }
            let group = input
                .group
                .as_deref()
                .map(column)
                .transpose()?
                .unwrap_or("All records");
            if retained.next_if_eq(&i).is_some() {
                keys.push(key.to_owned());
                groups.push(group.to_owned());
            }
        }
        let model = bind_table(program, name, &table, Vec::new())?;
        let mut domains = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
        for p in model.series[0].points.iter().flatten() {
            for axis in 0..2 {
                domains[axis][0] = domains[axis][0].min(p[axis]);
                domains[axis][1] = domains[axis][1].max(p[axis]);
            }
        }
        Ok(Self {
            name: name.clone(),
            id: report.facts[name].id.clone(),
            data_id: hash(&("viz-comparison-table-1", input)),
            model,
            units: [units[0].clone(), units[1].clone()],
            domains,
            groups,
            retained: table.retained,
            peer: vec![None; keys.len()],
            keys,
        })
    }

    fn visible(&self) -> impl Iterator<Item = usize> + '_ {
        self.model.series[0]
            .points
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.map(|_| i))
    }
}

/// Compare a previously checked program and its report. The units are
/// declarations on the outputs. Matching them performs no conversion.
pub fn compare(program: &Program, report: &Report, spec: &Spec) -> VizResult<Comparison> {
    if spec.left.rows.len().saturating_add(spec.right.rows.len()) > 50_000 {
        return Err(Diagnostic::new(
            "E_LIMIT",
            "comparison supports 50,000 input records across the two tables",
        ));
    }
    if spec.left.group.is_some() != spec.right.group.is_some() {
        return Err(bad("set a group column for both sides or neither"));
    }
    let mut left = PlotSide::new(program, report, &spec.left)?;
    let mut right = PlotSide::new(program, report, &spec.right)?;
    for axis in 0..2 {
        if spec.shared[axis] {
            if left.units[axis] != right.units[axis] {
                return Err(Diagnostic::new("E_COMPARE_UNIT","shared scales require identical declared units")
                    .details(json!({"axis":(["x","y"][axis]),"left":left.units[axis],"right":right.units[axis]})));
            }
            let [a, b] = left.domains[axis];
            let [c, d] = right.domains[axis];
            let both = [a.min(c), b.max(d)];
            left.domains[axis] = both;
            right.domains[axis] = both;
        }
        for side in [&mut left, &mut right] {
            let [lo, hi] = side.domains[axis];
            if lo > hi {
                return Err(bad("no observations for a comparison scale").at(&side.name));
            }
            let pad = hi * 0.04 - lo * 0.04;
            side.domains[axis] =
                crate::plane::nonempty([(lo - pad).max(f64::MIN), (hi + pad).min(f64::MAX)]);
        }
    }
    let mut categories = BTreeSet::new();
    let indices: BTreeMap<_, _> = right.visible().map(|i| (&right.keys[i], i)).collect();
    let mut matched = 0;
    for (i, p) in left.model.series[0].points.iter().enumerate() {
        if p.is_none() {
            continue;
        }
        categories.insert(left.groups[i].clone());
        if let Some(&j) = indices.get(&left.keys[i]) {
            if left.groups[i] != right.groups[j] {
                return Err(
                    bad("matched observations disagree on category").details(json!({
                        "left_row":left.retained[i],"right_row":right.retained[j]
                    })),
                );
            }
            left.peer[i] = Some(j);
            right.peer[j] = Some(i);
            matched += 1;
        }
    }
    categories.extend(right.visible().map(|i| right.groups[i].clone()));
    let only_left = left.visible().count() - matched;
    let only_right = indices.len() - matched;
    Ok(Comparison {
        left,
        right,
        matched,
        only_left,
        only_right,
        categories,
        shared: spec.shared,
        projection: "reference_f64",
    })
}
