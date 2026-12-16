//! Dataset-backed assertions over the checked chart projection and layout.
mod image;
pub use image::{MAX_PNG_BYTES, PixelComparison, PixelEvidence, compare_pngs};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use viz_lang_compiler::{
    CHECKER, Diagnostic, Evidence, Fact, Kind, Missing, Program, VizResult, hash,
};
use viz_runtime::expectation::{self, valid_provenance_id};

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
    /// Assert the printed unit token in each axis label. Empty entries skip that axis.
    #[serde(default)]
    pub units: Option<[String; 3]>,
    /// Assert the chart's declared unit tokens in axis order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis_units: Option<[String; 3]>,
    #[serde(default)]
    pub kind: Option<Kind>,
    #[serde(default)]
    pub missing: Option<Missing>,
    #[serde(default)]
    pub dropped_rows: Option<usize>,
    /// Exact zero-based source positions retained by missing policy, before
    /// grouping or mark filtering.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retained_rows: Option<Vec<usize>>,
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
    /// The layout's reported domain, in chart coordinates for this viewport.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub axis_ranges: Vec<ExpectedAxisRange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selections: Vec<CartesianSelection>,
    /// Fixed domains for a numeric scatter. Layout refuses points outside them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_domains: Option<CartesianRectangle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_extent: Option<HitExtent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_hit_extent: Option<CameraHitExtent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<DatasetProvenance>,
}

impl VisualRule {
    /// Canonical serialized identity of all fixture inputs and assertions.
    pub fn identity(&self) -> String {
        hash(self)
    }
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
        let serialized = serde_json::to_value(rule).unwrap();
        assert!(serialized.get("axis_units").is_none());
        assert!(serialized.get("retained_rows").is_none());
        assert!(serialized.get("axis_ranges").is_none());
        assert!(serialized.get("selections").is_none());
        assert!(serialized.get("fixed_domains").is_none());
        assert!(serialized.get("hit_extent").is_none());
        assert!(
            serde_json::from_value::<VisualRule>(json!({
                "chart":"sales", "rows":[], "unexpected":true
            }))
            .is_err()
        );
    }

    #[test]
    fn explicit_unit_fixtures_check_declared_tokens() {
        let source = r#"chart size(x:f64,y:f64) {
            axes "Width", "Height"; units "cm", "cm"; missing reject; scatter(x,y);
        }"#;
        let rule = serde_json::from_value(json!({
            "chart": "size", "rows": [[2.0, 4.0]], "axis_units": ["cm", "cm", ""]
        }))
        .unwrap();
        let rules = BTreeMap::from([("centimeters".into(), rule)]);
        let program = viz_lang_compiler::parse(source).unwrap();
        let checked = viz_lang_compiler::verify(&program).unwrap();
        assert_eq!(
            check_rules(&program, &checked.facts, &rules, &()).unwrap()["centimeters"].checks,
            1
        );

        let changed = viz_lang_compiler::parse(
            &source.replace(r#"units "cm", "cm";"#, r#"units "m", "cm";"#),
        )
        .unwrap();
        let checked = viz_lang_compiler::verify(&changed).unwrap();
        let error = check_rules(&changed, &checked.facts, &rules, &()).unwrap_err();
        assert_eq!(error.code, "E_VISUAL");
        assert_eq!(error.details.unwrap()["name"], "axis_units");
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
        rule.points.clear();
        rule.axis_ranges.push(ExpectedAxisRange {
            axis: viz_lang_compiler::Axis::X,
            range: [4., 0.],
            tolerance: 0.,
        });
        assert!(!valid_numbers(&rule));
        rule.axis_ranges[0].range = [0., 4.];
        rule.axis_ranges[0].tolerance = f64::INFINITY;
        assert!(!valid_numbers(&rule));
    }
}
fn default_viewport() -> [u32; 2] {
    [960, 560]
}

pub use viz_runtime::expectation::ExpectedPoint;

pub use expectation::{
    CartesianRectangle, CartesianSelection, ChartFrame, ExpectedAxisRange, HitExtent, SceneFrame,
};

pub use expectation::{
    CameraFrame, CameraHitExtent, DatasetOrigin, DatasetProvenance, visual_dataset_hash,
};

