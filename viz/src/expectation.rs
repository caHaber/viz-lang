//! Portable assertions over one checked reference chart and pinned JSON dataset.
use crate::{Chart, Scene};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use viz_lang_compiler::{
    Axis, Body, CHECKER, Def, Diagnostic, Kind, Program, Table, VizResult, hash,
};

pub mod context;
pub mod fields;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ExpectedPoint {
    pub series: String,
    pub index: usize,
    pub value: [f64; 3],
    #[serde(default)]
    pub tolerance: f64,
}

impl ExpectedPoint {
    pub fn valid(&self) -> bool {
        self.tolerance.is_finite()
            && self.tolerance >= 0.
            && self.value.iter().all(|v| v.is_finite())
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChartFrame {
    ChartXy,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CartesianRectangle {
    pub frame: ChartFrame,
    pub bounds: [[f64; 2]; 2],
}

impl CartesianRectangle {
    pub fn valid_fixed(&self) -> bool {
        self.bounds
            .iter()
            .all(|[lo, hi]| lo.is_finite() && hi.is_finite() && lo < hi)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CartesianSelection {
    pub series: String,
    pub rectangle: CartesianRectangle,
    /// Exact zero-based indices into the projected series, excluding gaps.
    pub slots: Vec<usize>,
}

impl CartesianSelection {
    pub fn valid(&self) -> bool {
        self.rectangle
            .bounds
            .iter()
            .all(|[lo, hi]| lo.is_finite() && hi.is_finite() && lo <= hi)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SceneFrame {
    CssPixels,
    WorldXyz,
}

impl SceneFrame {
    pub fn of(spatial: bool) -> Self {
        if spatial {
            Self::WorldXyz
        } else {
            Self::CssPixels
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct HitExtent {
    pub frame: SceneFrame,
    /// Inclusive bounds on CPU hit centers in scene coordinates.
    pub bounds: [[f64; 2]; 3],
}

impl HitExtent {
    pub fn valid(&self) -> bool {
        self.bounds
            .iter()
            .all(|[low, high]| low.is_finite() && high.is_finite() && low <= high)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct HitExtentCheck {
    pub viewport: [u32; 2],
    pub extent: HitExtent,
}

impl HitExtentCheck {
    fn valid(&self) -> bool {
        !self.viewport.contains(&0) && self.extent.valid()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ExpectedAxisRange {
    pub axis: Axis,
    pub range: [f64; 2],
    /// Absolute error allowed independently at each endpoint, in axis units.
    #[serde(default)]
    pub tolerance: f64,
}

impl ExpectedAxisRange {
    pub fn valid(&self) -> bool {
        self.tolerance.is_finite()
            && self.tolerance >= 0.
            && self.range.iter().all(|end| end.is_finite())
            && self.range[0] <= self.range[1]
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CameraFrame {
    WebgpuNdc,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct CameraHitExtent {
    pub frame: CameraFrame,
    /// Row-major world-to-clip matrix acting on column vectors [x, y, z, 1].
    pub world_to_clip: [[f64; 4]; 4],
    pub bounds: [[f64; 2]; 3],
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DatasetOrigin {
    Synthetic,
    External,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct DatasetProvenance {
    pub id: String,
    pub origin: DatasetOrigin,
    pub dataset_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LayoutCheck {
    pub viewport: [u32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_domains: Option<CartesianRectangle>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub axis_ranges: Vec<ExpectedAxisRange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_extent: Option<HitExtent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_hit_extent: Option<CameraHitExtent>,
}

impl LayoutCheck {
    fn valid(&self) -> bool {
        !self.viewport.contains(&0)
            && (self.fixed_domains.is_some()
                || !self.axis_ranges.is_empty()
                || self.hit_extent.is_some()
                || self.camera_hit_extent.is_some())
            && self
                .fixed_domains
                .as_ref()
                .is_none_or(CartesianRectangle::valid_fixed)
            && self.axis_ranges.iter().all(ExpectedAxisRange::valid)
            && self.hit_extent.as_ref().is_none_or(HitExtent::valid)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Expectations {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis_units: Option<[String; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retained_rows: Option<Vec<usize>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub series_counts: BTreeMap<String, usize>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub gaps: BTreeMap<String, Vec<usize>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<ExpectedPoint>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub selections: Vec<CartesianSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_extent: Option<HitExtentCheck>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<LayoutCheck>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<DatasetProvenance>,
}

impl Expectations {
    pub fn is_empty(&self) -> bool {
        self.axis_units.is_none()
            && self.retained_rows.is_none()
            && self.series_counts.is_empty()
            && self.gaps.is_empty()
            && self.points.is_empty()
            && self.selections.is_empty()
            && self.hit_extent.is_none()
            && self.layout.is_none()
            && self.provenance.is_none()
    }

    fn model(&self) -> Option<&'static str> {
        if self.provenance.is_some()
            || self
                .layout
                .as_ref()
                .is_some_and(|layout| layout.camera_hit_extent.is_some())
        {
            Some(EXTENDED_MODEL)
        } else if self.layout.is_some() {
            Some(LAYOUT_MODEL)
        } else {
            None
        }
    }

    fn check_pins(&self, fixture: &str, pinned_dataset: &str) -> VizResult<()> {
        if let Some(camera) = self
            .layout
            .as_ref()
            .and_then(|layout| layout.camera_hit_extent.as_ref())
        {
            validate_camera_extent(camera).map_err(|error| error.at(fixture))?;
        }
        if let Some(provenance) = &self.provenance {
            check_dataset_provenance(provenance, pinned_dataset)
                .map_err(|error| error.at(fixture))?;
        }
        Ok(())
    }

    fn check(&self, def: &Def, table: &Table, chart: &Chart, fixture: &str) -> VizResult<()> {
        let scene = if let Some(layout) = &self.layout {
            Some(fixture_layout(
                chart,
                layout.viewport,
                layout.fixed_domains.as_ref(),
                &def.name,
                fixture,
            )?)
        } else if let Some(hit) = &self.hit_extent {
            Some(fixture_layout(
                chart,
                hit.viewport,
                None,
                &def.name,
                fixture,
            )?)
        } else {
            None
        };
        let assertions = || {
            check_axis_units(def, self.axis_units.as_ref())?;
            check_retained_rows(table, self.retained_rows.as_deref())?;
            check_series(chart, &self.series_counts, &self.gaps, &self.points)?;
            if let (Some(scene), Some(layout)) = (&scene, &self.layout) {
                check_axis_ranges(scene, &layout.axis_ranges)?;
            }
            for selection in &self.selections {
                check_selection(chart, selection)?;
            }
            let hit = self
                .layout
                .as_ref()
                .and_then(|layout| layout.hit_extent.as_ref())
                .or_else(|| self.hit_extent.as_ref().map(|hit| &hit.extent));
            if let (Some(scene), Some(hit)) = (&scene, hit) {
                check_hit_extent(scene, hit)?;
            }
            if let (Some(scene), Some(camera)) = (
                &scene,
                self.layout
                    .as_ref()
                    .and_then(|layout| layout.camera_hit_extent.as_ref()),
            ) {
                check_camera_hit_extent(scene, camera)?;
            }
            Ok(())
        };
        assertions().map_err(|error: Diagnostic| error.at(fixture))
    }
}

fn mismatch(name: &str, expected: Value, actual: Value) -> Diagnostic {
    Diagnostic::new("E_VISUAL", format!("visual requirement failed: {name}"))
        .details(json!({"name":name,"expected":expected,"actual":actual}))
}

pub fn check_axis_units(def: &Def, expected: Option<&[String; 3]>) -> VizResult<()> {
    if let Some(expected) = expected
        && let Body::Chart(plot) = &def.body
        && plot.units.as_ref() != Some(expected)
    {
        return Err(mismatch("axis_units", json!(expected), json!(plot.units)));
    }
    Ok(())
}

pub fn check_retained_rows(table: &Table, expected: Option<&[usize]>) -> VizResult<()> {
    if let Some(expected) = expected
        && table.retained != expected
    {
        return Err(mismatch(
            "retained_rows",
            json!(expected),
            json!(table.retained),
        ));
    }
    Ok(())
}

pub fn check_series(
    chart: &Chart,
    series_counts: &BTreeMap<String, usize>,
    gaps: &BTreeMap<String, Vec<usize>>,
    points: &[ExpectedPoint],
) -> VizResult<()> {
    for (series, expected) in series_counts {
        let Some(s) = chart.series.iter().find(|s| &s.name == series) else {
            return Err(mismatch(
                "series",
                json!(series),
                json!(chart.series.iter().map(|s| &s.name).collect::<Vec<_>>()),
            ));
        };
        if s.points.len() != *expected {
            return Err(mismatch(
                "series_count",
                json!({"series":series,"count":expected}),
                json!(s.points.len()),
            ));
        }
    }
    for (series, expected) in gaps {
        let Some(s) = chart.series.iter().find(|s| &s.name == series) else {
            return Err(mismatch("series", json!(series), Value::Null));
        };
        let actual: Vec<_> = s
            .points
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.is_none().then_some(i))
            .collect();
        if &actual != expected {
            return Err(mismatch(
                "gaps",
                json!({"series":series,"indices":expected}),
                json!(actual),
            ));
        }
    }
    for point in points {
        let Some(s) = chart.series.iter().find(|s| s.name == point.series) else {
            return Err(mismatch("point series", json!(point.series), Value::Null));
        };
        let Some(Some(actual)) = s.points.get(point.index) else {
            return Err(mismatch(
                "point",
                json!({"series":point.series,"index":point.index,"value":point.value}),
                Value::Null,
            ));
        };
        if (0..3).any(|i| (actual[i] - point.value[i]).abs() > point.tolerance) {
            return Err(mismatch(
                "point",
                json!({"series":point.series,"index":point.index,"value":point.value,"tolerance":point.tolerance}),
                json!(actual),
            ));
        }
    }
    Ok(())
}

pub fn check_selection(chart: &Chart, selection: &CartesianSelection) -> VizResult<()> {
    if !matches!(chart.kind, Kind::Line | Kind::Area | Kind::Scatter)
        || !chart.categories.is_empty()
    {
        return Err(mismatch(
            "selection_chart",
            json!("numeric line, area or scatter"),
            json!(chart.kind),
        ));
    }
    let Some(series) = chart
        .series
        .iter()
        .find(|series| series.name == selection.series)
    else {
        return Err(mismatch(
            "selection_series",
            json!(selection.series),
            Value::Null,
        ));
    };
    let [x, y] = selection.rectangle.bounds;
    let actual: Vec<_> = series
        .points
        .iter()
        .enumerate()
        .filter_map(|(index, point)| {
            point
                .filter(|p| (x[0]..=x[1]).contains(&p[0]) && (y[0]..=y[1]).contains(&p[1]))
                .map(|_| index)
        })
        .collect();
    if actual != selection.slots {
        return Err(mismatch("selection_slots", json!(selection), json!(actual)));
    }
    Ok(())
}

/// Layout a fixture using the same chart-space domain and diagnostic in both lanes.
pub fn fixture_layout(
    chart: &Chart,
    viewport: [u32; 2],
    fixed: Option<&CartesianRectangle>,
    chart_name: &str,
    fixture: &str,
) -> VizResult<Scene> {
    let [width, height] = viewport.map(|value| value as f32);
    chart
        .layout_with_domains(width, height, fixed.map(|rect| rect.bounds))
        .map_err(|error| match fixed {
            Some(rect) => mismatch("fixed_domains", json!(rect), json!(error.message)).at(fixture),
            None => error.at(chart_name),
        })
}

pub fn check_axis_ranges(scene: &Scene, ranges: &[ExpectedAxisRange]) -> VizResult<()> {
    for expected in ranges {
        let actual = scene.ranges[expected.axis.index() as usize];
        if actual
            .iter()
            .zip(expected.range)
            .any(|(end, target)| !end.is_finite() || (end - target).abs() > expected.tolerance)
        {
            return Err(mismatch("axis_range", json!(expected), json!(actual)));
        }
    }
    Ok(())
}

pub fn check_hit_extent(scene: &Scene, extent: &HitExtent) -> VizResult<()> {
    let actual_frame = SceneFrame::of(scene.spatial);
    if actual_frame != extent.frame {
        return Err(mismatch(
            "hit_extent_frame",
            json!(extent.frame),
            json!(actual_frame),
        ));
    }
    if scene.hits.is_empty() {
        return Err(mismatch(
            "hit_extent",
            json!("at least one CPU hit center"),
            json!(0),
        ));
    }
    if let Some(hit) = scene.hits.iter().find(|hit| {
        hit.pos
            .iter()
            .zip(extent.bounds)
            .any(|(pos, [lo, hi])| !(lo..=hi).contains(&f64::from(*pos)))
    }) {
        return Err(mismatch(
            "hit_extent",
            json!(extent),
            json!({"series": hit.series, "slot": hit.index, "position": hit.pos}),
        ));
    }
    Ok(())
}

pub fn validate_camera_extent(extent: &CameraHitExtent) -> VizResult<()> {
    let clip = [[-1.0, 1.0], [-1.0, 1.0], [0.0, 1.0]];
    let valid = extent
        .bounds
        .iter()
        .all(|[lo, hi]| lo.is_finite() && hi.is_finite() && lo <= hi)
        && extent
            .bounds
            .iter()
            .zip(clip)
            .all(|([lo, hi], [min, max])| *lo >= min && *hi <= max)
        && invertible(extent.world_to_clip);
    if !valid {
        return Err(mismatch(
            "camera_hit_extent",
            json!("an invertible finite matrix and ordered bounds within WebGPU NDC"),
            json!("invalid camera assertion"),
        ));
    }
    Ok(())
}

fn invertible(mut matrix: [[f64; 4]; 4]) -> bool {
    for row in &mut matrix {
        if row.iter().any(|v| !v.is_finite()) {
            return false;
        }
        let scale = row.iter().map(|v| v.abs()).fold(0.0, f64::max);
        if scale == 0.0 {
            return false;
        }
        for v in row {
            *v /= scale;
        }
    }
    for col in 0..4 {
        let pivot = (col..4)
            .max_by(|&a, &b| matrix[a][col].abs().total_cmp(&matrix[b][col].abs()))
            .unwrap_or(col);
        if matrix[pivot][col].abs() < f64::EPSILON {
            return false;
        }
        matrix.swap(col, pivot);
        let row = matrix[col];
        for lower in &mut matrix[col + 1..] {
            let factor = lower[col] / row[col];
            for (value, pivot) in lower[col..].iter_mut().zip(&row[col..]) {
                *value -= factor * pivot;
            }
        }
    }
    true
}

pub fn check_camera_hit_extent(scene: &Scene, extent: &CameraHitExtent) -> VizResult<()> {
    if !scene.spatial || scene.hits.is_empty() {
        return Err(mismatch(
            "camera_hit_extent",
            json!("spatial scene with at least one CPU hit center"),
            json!({"frame":SceneFrame::of(scene.spatial),"hits":scene.hits.len()}),
        ));
    }
    for hit in &scene.hits {
        let world = [
            f64::from(hit.pos[0]),
            f64::from(hit.pos[1]),
            f64::from(hit.pos[2]),
            1.0,
        ];
        let [x, y, z, w] = extent
            .world_to_clip
            .map(|row| row.into_iter().zip(world).map(|(a, b)| a * b).sum::<f64>());
        if !w.is_finite() || w <= 0.0 {
            return Err(mismatch(
                "camera_clip_w",
                json!("finite positive clip w"),
                json!({"slot": hit.index, "series":hit.series, "w":w}),
            ));
        }
        let ndc = [x / w, y / w, z / w];
        if ndc
            .iter()
            .zip(extent.bounds)
            .any(|(value, [lo, hi])| !(lo..=hi).contains(value))
        {
            return Err(mismatch(
                "camera_hit_extent",
                json!(extent),
                json!({"slot":hit.index,"series":hit.series,"ndc":ndc}),
            ));
        }
    }
    Ok(())
}

pub fn valid_provenance_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
}

pub fn visual_dataset_hash(rows: &[Value], categories: &[String]) -> String {
    hash(&("visual-dataset-1", rows, categories))
}

pub fn check_dataset_provenance(
    provenance: &DatasetProvenance,
    dataset_hash: &str,
) -> VizResult<()> {
    if !valid_provenance_id(&provenance.id) {
        return Err(mismatch(
            "dataset_provenance_id",
            json!("named dataset ID"),
            json!("invalid ID"),
        ));
    }
    if provenance.dataset_hash != dataset_hash {
        return Err(mismatch(
            "dataset_provenance_hash",
            json!(provenance.dataset_hash),
            json!(dataset_hash),
        ));
    }
    Ok(())
}

const FORMAT: &str = "viz-lang:fixture-review@1";
const DATA_FORMAT: &str = "viz-lang-data-1";
const LAYOUT_MODEL: &str = "viz-lang:reference-layout-fixture@1";
const EXTENDED_MODEL: &str = "viz-lang:reference-layout-fixture@2";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewFixture {
    pub name: String,
    pub rule_id: String,
    /// Absent on older packets that can be reviewed but cannot be transferred.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_id: Option<String>,
    pub expected: Expectations,
    pub native_only: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnavailableFixture {
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FixtureReview {
    pub format: String,
    pub checker: String,
    pub chart: String,
    pub data_id: String,
    pub review_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout_model: Option<String>,
    pub fixtures: Vec<ReviewFixture>,
    pub unavailable: Vec<UnavailableFixture>,
}

impl FixtureReview {
    pub fn new(
        chart: &str,
        data_id: &str,
        fixtures: Vec<ReviewFixture>,
        unavailable: Vec<UnavailableFixture>,
    ) -> Self {
        let layout_model = Self::required_model(&fixtures).map(str::to_owned);
        let mut packet = Self {
            format: FORMAT.into(),
            checker: CHECKER.clone(),
            chart: chart.into(),
            data_id: data_id.into(),
            review_id: String::new(),
            layout_model,
            fixtures,
            unavailable,
        };
        packet.review_id = packet.identity();
        packet
    }

    fn required_model(fixtures: &[ReviewFixture]) -> Option<&'static str> {
        if fixtures
            .iter()
            .any(|fixture| fixture.expected.model() == Some(EXTENDED_MODEL))
        {
            Some(EXTENDED_MODEL)
        } else if fixtures
            .iter()
            .any(|fixture| fixture.expected.model() == Some(LAYOUT_MODEL))
        {
            Some(LAYOUT_MODEL)
        } else {
            None
        }
    }

    fn identity(&self) -> String {
        let content = (
            &self.format,
            &self.checker,
            &self.chart,
            &self.data_id,
            &self.fixtures,
            &self.unavailable,
        );
        if let Some(model) = &self.layout_model {
            hash(&(model, content))
        } else {
            hash(&content)
        }
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewStatus {
    Passed,
    Failed,
}

#[derive(Debug, Serialize)]
pub struct FixtureResult {
    pub name: String,
    pub rule_id: String,
    pub status: ReviewStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostic: Option<Diagnostic>,
}

#[derive(Debug, Serialize)]
pub struct ReviewReport {
    pub scope: &'static str,
    pub review_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub layout_model: Option<String>,
    pub fixtures: Vec<FixtureResult>,
}

/// Check only the portable subset, on the exact Studio JSON input. The caller
/// supplies a checked program and owns the base/candidate revision distinction.
pub fn review(
    program: &Program,
    name: &str,
    input_json: &str,
    packet: &FixtureReview,
) -> VizResult<ReviewReport> {
    let invalid = |message| Diagnostic::new("E_FIXTURE_REVIEW", message).at(name);
    if packet.format != FORMAT
        || packet.checker != *CHECKER
        || packet.chart != name
        || packet.review_id != packet.identity()
    {
        return Err(invalid("fixture review identity, chart or checker differs"));
    }
    if packet.layout_model.as_deref() != FixtureReview::required_model(&packet.fixtures) {
        return Err(invalid("unsupported portable fixture layout model"));
    }
    let (format, rows, categories): (String, Vec<Value>, Vec<String>) =
        serde_json::from_str(input_json)
            .map_err(|_| invalid("expected pinned Studio JSON input"))?;
    if format != DATA_FORMAT || dataset_id(&rows, &categories) != packet.data_id {
        return Err(invalid("fixture review dataset differs"));
    }
    let mut names = BTreeSet::new();
    for fixture in &packet.fixtures {
        if !names.insert(&fixture.name)
            || fixture.expected.is_empty()
            || !fixture.expected.points.iter().all(ExpectedPoint::valid)
            || !fixture
                .expected
                .selections
                .iter()
                .all(CartesianSelection::valid)
            || !fixture
                .expected
                .hit_extent
                .as_ref()
                .is_none_or(HitExtentCheck::valid)
            || !fixture
                .expected
                .layout
                .as_ref()
                .is_none_or(LayoutCheck::valid)
            || (fixture.expected.hit_extent.is_some() && fixture.expected.layout.is_some())
        {
            return Err(invalid("invalid or repeated portable fixture"));
        }
    }
    let Some(def) = program
        .get(name)
        .filter(|def| matches!(def.body, Body::Chart(_)))
    else {
        return Err(invalid("fixture review chart is absent"));
    };
    let pinned_dataset = packet
        .fixtures
        .iter()
        .any(|fixture| fixture.expected.provenance.is_some())
        .then(|| visual_dataset_hash(&rows, &categories));
    let projected = std::cell::OnceCell::new();
    let mut fixtures = Vec::with_capacity(packet.fixtures.len());
    for fixture in &packet.fixtures {
        let result = fixture
            .expected
            .check_pins(&fixture.name, pinned_dataset.as_deref().unwrap_or(""))
            .and_then(|()| {
                let projected = projected.get_or_init(|| {
                    let table = crate::prepare_table(def, &rows)?;
                    let chart = crate::bind_table(program, name, &table, categories.clone())?;
                    Ok((table, chart))
                });
                match projected {
                    Ok((table, chart)) => fixture.expected.check(def, table, chart, &fixture.name),
                    Err(error) => Err(Diagnostic::clone(error).at(
                        if fixture.expected.hit_extent.is_some()
                            || fixture.expected.layout.is_some()
                        {
                            name
                        } else {
                            &fixture.name
                        },
                    )),
                }
            });
        fixtures.push(FixtureResult {
            name: fixture.name.clone(),
            rule_id: fixture.rule_id.clone(),
            status: if result.is_ok() {
                ReviewStatus::Passed
            } else {
                ReviewStatus::Failed
            },
            diagnostic: result.err(),
        });
    }
    Ok(ReviewReport {
        scope: "finite_reference_subset",
        review_id: packet.review_id.clone(),
        layout_model: packet.layout_model.clone(),
        fixtures,
    })
}

pub fn dataset_id(rows: &[Value], categories: &[String]) -> String {
    hash(&(DATA_FORMAT, rows, categories))
}
