//! Declarative marks belong to the checked graph. A chart transforms a typed
//! row into zero or one [x,y,z] position per series, independent of a renderer.
use crate::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Interval,
    Line,
    Area,
    Bar,
    Scatter,
    Histogram,
    Heatmap,
    Donut,
    Flow,
    Sankey,
    Matrix,
    Surface,
    Line3d,
    Scatter3d,
    Bar3d,
}

impl Kind {
    pub const ALL: [Self; 15] = [
        Self::Interval,
        Self::Line,
        Self::Area,
        Self::Bar,
        Self::Scatter,
        Self::Histogram,
        Self::Heatmap,
        Self::Donut,
        Self::Surface,
        Self::Line3d,
        Self::Scatter3d,
        Self::Bar3d,
        Self::Flow,
        Self::Sankey,
        Self::Matrix,
    ];

    /// An edge row uses the three projection slots for source ID, target ID
    /// and magnitude. Node labels are indexed by ID rather than input row.
    pub fn diagram(self) -> bool {
        matches!(self, Self::Flow | Self::Sankey | Self::Matrix)
    }

    pub fn channels(self) -> [&'static str; 3] {
        if self.diagram() {
            ["source", "target", "weight"]
        } else {
            ["x", "y", "z"]
        }
    }

    pub fn spatial(self) -> bool {
        matches!(
            self,
            Self::Surface | Self::Line3d | Self::Scatter3d | Self::Bar3d
        )
    }
    /// The CPU reference layout fits numeric ticks for at least one axis.
    pub fn uses_cartesian_ticks(self) -> bool {
        matches!(
            self,
            Self::Line | Self::Area | Self::Scatter | Self::Interval | Self::Bar | Self::Histogram
        )
    }