#[derive(Debug, Clone, Serialize)]
pub struct VisualEvidence {
    /// These checks apply to the supplied dataset and viewport.
    pub scope: &'static str,
    pub key: String,
    pub reused: bool,
    pub chart: String,
    pub viewport: [u32; 2],
    pub scene_frame: SceneFrame,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera_frame: Option<CameraFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provenance: Option<DatasetProvenance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout_helper: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub layout_helpers: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub data_helpers: BTreeMap<String, String>,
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
    rule.points.iter().all(ExpectedPoint::valid)
        && !rule
            .data_bounds
            .is_some_and(|b| b.iter().flatten().any(|v| !v.is_finite()))
        && rule.axis_ranges.iter().all(ExpectedAxisRange::valid)
        && rule.selections.iter().all(CartesianSelection::valid)
        && rule
            .fixed_domains
            .as_ref()
            .is_none_or(CartesianRectangle::valid_fixed)
        && rule.hit_extent.as_ref().is_none_or(HitExtent::valid)
}

pub(crate) fn assertions(rule: Option<&VisualRule>) -> BTreeMap<String, Value> {
    let Some(rule) = rule else {
        return BTreeMap::new();
    };
    let VisualRule {
        chart: _,
        rows: _,
        categories: _,
        viewport: _,
        device,
        axes,
        units,
        axis_units,
        kind,
        missing,
        dropped_rows,
        retained_rows,
        group_counts,
        expected_categories,
        series_counts,
        gaps,
        points,
        data_bounds,
        axis_ranges,
        selections,
        fixed_domains,
        hit_extent,
        camera_hit_extent,
        provenance,
    } = rule;
    // Empty default collections assert nothing. An explicitly supplied empty
    // retained_rows or expected_categories still asserts an exact empty list.
    [
        ("device", json!(device)),
        ("axes", json!(axes)),
        ("units", json!(units)),
        ("axis_units", json!(axis_units)),
        ("kind", json!(kind)),
        ("missing", json!(missing)),
        ("dropped_rows", json!(dropped_rows)),
        ("retained_rows", json!(retained_rows)),
        ("group_counts", json!(group_counts)),
        ("expected_categories", json!(expected_categories)),
        (
            "series_counts",
            json!((!series_counts.is_empty()).then_some(series_counts)),
        ),
        ("gaps", json!((!gaps.is_empty()).then_some(gaps))),
        ("points", json!((!points.is_empty()).then_some(points))),
        ("data_bounds", json!(data_bounds)),
        (
            "axis_ranges",
            json!((!axis_ranges.is_empty()).then_some(axis_ranges)),
        ),
        (
            "selections",
            json!((!selections.is_empty()).then_some(selections)),
        ),
        ("fixed_domains", json!(fixed_domains)),
        ("hit_extent", json!(hit_extent)),
        ("camera_hit_extent", json!(camera_hit_extent)),
        ("provenance", json!(provenance)),
    ]
    .into_iter()
    .filter(|(_, value)| !value.is_null())
    .map(|(name, value)| (name.into(), value))
    .collect()
}

impl VisualRule {
    /// Preserve every fixture assertion except the numeric leaves exposed by
    /// the editor. Dataset identity and field values have separate guards.
    pub(crate) fn context_id(&self) -> String {
        let mut fixed = assertions(Some(self));
        for group in ["points", "selections", "axis_ranges", "hit_extent"] {
            fixed.remove(group);
        }
        hash(&(
            "viz-lang:assertion-context@1",
            &self.chart,
            self.viewport,
            fixed,
            expectation::fields::structure_id(&self.portable_expectations()),
        ))
    }

