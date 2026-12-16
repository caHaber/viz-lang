//! Chart geometry in WebAssembly-friendly buffers. Coordinates are CSS pixels
//! in the plane or world-space triples (x,y floor, z up) in 3D.
use serde::{Deserialize, Serialize};

pub use viz_lang_compiler::Kind;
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
pub mod plane;
pub mod space;

use serde_json::Value;
use viz_lang_compiler::{Body, Diagnostic, VizResult, parse, project_table, verify};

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
    let table = viz_lang_compiler::prepare_table(def, rows)?;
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
    let columns = project_table(p, name, table)?;
    let Body::Chart(plot) = &p[name].body else {
        unreachable!()
    };
    let mut chart = chart_shell(plot, table, categories);
    for (series, points) in chart.series.iter_mut().zip(columns) {
        series.points = points;
    }
    Ok(chart)
}

fn chart_shell(
    plot: &viz_lang_compiler::Plot,
    table: &viz_lang_compiler::Table,
    categories: Vec<String>,
) -> Chart {
    let categories = if plot.summary.is_some() {
        table.categories.clone()
    } else if table.dropped != 0 && !categories.is_empty() {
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
        axes: plot.axes.clone(),
        series,
        categories,
        bins: plot.bins,
    }
}

impl Chart {
    pub fn layout(&self, width: f32, height: f32) -> VizResult<Scene> {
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
                "expected 1–4 series, or a single series for grids, histograms and donuts",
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
        let scene = if self.kind.spatial() {
            space::layout(self)
        } else {
            plane::layout(self, width, height)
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
        Ok(scene)
    }
}

#[cfg(target_arch = "wasm32")]
mod prepare;
#[cfg(target_arch = "wasm32")]
mod session;
#[cfg(target_arch = "wasm32")]
mod wasm;

pub mod matching;

pub mod gltf;
pub mod input;

pub mod coordinates;

pub mod trace_axes;

pub mod dense;

pub mod orbit;