    pub fn dimensions(self) -> usize {
        match self {
            Self::Histogram => 1,
            Self::Heatmap
            | Self::Flow
            | Self::Sankey
            | Self::Matrix
            | Self::Interval
            | Self::Surface
            | Self::Line3d
            | Self::Scatter3d
            | Self::Bar3d => 3,
            _ => 2,
        }
    }
    pub(crate) fn unit_axes(self) -> Option<usize> {
        match self {
            Self::Interval | Self::Line | Self::Area | Self::Scatter => Some(2),
            Self::Surface | Self::Line3d | Self::Scatter3d | Self::Bar3d => Some(3),
            _ => None,
        }
    }
    pub fn single(self) -> bool {
        matches!(
            self,
            Self::Surface
                | Self::Heatmap
                | Self::Donut
                | Self::Histogram
                | Self::Flow
                | Self::Sankey
                | Self::Matrix
        )
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Interval => "interval",
            Self::Line => "line",
            Self::Area => "area",
            Self::Bar => "bar",
            Self::Scatter => "scatter",
            Self::Histogram => "histogram",
            Self::Heatmap => "heatmap",
            Self::Donut => "donut",
            Self::Flow => "flow",
            Self::Sankey => "sankey",
            Self::Matrix => "matrix",
            Self::Surface => "surface",
            Self::Line3d => "line3d",
            Self::Scatter3d => "scatter3d",
            Self::Bar3d => "bar3d",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(deny_unknown_fields)]
pub struct Performance {
    pub resident: bool,
    pub max_readback: Option<usize>,
    pub max_upload: Option<usize>,
    pub max_allocations: Option<usize>,
    pub max_storage: Option<usize>,
    pub linear: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Plot {
    pub kind: Kind,
    pub missing: Missing,
    pub gpu: bool,
    pub summary: Option<Summary>,
    pub title: String,
    pub axes: [String; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub units: Option<[String; 3]>,
    pub bins: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sampling: Option<Sampling>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facet: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uncertainty: Option<[Expr; 2]>,
    pub marks: Vec<Mark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performance: Option<Performance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<LinkedViews>,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Sampling {
    pub budget: usize,
}

pub const MAX_FACETS: usize = 4;

pub const MAX_SAMPLING_INPUT: usize = 1_048_576;

impl Plot {
    pub(crate) fn reference_line_layer_allowed(&self, params: &[Param]) -> bool {
        self.kind == Kind::Line
            && self.marks.len() == 1
            && !self.gpu
            && self.links.is_none()
            && self.performance.is_none()
            && params.iter().any(|param| param.ty != Type::I64)
    }

    pub(crate) fn check_line_layers(&self, params: &[Param]) -> VizResult<()> {
        if let Some(key) = &self.facet
            && (!self.reference_line_layer_allowed(params)
                || self.summary.is_some()
                || self.sampling.is_some()
                || !params
                    .iter()
                    .any(|param| &param.name == key && param.ty == Type::String))
        {
            return Err(Diagnostic::new(
                "E_FACET",
                "facet by(column) requires one reference line and an input String column without a summary or sampling",
            ));
        }
        if self.uncertainty.is_some() && !self.reference_line_layer_allowed(params) {
            return Err(Diagnostic::new(
                "E_UNCERTAINTY",
                "uncertainty(lower, upper) requires one reference line",
            ));
        }
        Ok(())
    }

    pub(crate) fn sampling_allowed(&self, params: &[Param]) -> bool {
        self.kind == Kind::Line
            && self.marks.len() == 1
            && !self.gpu
            && self.links.is_none()
            && self.performance.is_none()
            && self.summary.is_none()
            && self.facet.is_none()
            && params.iter().any(|param| param.ty == Type::F64)
    }

    pub(crate) fn check_sampling(&self, params: &[Param]) -> VizResult<()> {
        if let Some(sampling) = self.sampling {
            if !(1..=webgpu::MAX_PAIRS).contains(&sampling.budget) {
                return Err(Diagnostic::new(
                    "E_SAMPLE",
                    "sample budget must be from 1 through 50,000",
                ));
            }
            if !self.sampling_allowed(params) {
                return Err(Diagnostic::new(
                    "E_SAMPLE",
                    "minmax sampling requires one reference line with an f64 input and no facets, summary, linked views or device requirements",
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn check_units(&self) -> VizResult<()> {
        if let Some(units) = &self.units {
            let dimensions = self.kind.unit_axes().ok_or_else(|| {
                Diagnostic::new(
                    "E_UNITS",
                    "units apply only to supported Cartesian chart axes",
                )
            })?;
            if self
                .summary
                .as_ref()
                .is_some_and(|summary| summary.group.is_some())
                || self.axes[..dimensions]
                    .iter()
                    .any(|label| label.trim().is_empty())
            {
                return Err(Diagnostic::new(
                    "E_UNITS",
                    "units require explicit numeric axis labels",
                ));
            }
            if units[..dimensions]
                .iter()
                .any(|unit| unit.trim().is_empty())
                || units[dimensions..].iter().any(|unit| !unit.is_empty())
            {
                return Err(Diagnostic::new(
                    "E_UNITS",
                    format!("expected {dimensions} nonempty axis units"),
                ));
            }
        }
        Ok(())
    }

    /// Compose the displayed axis labels with declared unit tokens.
    pub fn axis_labels(&self) -> [String; 3] {
        let mut labels = self.axes.clone();
        if let Some(units) = &self.units {
            for (label, unit) in labels.iter_mut().zip(units) {
                if !unit.is_empty() {
                    *label = format!("{label} ({unit})");
                }
            }
        }
        labels
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Mark {
    pub name: String,
    pub coordinates: Vec<Expr>,
    pub when: Option<Expr>,
}

/// A null row or cell must have an explicit interpretation.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Missing {
    Reject,
    Gap,
    Drop,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Summary {
    pub group: Option<String>,
    pub aggregates: Vec<Aggregate>,
    pub sort: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Aggregate {
    pub alias: String,
    pub kind: Statistic,
    pub column: Option<String>,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Statistic {
    Count,
    Sum,
    Mean,
    Min,
    Max,
    Median,
    Sd,
    Se,
    Q1,
    Q3,
    /// The IEEE-754 representation keeps checked summaries comparable by value.
    Quantile(u64),
}

impl Statistic {
    pub(crate) fn quantile(probability: f64) -> VizResult<Self> {
        if !(0.0..=1.0).contains(&probability) {
            return Err(Diagnostic::new(
                "E_SUMMARY",
                "quantile probability must be a finite number from 0 through 1",
            ));
        }
        let probability = if probability == 0.0 { 0.0 } else { probability };
        Ok(Self::Quantile(probability.to_bits()))
    }

    pub(crate) fn probability(self) -> Option<f64> {
        match self {
            Self::Q1 => Some(0.25),
            Self::Median => Some(0.5),
            Self::Q3 => Some(0.75),
            Self::Quantile(bits) => Some(f64::from_bits(bits)),
            _ => None,
        }
    }
}

impl Summary {
    pub fn columns(&self) -> Vec<Param> {
        std::iter::once("group_index")
            .chain(self.aggregates.iter().map(|a| a.alias.as_str()))
            .map(|alias| Param {
                name: alias.to_string(),
                ty: Type::F64,
                range: None,
            })
            .collect()
    }
    pub(crate) fn check(
        &self,
        inputs: &BTreeMap<String, Type>,
        missing: Missing,
    ) -> VizResult<BTreeMap<String, Type>> {
        let error = |s: &str| Diagnostic::new("E_SUMMARY", s);
        if missing == Missing::Gap {
            return Err(error(
                "aggregates need missing reject or missing drop, since a group has no position for a gap",
            ));
        }
        if let Some(key) = &self.group
            && !inputs.contains_key(key)
        {
            return Err(error(&format!("no grouping column named {key}")));
        }
        let mut outputs = BTreeMap::new();
        for c in self.columns() {
            if outputs.insert(c.name.clone(), c.ty).is_some() {
                return Err(error(&format!("duplicate summary field {}", c.name)));
            }
        }
        for a in &self.aggregates {
            if let Statistic::Quantile(bits) = a.kind {
                Statistic::quantile(f64::from_bits(bits))?;
                if a.column.is_none() {
                    return Err(error("quantile needs an f64 measure"));
                }
            }
            if let Some(col) = &a.column
                && !matches!(inputs.get(col), Some(Type::F64))
            {
                return Err(error(&format!(
                    "{} needs an f64 measure, found column {col}",
                    a.alias
                ))
                .hint("Declare a numeric f64 column to make the precision explicit"));
            }
        }
        if let Some(key) = &self.sort
            && (!outputs.contains_key(key) || key == "group_index")
        {
            return Err(error(&format!(
                "arrange expects a summary field, found {key}"
            )));
        }
        Ok(outputs)
    }
}
