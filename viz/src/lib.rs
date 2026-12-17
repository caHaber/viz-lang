//! Chart geometry in WebAssembly-friendly buffers. Coordinates are CSS pixels
//! in the plane or world-space triples (x,y floor, z up) in 3D.
use serde::{Deserialize, Serialize};

pub use viz_lang_compiler::Kind;
/// Compatibility key shared by the native exporter and its browser runtime.
pub const BROWSER_RUNTIME_ID: &str = env!("VIZ_RUNTIME_ID");
/// Data rows in a generated Cargo chart entry point.
pub type Row = serde_json::Value;
pub type ChartResult = viz_lang_compiler::VizResult<Chart>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Series {
    pub name: String,
    pub points: Vec<Option<[f64; 3]>>,
    pub color: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chart {
    pub kind: Kind,
    pub title: String,
    pub axes: [String; 3],
    pub series: Vec<Series>,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default = "default_bins")]
    pub bins: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub facets: Vec<FacetPanel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uncertainty: Option<Vec<Option<[f64; 2]>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interaction: Option<viz_lang_compiler::Interaction>,
    /// Original typed identity per projected slot, including gaps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selection_keys: Option<SelectionKeys>,
    /// Original f64 x input for each timeline slot, including gaps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_times: Option<Vec<f64>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FacetPanel {
    pub label: String,
    /// Positions in the original projected series, including gaps.
    pub slots: Vec<usize>,
    /// Original zero-based input row for each projected position in the panel.
    pub source_rows: Vec<usize>,
}
fn default_bins() -> usize {
    12
}