    pub(crate) fn portable_expectations(&self) -> expectation::Expectations {
        expectation::Expectations {
            axis_units: self.axis_units.clone(),
            retained_rows: self.retained_rows.clone(),
            series_counts: self.series_counts.clone(),
            gaps: self.gaps.clone(),
            points: self.points.clone(),
            selections: self.selections.clone(),
            layout: (self.fixed_domains.is_some()
                || !self.axis_ranges.is_empty()
                || self.hit_extent.is_some()
                || self.camera_hit_extent.is_some())
            .then(|| expectation::LayoutCheck {
                viewport: self.viewport,
                fixed_domains: self.fixed_domains.clone(),
                axis_ranges: self.axis_ranges.clone(),
                hit_extent: self.hit_extent.clone(),
                camera_hit_extent: self.camera_hit_extent.clone(),
            }),
            hit_extent: None,
            provenance: self.provenance.clone(),
        }
    }
}

/// Export portable expectations for one chart and the already selected data.
/// Native-only checks and inapplicable datasets carry no assertion values.
pub fn fixture_review(
    rules: &BTreeMap<String, VisualRule>,
    chart: &str,
    data_id: &str,
    json_input: bool,
) -> Option<expectation::FixtureReview> {
    let mut fixtures = Vec::new();
    let mut unavailable = Vec::new();
    for (name, rule) in rules.iter().filter(|(_, rule)| rule.chart == chart) {
        let expected = rule.portable_expectations();
        let reason = if !json_input {
            Some("non_json_input")
        } else if expectation::dataset_id(&rule.rows, &rule.categories) != data_id {
            Some("different_dataset")
        } else if expected.is_empty() {
            Some("native_only")
        } else {
            None
        };
        if let Some(reason) = reason {
            unavailable.push(expectation::UnavailableFixture {
                name: name.clone(),
                reason: reason.into(),
            });
            continue;
        }
        let native_only = [
            ("axes", rule.axes.is_some()),
            ("units", rule.units.is_some()),
            ("kind", rule.kind.is_some()),
            ("missing", rule.missing.is_some()),
            ("dropped_rows", rule.dropped_rows.is_some()),
            ("group_counts", rule.group_counts.is_some()),
            ("expected_categories", rule.expected_categories.is_some()),
            ("data_bounds", rule.data_bounds.is_some()),
            ("device", rule.device.is_some()),
        ]
        .into_iter()
        .filter(|(_, present)| *present)
        .map(|(name, _)| name.into())
        .collect();
        fixtures.push(expectation::ReviewFixture {
            name: name.clone(),
            rule_id: rule.identity(),
            context_id: Some(rule.context_id()),
            expected,
            native_only,
        });
    }
    (!fixtures.is_empty() || !unavailable.is_empty())
        .then(|| expectation::FixtureReview::new(chart, data_id, fixtures, unavailable))
}

