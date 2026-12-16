//! Dataset-backed assertions over the checked chart projection and layout.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use viz_lang_compiler::{
    CHECKER, Diagnostic, Evidence, Fact, Kind, Missing, Program, VizResult, hash, prepare_table,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct VisualRule {
    pub chart: String,
    /// The compiler must find a WebGPU path for this fixture and meet
    /// every bound. These bytes are deterministic, unlike wall-clock limits.
    #[serde(default)]
    pub device: Option<viz_lang_compiler::DeviceRequirements>,
    pub rows: Vec<Value>,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default = "default_viewport")]
    pub viewport: [u32; 2],
    #[serde(default)]
    pub axes: Option<[String; 3]>,
    /// Each nonempty unit must occur in its corresponding axis label.
    #[serde(default)]
    pub units: Option<[String; 3]>,
    #[serde(default)]
    pub kind: Option<Kind>,
    #[serde(default)]
    pub missing: Option<Missing>,
    #[serde(default)]
    pub dropped_rows: Option<usize>,
    #[serde(default)]
    pub group_counts: Option<Vec<usize>>,
    #[serde(default)]
    pub expected_categories: Option<Vec<String>>,
    #[serde(default)]
    pub series_counts: BTreeMap<String, usize>,
    #[serde(default)]
    pub gaps: BTreeMap<String, Vec<usize>>,
    #[serde(default)]
    pub points: Vec<ExpectedPoint>,
    #[serde(default)]
    pub data_bounds: Option<[[f64; 2]; 3]>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_compact_rule_and_rejects_unknown_fields() {
        let rule: VisualRule = serde_json::from_value(json!({
            "chart":"sales", "rows":[{"x":1}], "series_counts":{"sales":1}
        }))
        .unwrap();
        assert_eq!(rule.viewport, [960, 560]);
        assert_eq!(rule.chart, "sales");
        assert!(
            serde_json::from_value::<VisualRule>(json!({
                "chart":"sales", "rows":[], "unexpected":true
            }))
            .is_err()
        );
    }

    #[test]
    fn rejects_nonfinite_values_and_negative_tolerance() {
        let mut rule: VisualRule = serde_json::from_value(json!({
            "chart":"sales", "rows":[], "series_counts":{"sales":1}
        }))
        .unwrap();
        rule.points.push(ExpectedPoint {
            series: "sales".into(),
            index: 0,
            value: [1., 2., 3.],
            tolerance: -1.,
        });
        assert!(!valid_numbers(&rule));
        rule.points[0].tolerance = 0.;
        rule.points[0].value[1] = f64::INFINITY;
        assert!(!valid_numbers(&rule));
    }
}
fn default_viewport() -> [u32; 2] {
    [960, 560]
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ExpectedPoint {
    pub series: String,
    pub index: usize,
    pub value: [f64; 3],
    #[serde(default)]
    pub tolerance: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct VisualEvidence {
    pub key: String,
    pub reused: bool,
    pub chart: String,
    pub dataset_hash: String,
    pub rows: usize,
    pub checks: usize,
}

fn mismatch<T: Serialize, U: Serialize>(name: &str, expected: T, actual: U) -> Diagnostic {
    Diagnostic::new("E_VISUAL", format!("visual requirement failed: {name}"))
        .details(json!({"name":name,"expected":expected,"actual":actual}))
}
fn finite(v: &Value) -> bool {
    match v {
        Value::Number(n) => n.as_f64().is_none_or(f64::is_finite),
        Value::Array(a) => a.iter().all(finite),
        Value::Object(o) => o.values().all(finite),
        _ => true,
    }
}
fn valid_numbers(rule: &VisualRule) -> bool {
    !rule.points.iter().any(|x| {
        !x.tolerance.is_finite() || x.tolerance < 0. || x.value.iter().any(|v| !v.is_finite())
    }) && !rule
        .data_bounds
        .is_some_and(|b| b.iter().flatten().any(|v| !v.is_finite()))
}

fn geometry_key() -> &'static str {
    use std::sync::LazyLock;
    static GEOMETRY: LazyLock<String> = LazyLock::new(|| {
        hash(&(
            include_str!("visual_rules.rs"),
            include_str!("../viz/src/input.rs"),
            include_str!("../viz/src/lib.rs"),
            include_str!("../viz/src/plane.rs"),
            include_str!("../viz/src/space.rs"),
        ))
    });
    GEOMETRY.as_str()
}

pub fn device_plan(
    p: &Program,
    facts: &BTreeMap<String, Fact>,
    rule: &VisualRule,
) -> VizResult<viz_lang_compiler::DevicePlan> {
    let k = viz_lang_compiler::gpu_kernel(p, facts, &rule.chart)?;
    let d = &p[&rule.chart];
    let frame = viz_runtime::input::Frame::json(d, &rule.rows)?;
    let batch = frame
        .pack(d, &k)
        .map_err(|e| Diagnostic::new("E_GPU_INPUT", e))?;
    k.plan(d, &batch.words, batch.labels.len(), true)
}
fn check_device(
    p: &Program,
    facts: &BTreeMap<String, Fact>,
    rule: &VisualRule,
    request: &viz_lang_compiler::DeviceRequirements,
) -> VizResult<()> {
    let plan = device_plan(p, facts, rule).map_err(|e| {
        Diagnostic::new("E_DEVICE_RULE", "fixture has no eligible GPU plan")
            .details(json!({"chart":rule.chart,"reason":e.message,"code":e.code}))
            .hint("Inspect the chart columns and compute policy with viz plan-db")
    })?;
    request.check(&plan)
}

fn unit_matches(axis: &str, unit: &str) -> bool {
    let axis = axis.trim();
    unit.is_empty()
        || axis == unit
        || axis.ends_with(&format!("({unit})"))
        || axis.ends_with(&format!("[{unit}]"))
        || axis.split_whitespace().next_back() == Some(unit)
}

/// Validate visual requirements, or reuse evidence keyed to the complete input identity.
pub fn check_rules(
    p: &Program,
    facts: &BTreeMap<String, Fact>,
    rules: &BTreeMap<String, VisualRule>,
    cache: &impl Evidence,
) -> VizResult<BTreeMap<String, VisualEvidence>> {
    let mut result = BTreeMap::new();
    for (name, rule) in rules {
        let fail = |n, e: Value, a: Value| mismatch(n, e, a).at(name);
        let Some(def) = p.get(&rule.chart) else {
            return Err(fail("chart", json!(rule.chart), Value::Null));
        };
        let Some(fact) = facts.get(&rule.chart) else {
            return Err(fail("chart fact", json!(rule.chart), Value::Null));
        };
        if rule.viewport.contains(&0) {
            return Err(fail(
                "viewport",
                json!("positive width and height"),
                json!(rule.viewport),
            ));
        }
        if !valid_numbers(rule) {
            return Err(fail(
                "finite numeric assertions",
                json!("finite values and nonnegative tolerances"),
                json!("nonfinite or negative"),
            ));
        }
        let assertions = usize::from(rule.axes.is_some())
            + usize::from(rule.units.is_some())
            + usize::from(rule.kind.is_some())
            + usize::from(rule.missing.is_some())
            + usize::from(rule.dropped_rows.is_some())
            + usize::from(rule.group_counts.is_some())
            + usize::from(rule.expected_categories.is_some())
            + rule.series_counts.len()
            + rule.gaps.len()
            + rule.points.len()
            + usize::from(rule.data_bounds.is_some())
            + usize::from(rule.device.is_some());
        if assertions == 0 {
            return Err(fail("assertions", json!(">= 1"), json!(0)));
        }
        if rule.rows.iter().any(|r| !finite(r)) {
            return Err(fail(
                "rows",
                json!("finite JSON numbers"),
                json!("nonfinite"),
            ));
        }
        let dataset_hash = hash(&("visual-dataset-1", &rule.rows, &rule.categories));
        let geometry = geometry_key();
        let key = hash(&("visual-rule-2", &*CHECKER, geometry, &fact.id, rule));
        let reused = cache.contains(&key)?;
        if !reused {
            if let Some(request) = &rule.device {
                check_device(p, facts, rule, request).map_err(|e| e.at(name))?;
            }
            let table = prepare_table(def, &rule.rows).map_err(|e| e.at(&rule.chart))?;
            let chart = viz_runtime::bind_table(p, &rule.chart, &table, rule.categories.clone())
                .map_err(|e| e.at(&rule.chart))?;
            let scene = chart
                .layout(rule.viewport[0] as f32, rule.viewport[1] as f32)
                .map_err(|e| e.at(&rule.chart))?;
            if let Some(v) = &rule.axes
                && &chart.axes != v
            {
                return Err(fail("axes", json!(v), json!(chart.axes)));
            }
            if let Some(v) = &rule.units {
                for (i, u) in v.iter().enumerate() {
                    if !unit_matches(&chart.axes[i], u) {
                        return Err(fail(
                            "axis unit",
                            json!({"axis":i,"unit":u}),
                            json!(chart.axes[i]),
                        ));
                    }
                }
            }
            if let Some(v) = rule.kind
                && chart.kind != v
            {
                return Err(fail("kind", json!(v), json!(chart.kind)));
            }
            if let Some(v) = rule.missing
                && let viz_lang_compiler::Body::Chart(plot) = &def.body
                && plot.missing != v
            {
                return Err(fail("missing", json!(v), json!(plot.missing)));
            }
            if let Some(v) = rule.dropped_rows
                && table.dropped != v
            {
                return Err(fail("dropped_rows", json!(v), json!(table.dropped)));
            }
            if let Some(v) = &rule.group_counts
                && &table.counts != v
            {
                return Err(fail("group_counts", json!(v), json!(table.counts)));
            }
            if let Some(v) = &rule.expected_categories
                && &chart.categories != v
            {
                return Err(fail("categories", json!(v), json!(chart.categories)));
            }
            for (series, expected) in &rule.series_counts {
                let Some(s) = chart.series.iter().find(|s| &s.name == series) else {
                    return Err(fail(
                        "series",
                        json!(series),
                        json!(chart.series.iter().map(|s| &s.name).collect::<Vec<_>>()),
                    ));
                };
                if s.points.len() != *expected {
                    return Err(fail(
                        "series_count",
                        json!({"series":series,"count":expected}),
                        json!(s.points.len()),
                    ));
                }
            }
            for (series, expected) in &rule.gaps {
                let Some(s) = chart.series.iter().find(|s| &s.name == series) else {
                    return Err(fail("series", json!(series), Value::Null));
                };
                let actual: Vec<_> = s
                    .points
                    .iter()
                    .enumerate()
                    .filter_map(|(i, p)| p.is_none().then_some(i))
                    .collect();
                if &actual != expected {
                    return Err(fail(
                        "gaps",
                        json!({"series":series,"indices":expected}),
                        json!(actual),
                    ));
                }
            }
            for point in &rule.points {
                let Some(s) = chart.series.iter().find(|s| s.name == point.series) else {
                    return Err(fail("point series", json!(point.series), Value::Null));
                };
                let Some(Some(actual)) = s.points.get(point.index) else {
                    return Err(fail(
                        "point",
                        json!({"series":point.series,"index":point.index,"value":point.value}),
                        Value::Null,
                    ));
                };
                if (0..3).any(|i| (actual[i] - point.value[i]).abs() > point.tolerance) {
                    return Err(fail(
                        "point",
                        json!({"series":point.series,"index":point.index,"value":point.value,"tolerance":point.tolerance}),
                        json!(actual),
                    ));
                }
            }
            if let Some(bounds) = rule.data_bounds
                && (0..3)
                    .any(|i| scene.ranges[i][0] < bounds[i][0] || scene.ranges[i][1] > bounds[i][1])
            {
                return Err(fail("data_bounds", json!(bounds), json!(scene.ranges)));
            }
        }
        result.insert(
            name.clone(),
            VisualEvidence {
                key,
                reused,
                chart: rule.chart.clone(),
                dataset_hash,
                rows: rule.rows.len(),
                checks: assertions,
            },
        );
    }
    Ok(result)
}