#[derive(Debug, Serialize)]
pub struct Label {
    pub pos: [f32; 3],
    pub text: String,
    pub align: String, // left, center or right. Vertical middle.
    pub strong: bool,
}
#[derive(Debug, Serialize)]
pub struct Hit {
    pub pos: [f32; 3],
    pub series: usize, // index in chart.series
    pub index: usize,  // index within series
    pub value: [f64; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<[f32; 4]>,
}
#[derive(Debug, Default, Serialize)]
pub struct Scene {
    #[serde(skip)]
    pub triangles: Vec<f32>, // x y z palette, three vertices
    #[serde(skip)]
    pub lines: Vec<f32>, // x y z palette, two vertices
    #[serde(skip)]
    pub dots: Vec<f32>, // x y z palette radius_in_css_px
    pub labels: Vec<Label>,
    pub hits: Vec<Hit>,
    pub ranges: [[f64; 2]; 3],
    pub spatial: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sign_bars: Option<space::BarSigns>,
    /// The same routed edges used for drawing, with projection slots for picking.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagram: Option<plane::diagram::Diagram>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub callouts: Vec<CalloutPlacement>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<GuidePlacement>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub brush: Option<BrushPlacement>,
}
impl Scene {
    pub fn triangle(&mut self, a: [f32; 3], b: [f32; 3], c: [f32; 3], color: u8) {
        for p in [a, b, c] {
            self.triangles.extend(p);
            self.triangles.push(color as f32);
        }
    }
    pub fn line(&mut self, a: [f32; 3], b: [f32; 3], color: u8) {
        for p in [a, b] {
            self.lines.extend(p);
            self.lines.push(color as f32);
        }
    }
    pub fn dot(&mut self, p: [f32; 3], color: u8, radius: f32) {
        self.dots.extend(p);
        self.dots.extend([color as f32, radius]);
    }
    pub fn label(&mut self, pos: [f32; 3], text: impl Into<String>, align: &str, strong: bool) {
        self.labels.push(Label {
            pos,
            text: text.into(),
            align: align.into(),
            strong,
        });
    }
    pub fn hit_rect(&mut self, bounds: [f32; 4], series: usize, index: usize, value: [f64; 3]) {
        let [left, top, right, bottom] = bounds;
        self.hits.push(Hit {
            pos: [(left + right) / 2., (top + bottom) / 2., 0.],
            series,
            index,
            value,
            bounds: Some(bounds),
        });
    }
    pub fn hit(&mut self, pos: [f32; 3], series: usize, index: usize, value: [f64; 3]) {
        self.hits.push(Hit {
            pos,
            series,
            index,
            value,
            bounds: None,
        });
    }
}
mod brush;
pub use brush::{BrushEndpoint, BrushPlacement, BrushProposal, brush_endpoint, brush_step};
mod interaction;
pub use interaction::{
    CalloutPlacement, GuidePlacement, GuideVisibility, SelectionKeyType, SelectionKeys,
    TimelineSummary,
};
pub mod plane;
pub use plane::diagram::{GraphFlow, graph_flow, numeric_flow};
pub use plane::{cartesian_tick_layout_id, reference_layout_helpers};
mod reference_summary;
pub use reference_summary::{prepare_table, summarize_table};
pub mod space;

use serde_json::Value;
use viz_lang_compiler::{Body, Diagnostic, VizResult, parse, project_table_with_layers, verify};

pub const MAX_POINTS: usize = 50_000;

/// Parse and check the source once per dataset. Rows may be JSON arrays or
/// named objects. The returned chart can be reused across resizes and views.
pub fn bind(source: &str, name: &str, rows: &[Value], categories: Vec<String>) -> VizResult<Chart> {
    let p = parse(source)?;
    verify(&p)?;
    bind_checked(&p, name, rows, categories)
}

/// Treat the input as a checked program. Call verify first for a new source.
pub fn bind_checked(
    p: &viz_lang_compiler::Program,
    name: &str,
    rows: &[Value],
    categories: Vec<String>,
) -> VizResult<Chart> {
    let def = p
        .get(name)
        .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such chart").at(name))?;
    let table = prepare_table(def, rows)?;
    bind_table(p, name, &table, categories)
}

/// Use a validated table so the renderer and agent evidence refer to the same
/// groups, source-row indices and missing-data decisions.
pub fn bind_table(
    p: &viz_lang_compiler::Program,
    name: &str,
    table: &viz_lang_compiler::Table,
    categories: Vec<String>,
) -> VizResult<Chart> {
    bind_table_with_sampling(p, name, table, categories).map(|(chart, _)| chart)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SamplingEvidence {
    pub input_rows: usize,
    pub projected_slots: usize,
    pub retained_slots: usize,
    pub budget: usize,
    pub gap_slots: usize,
    /// Half-open ranges of missing projected slots before display sampling.
    /// After ingestion drops, these ordinals differ from input row numbers.
    #[serde(default)]
    pub projected_gaps: Vec<[usize; 2]>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub preserves_uncertainty: bool,
    /// Original zero-based source row for every output slot, including gaps.
    pub source_rows: Vec<usize>,
}

pub fn bind_table_with_sampling(
    p: &viz_lang_compiler::Program,
    name: &str,
    table: &viz_lang_compiler::Table,
    categories: Vec<String>,
) -> VizResult<(Chart, Option<SamplingEvidence>)> {
    let def = p
        .get(name)
        .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such chart").at(name))?;
    let Body::Chart(plot) = &def.body else {
        return Err(Diagnostic::new("E_CHART", "expected a chart").at(name));
    };
    plot.check_interaction_with_params(&def.params)
        .map_err(|error| error.at(name))?;
    let frame_times =
        interaction::frame_times(plot, &def.params, table).map_err(|error| error.at(name))?;
    let selection_keys =
        interaction::keys(plot, &def.params, table).map_err(|error| error.at(name))?;
    if plot.sampling.is_some() && !categories.is_empty() {
        return Err(Diagnostic::new(
            "E_SAMPLE",
            "sampling requires a numeric x axis without categories",
        )
        .at(name));
    }
    let facets = if let Some(key) = &plot.facet {
        if !categories.is_empty() {
            return Err(Diagnostic::new(
                "E_FACET",
                "facets require a numeric x axis without categories",
            )
            .at(name));
        }
        let column = def
            .params
            .iter()
            .position(|param| &param.name == key)
            .ok_or_else(|| Diagnostic::new("E_FACET", "missing facet column").at(name))?;
        facet_panels(name, key, column, table)?
    } else {
        Vec::new()
    };
    let projection = project_table_with_layers(p, name, table)?;
    let mut columns = projection.series;
    let mut uncertainty = projection.uncertainty;
    let sampling = if let Some(policy) = plot.sampling {
        let [points] = columns.as_mut_slice() else {
            return Err(
                Diagnostic::new("E_SAMPLE", "sampling requires one projected series").at(name),
            );
        };
        if points.len() != table.retained.len() {
            return Err(Diagnostic::new(
                "E_SAMPLE",
                "sampling requires a source row for each projected slot",
            )
            .at(name));
        }
        let selected = match &uncertainty {
            Some(bounds) => {
                viz_lang_compiler::minmax_sample_band_indices(points, bounds, policy.budget)
            }
            None => viz_lang_compiler::minmax_sample_indices(points, policy.budget),
        }
        .map_err(|error| error.at(name))?;
        // Minmax preserves the first and last point of every observed run,
        // plus a separator in each gap. Their neighbours recover the entire
        // original gap in O(retained slots), even with just one separator.
        let mut projected_gaps = Vec::new();
        let mut gap_slots = 0;
        let mut gap = None;
        let mut next = 0;
        for &slot in &selected {
            if points[slot].is_none() {
                gap_slots += 1;
                gap.get_or_insert(next);
            } else {
                if let Some(start) = gap.take() {
                    projected_gaps.push([start, slot]);
                }
                next = slot + 1;
            }
        }
        if let Some(start) = gap {
            projected_gaps.push([start, points.len()]);
        }
        let evidence = SamplingEvidence {
            input_rows: table.retained.len() + table.dropped,
            projected_slots: points.len(),
            retained_slots: selected.len(),
            budget: policy.budget,
            gap_slots,
            projected_gaps,
            preserves_uncertainty: uncertainty.is_some(),
            source_rows: selected.iter().map(|&slot| table.retained[slot]).collect(),
        };
        *points = selected.iter().map(|&slot| points[slot]).collect();
        if let Some(bounds) = &mut uncertainty {
            *bounds = selected.iter().map(|&slot| bounds[slot]).collect();
        }
        Some(evidence)
    } else {
        None
    };
    let mut chart = chart_shell(plot, table, categories);
    chart.selection_keys = selection_keys;
    chart.frame_times = frame_times;
    chart.facets = facets;
    chart.uncertainty = uncertainty;
    for (series, points) in chart.series.iter_mut().zip(columns) {
        series.points = points;
    }
    validate_line_layers(&chart).map_err(|error| error.at(name))?;
    interaction::validate(&chart).map_err(|error| error.at(name))?;
    Ok((chart, sampling))
}

fn facet_panels(
    name: &str,
    key: &str,
    column: usize,
    table: &viz_lang_compiler::Table,
) -> VizResult<Vec<FacetPanel>> {
    let error = |message| Diagnostic::new("E_FACET", message).at(name);
    if table.rows.is_empty() || table.rows.len() != table.retained.len() {
        return Err(error(
            "facets need retained rows with original source indices",
        ));
    }
    let mut panels: Vec<FacetPanel> = Vec::new();
    for (slot, (row, &source)) in table.rows.iter().zip(&table.retained).enumerate() {
        let label = row.get(column).and_then(Value::as_str)
            .filter(|label| !label.trim().is_empty() && label.len() <= 120 && !label.chars().any(char::is_control))
            .ok_or_else(|| error("facet labels must be nonempty strings of at most 120 bytes without control characters")
                .details(serde_json::json!({"column":key,"row":source})))?;
        let panel = if let Some(index) = panels.iter().position(|panel| panel.label == label) {
            &mut panels[index]
        } else {
            if panels.len() == viz_lang_compiler::MAX_FACETS {
                return Err(error("at most four distinct facet labels are allowed")
                    .details(serde_json::json!({"column":key,"row":source})));
            }
            panels.push(FacetPanel {
                label: label.to_owned(),
                slots: Vec::new(),
                source_rows: Vec::new(),
            });
            panels.last_mut().unwrap()
        };
        panel.slots.push(slot);
        panel.source_rows.push(source);
    }
    Ok(panels)
}

fn validate_line_layers(chart: &Chart) -> VizResult<()> {
    if chart.facets.is_empty() && chart.uncertainty.is_none() {
        return Ok(());
    }
    let error = |message| Diagnostic::new("E_FACET", message);
    let [series] = chart.series.as_slice() else {
        return Err(error("line facets and bands require exactly one series"));
    };
    if chart.kind != Kind::Line {
        return Err(error("facets and uncertainty apply to a line chart"));
    }
    if !chart.facets.is_empty() {
        if chart.facets.len() > viz_lang_compiler::MAX_FACETS || !chart.categories.is_empty() {
            return Err(error("expected up to four numeric line facets"));
        }
        let mut source_mapping = vec![None; series.points.len()];
        for (index, panel) in chart.facets.iter().enumerate() {
            if panel.label.trim().is_empty()
                || chart.facets[..index]
                    .iter()
                    .any(|other| other.label == panel.label)
                || panel.slots.is_empty()
                || panel.slots.len() != panel.source_rows.len()
                || !panel.slots.is_sorted_by(|a, b| a < b)
                || !panel.source_rows.is_sorted_by(|a, b| a < b)
            {
                return Err(error("invalid facet label or source-row mapping"));
            }
            for (&slot, &source) in panel.slots.iter().zip(&panel.source_rows) {
                let entry = source_mapping
                    .get_mut(slot)
                    .ok_or_else(|| error("facet slot is outside the projected series"))?;
                if entry.replace(source).is_some() {
                    return Err(error("facet slots must belong to one panel"));
                }
            }
        }
        if source_mapping.contains(&None)
            || !source_mapping
                .into_iter()
                .flatten()
                .is_sorted_by(|a, b| a < b)
        {
            return Err(error(
                "facet source rows must cover the series in original input order",
            ));
        }
    }
    if let Some(band) = &chart.uncertainty {
        let error = |message| Diagnostic::new("E_UNCERTAINTY", message);
        if band.len() != series.points.len() {
            return Err(error("uncertainty slots must align with the line series"));
        }
        for (point, bound) in series.points.iter().zip(band) {
            match (point, bound) {
                (None, None) => (),
                (Some([_, y, _]), Some([lo, hi]))
                    if lo.is_finite() && hi.is_finite() && lo <= y && y <= hi => {}
                _ => {
                    return Err(error(
                        "expected matching gaps and finite lower ≤ center ≤ upper",
                    ));
                }
            }
        }
        let ordered = |slots: &mut dyn Iterator<Item = usize>| {
            slots
                .filter_map(|slot| series.points[slot].map(|p| p[0]))
                .is_sorted_by(|a, b| a <= b)
        };
        if chart.facets.is_empty() && !ordered(&mut (0..series.points.len()))
            || chart
                .facets
                .iter()
                .any(|panel| !ordered(&mut panel.slots.iter().copied()))
        {
            return Err(error(
                "uncertainty requires nondecreasing x within each line",
            ));
        }
    }
    Ok(())
}

fn chart_shell(
    plot: &viz_lang_compiler::Plot,
    table: &viz_lang_compiler::Table,
    categories: Vec<String>,
) -> Chart {
    let categories = if plot.summary.is_some() {
        table.categories.clone()
    } else if !plot.kind.diagram() && table.dropped != 0 && !categories.is_empty() {
        table
            .retained
            .iter()
            .map(|&i| categories.get(i).cloned().unwrap_or_default())
            .collect()
    } else {
        categories
    };
    let series = plot
        .marks
        .iter()
        .enumerate()
        .map(|(i, mark)| Series {
            name: mark.name.clone(),
            points: Vec::new(),
            color: [0, 3, 2, 1][i],
        })
        .collect();
    Chart {
        kind: plot.kind,
        title: plot.title.clone(),
        axes: plot.axis_labels(),
        series,
        categories,
        bins: plot.bins,
        facets: Vec::new(),
        uncertainty: None,
        interaction: plot.interaction.clone(),
        selection_keys: None,
        frame_times: None,
    }
}

impl Chart {
    /// Summarize a checked timeline without exposing original observation times.
    pub fn timeline_summary(&self) -> VizResult<Option<TimelineSummary>> {
        interaction::timeline_summary(self)
    }

    pub fn layout(&self, width: f32, height: f32) -> VizResult<Scene> {
        self.layout_with_domains(width, height, None)
    }

    /// Fixed domains keep numeric plots comparable across masking,
    /// alignment and resizing. They must contain every visible mark.
    pub fn layout_with_domains(
        &self,
        width: f32,
        height: f32,
        domains: Option<[[f64; 2]; 2]>,
    ) -> VizResult<Scene> {
        let error = |s: &str| Diagnostic::new("E_LAYOUT", s);
        if !(280.0..=16384.0).contains(&width) || !(240.0..=16384.0).contains(&height) {
            return Err(error(
                "plot dimensions must be between 280 × 240 and 16384 × 16384",
            ));
        }
        if self.series.is_empty()
            || self.series.len() > 4
            || self.kind.single() && self.series.len() != 1
        {
            return Err(error(
                "expected 1–4 series, or a single series for grids, diagrams, histograms and donuts",
            ));
        }
        if self.series.iter().map(|s| s.points.len()).sum::<usize>() > MAX_POINTS {
            return Err(error("more than 50,000 data points"));
        }
        if self
            .series
            .iter()
            .any(|s| s.color > 3 || s.points.iter().flatten().flatten().any(|v| !v.is_finite()))
        {
            return Err(error(
                "expected finite coordinates and palette indices between 0 and 3",
            ));
        }
        if !(1..=200).contains(&self.bins) {
            return Err(error("expected 1–200 bins"));
        }
        interaction::validate(self)?;
        validate_line_layers(self)?;
        let mut scene = if let Some(domains) = domains {
            let supported = match self.kind {
                Kind::Scatter => self.series.len() == 1,
                Kind::Line => self.facets.is_empty() && self.uncertainty.is_none(),
                _ => false,
            };
            if !supported || !self.categories.is_empty() {
                return Err(error(
                    "fixed domains require a plain numeric line or one numeric scatter series",
                ));
            }
            for (axis, [lo, hi]) in domains.iter().copied().enumerate() {
                if !lo.is_finite()
                    || !hi.is_finite()
                    || lo >= hi
                    || self
                        .series
                        .iter()
                        .flat_map(|series| series.points.iter().flatten())
                        .any(|p| p[axis] < lo || p[axis] > hi)
                {
                    return Err(error(
                        "expected a finite increasing domain containing all visible marks",
                    ));
                }
            }
            plane::layout_fixed_curves(self, width, height, domains)
        } else if self.kind.spatial() {
            space::layout(self)
        } else {
            plane::layout_validated(self, width, height)
        }
        .map_err(|s| error(&s))?;
        if scene
            .triangles
            .iter()
            .chain(&scene.lines)
            .chain(&scene.dots)
            .any(|v| !v.is_finite())
        {
            return Err(error("coordinates cannot be represented at this scale"));
        }
        scene.callouts = interaction::place(self, &scene, [width, height])?;
        Ok(scene)
    }
}

#[cfg(target_arch = "wasm32")]
mod prepare;
pub mod session;
#[cfg(target_arch = "wasm32")]
mod stream;
#[cfg(target_arch = "wasm32")]
mod wasm;

pub mod arrow_revision;
pub mod compare;
pub mod data_revision;
pub mod expectation;
pub mod matching;
pub mod pair;

pub mod flight;
pub mod flight_plan;
pub mod flow_profile;
pub mod flow_seed;
pub mod gltf;
pub mod input;
pub mod linked_normalization;

pub mod contour;
pub mod coordinates;

pub mod trace_axes;

pub mod dense;

pub mod lunar;
pub mod orbit;
pub mod ridge_profile;
pub mod signal;
pub mod volume;
pub mod volume_profile;

pub mod time_alignment;