fn geometry_key() -> &'static str {
    use std::sync::LazyLock;
    static GEOMETRY: LazyLock<String> = LazyLock::new(|| {
        hash(&(
            include_str!("visual_rules.rs"),
            include_str!("../viz/src/input.rs"),
            include_str!("../viz/src/expectation.rs"),
            include_str!("../viz/src/lib.rs"),
            include_str!("../viz/src/reference_summary.rs"),
            include_str!("../viz/src/plane.rs"),
            include_str!("../viz/src/plane/diagram.rs"),
            include_str!("../viz/src/plane/diagram/layers.rs"),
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
    rules
        .iter()
        .map(|(name, rule)| Ok((name.clone(), check_rule(p, facts, name, rule, cache)?)))
        .collect()
}

pub(crate) fn check_rule(
    p: &Program,
    facts: &BTreeMap<String, Fact>,
    name: &str,
    rule: &VisualRule,
    cache: &impl Evidence,
) -> VizResult<VisualEvidence> {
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
            json!(
                "finite values, ordered bounds, increasing fixed domains and nonnegative tolerances"
            ),
            json!("invalid numeric assertion"),
        ));
    }
    if let Some(camera) = &rule.camera_hit_extent {
        expectation::validate_camera_extent(camera).map_err(|error| error.at(name))?;
    }
    let assertions = usize::from(rule.axes.is_some())
        + usize::from(rule.units.is_some())
        + usize::from(rule.axis_units.is_some())
        + usize::from(rule.kind.is_some())
        + usize::from(rule.missing.is_some())
        + usize::from(rule.dropped_rows.is_some())
        + usize::from(rule.retained_rows.is_some())
        + usize::from(rule.group_counts.is_some())
        + usize::from(rule.expected_categories.is_some())
        + rule.series_counts.len()
        + rule.gaps.len()
        + rule.points.len()
        + usize::from(rule.data_bounds.is_some())
        + rule.axis_ranges.len()
        + rule.selections.len()
        + usize::from(rule.fixed_domains.is_some())
        + usize::from(rule.hit_extent.is_some())
        + usize::from(rule.camera_hit_extent.is_some())
        + usize::from(rule.provenance.is_some())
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
    let dataset_hash = visual_dataset_hash(&rule.rows, &rule.categories);
    if let Some(provenance) = &rule.provenance {
        expectation::check_dataset_provenance(provenance, &dataset_hash)
            .map_err(|error| error.at(name))?;
    }
    let geometry = geometry_key();
    let layout_helper = match &def.body {
        viz_lang_compiler::Body::Chart(plot) if plot.kind.uses_cartesian_ticks() => {
            Some(viz_runtime::cartesian_tick_layout_id())
        }
        _ => None,
    };
    let layout_helpers = match &def.body {
        viz_lang_compiler::Body::Chart(plot) => viz_runtime::reference_layout_helpers(plot.kind),
        _ => BTreeMap::new(),
    };
    let data_helpers = match &def.body {
        viz_lang_compiler::Body::Chart(plot) => {
            viz_lang_compiler::stdlib::reference_data_helpers(plot)?
        }
        _ => BTreeMap::new(),
    };
    let key = hash(&(
        "visual-rule-5",
        &*CHECKER,
        geometry,
        &fact.id,
        &layout_helpers,
        &data_helpers,
        rule,
    ));
    let reused = cache.contains(&key)?;
    let scene_frame = SceneFrame::of(
        matches!(&def.body, viz_lang_compiler::Body::Chart(plot) if plot.kind.spatial()),
    );
    if !reused {
        if let Some(request) = &rule.device {
            check_device(p, facts, rule, request).map_err(|e| e.at(name))?;
        }
        let table = viz_runtime::prepare_table(def, &rule.rows).map_err(|e| e.at(&rule.chart))?;
        let chart = viz_runtime::bind_table(p, &rule.chart, &table, rule.categories.clone())
            .map_err(|e| e.at(&rule.chart))?;
        let scene = expectation::fixture_layout(
            &chart,
            rule.viewport,
            rule.fixed_domains.as_ref(),
            &rule.chart,
            name,
        )?;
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
        expectation::check_axis_units(def, rule.axis_units.as_ref()).map_err(|e| e.at(name))?;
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
        expectation::check_retained_rows(&table, rule.retained_rows.as_deref())
            .map_err(|e| e.at(name))?;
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
        expectation::check_series(&chart, &rule.series_counts, &rule.gaps, &rule.points)
            .map_err(|e| e.at(name))?;
        if let Some(bounds) = rule.data_bounds
            && (0..3)
                .any(|i| scene.ranges[i][0] < bounds[i][0] || scene.ranges[i][1] > bounds[i][1])
        {
            return Err(fail("data_bounds", json!(bounds), json!(scene.ranges)));
        }
        expectation::check_axis_ranges(&scene, &rule.axis_ranges).map_err(|e| e.at(name))?;
        for selection in &rule.selections {
            expectation::check_selection(&chart, selection).map_err(|e| e.at(name))?;
        }
        if let Some(extent) = &rule.hit_extent {
            expectation::check_hit_extent(&scene, extent).map_err(|e| e.at(name))?;
        }
        if let Some(extent) = &rule.camera_hit_extent {
            expectation::check_camera_hit_extent(&scene, extent).map_err(|e| e.at(name))?;
        }
    }
    Ok(VisualEvidence {
        scope: "finite_fixture",
        key,
        reused,
        chart: rule.chart.clone(),
        viewport: rule.viewport,
        scene_frame,
        camera_frame: rule.camera_hit_extent.as_ref().map(|camera| camera.frame),
        provenance: rule.provenance.clone(),
        layout_helper: layout_helper.map(str::to_owned),
        layout_helpers,
        data_helpers,
        dataset_hash,
        rows: rule.rows.len(),
        checks: assertions,
    })
}
