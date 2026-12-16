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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interaction: Option<Interaction>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Interaction {
    pub select: bool,
    pub callouts: Vec<Callout>,
    pub animation: Option<SelectionAnimation>,
    /// Animation of updates aligned by the checked original row key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update: Option<SelectionAnimation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<Timeline>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub guides: Vec<Guide>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub brush: Option<GuideBrush>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

/// An editable named x-region and its positive step in chart-axis units.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct GuideBrush {
    pub label: String,
    pub step: GuideNumber,
}

/// A rule or region in the declared units of one chart axis.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Guide {
    pub label: String,
    pub axis: GuideAxis,
    pub start: GuideNumber,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<GuideNumber>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum GuideAxis {
    X,
    Y,
}

impl GuideAxis {
    pub fn name(self) -> &'static str {
        match self {
            Self::X => "x",
            Self::Y => "y",
        }
    }
}

/// Finite binary64 coordinate. Equality and serialization keep signed zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GuideNumber(u64);

impl GuideNumber {
    pub fn new(value: f64) -> VizResult<Self> {
        if !value.is_finite() {
            return Err(Diagnostic::new(
                "E_INTERACTION",
                "guide coordinates must be finite",
            ));
        }
        Ok(Self(value.to_bits()))
    }

    pub fn get(self) -> f64 {
        f64::from_bits(self.0)
    }
}

impl Serialize for GuideNumber {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_f64(self.get())
    }
}

impl<'de> Deserialize<'de> for GuideNumber {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(f64::deserialize(deserializer)?)
            .map_err(|error| serde::de::Error::custom(error.message))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Callout {
    pub label: String,
    pub anchor: CalloutAnchor,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum CalloutAnchor {
    Mark { series: usize, index: usize },
    Selection,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SelectionAnimation {
    pub duration_ms: u32,
    pub easing: Easing,
}

/// One frame per original observation, ordered by a declared f64 x input.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Timeline {
    pub column: String,
    pub period_ms: u32,
}

impl Timeline {
    pub const SYMBOL: &'static str = "timeline_frame";
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Easing {
    Linear,
    Smoothstep,
}

impl Easing {
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Linear => "ease_linear",
            Self::Smoothstep => "ease_smoothstep",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::Smoothstep => "smoothstep",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Sampling {
    pub budget: usize,
}

pub const MAX_FACETS: usize = 4;

pub const MAX_SAMPLING_INPUT: usize = 1_048_576;

/// Smallest brush displacement that spans an adjacent binary64 value in
/// the inward direction. Requiring the full gap avoids ties-to-even stalls
/// and gives a contiguous precision-safe window on either side of zero.
pub fn brush_inward_gap(value: f64, start: bool) -> f64 {
    if start {
        value.next_up() - value
    } else {
        value - value.next_down()
    }
}

/// Shared by source checking and the runtime brush receipt. A step specifies
/// motion in data units. The current interval may be narrower than one step.
pub fn validate_brush_range([start, end]: [f64; 2], step: f64) -> VizResult<()> {
    let fail = |message| Diagnostic::new("E_INTERACTION", message);
    if !start.is_finite() || !end.is_finite() || start >= end || !step.is_finite() || step <= 0.0 {
        return Err(fail(
            "brush requires a finite ascending range and a finite positive step",
        ));
    }
    if step < brush_inward_gap(start, true) || step < brush_inward_gap(end, false) {
        return Err(fail(
            "brush step must span the inward f64 gap at both endpoints",
        ));
    }
    Ok(())
}

impl Interaction {
    /// Resolve the region referenced by a checked brush.
    pub fn brush_region(&self) -> Option<&Guide> {
        let brush = self.brush.as_ref()?;
        let mut matches = self
            .guides
            .iter()
            .filter(|guide| guide.label == brush.label);
        let guide = matches.next()?;
        (matches.next().is_none() && guide.axis == GuideAxis::X && guide.end.is_some())
            .then_some(guide)
    }

    pub fn supports_kind(kind: Kind) -> bool {
        matches!(
            kind,
            Kind::Scatter | Kind::Line | Kind::Area | Kind::Interval | Kind::Bar
        )
    }

    /// Resolve the exact input column behind a keyed selection. Data-level
    /// uniqueness and missing keys are checked when binding a table.
    pub fn key_column<'a>(&self, params: &'a [Param]) -> VizResult<Option<(usize, &'a Param)>> {
        let Some(key) = self.key.as_deref() else {
            return Ok(None);
        };
        if !self.select {
            return Err(Diagnostic::new(
                "E_INTERACTION",
                "a selection key requires interact select",
            ));
        }
        let error = || {
            Diagnostic::new(
                "E_INTERACTION",
                format!("selection key {key:?} must name one declared i64 or String parameter"),
            )
        };
        if !crate::syntax::valid_name(key) {
            return Err(error());
        }
        let mut columns = params
            .iter()
            .enumerate()
            .filter(|(_, param)| param.name == key);
        let (column, param) = columns.next().ok_or_else(error)?;
        if !matches!(param.ty, Type::I64 | Type::String) || columns.next().is_some() {
            return Err(error());
        }
        Ok(Some((column, param)))
    }

    /// Resolve the declared timeline input independently of projected geometry.
    pub fn timeline_column<'a>(
        &self,
        params: &'a [Param],
    ) -> VizResult<Option<(usize, &'a Param)>> {
        let Some(timeline) = &self.timeline else {
            return Ok(None);
        };
        let error = || {
            Diagnostic::new(
                "E_INTERACTION",
                "timeline must name one declared f64 parameter",
            )
        };
        if !crate::syntax::valid_name(&timeline.column) {
            return Err(error());
        }
        let mut columns = params
            .iter()
            .enumerate()
            .filter(|(_, param)| param.name == timeline.column);
        let (index, param) = columns.next().ok_or_else(error)?;
        if param.ty != Type::F64 || columns.next().is_some() {
            return Err(error());
        }
        Ok(Some((index, param)))
    }

    /// Shared by the checker and materialized chart deserialization. Static
    /// anchors must be reachable under the unsampled row-series pair budget.
    pub fn validate(&self, kind: Kind, series_count: usize) -> VizResult<()> {
        let fail = |message| Diagnostic::new("E_INTERACTION", message);
        if !Self::supports_kind(kind) || series_count == 0 {
            return Err(fail(
                "interactions require a reference scatter, line, area, interval or bar",
            ));
        }
        let max_rows = webgpu::MAX_PAIRS / series_count;
        if self.key.is_some() && !self.select {
            return Err(fail("a selection key requires interact select"));
        }
        if !self.select
            && self.callouts.is_empty()
            && self.animation.is_none()
            && self.update.is_none()
            && self.timeline.is_none()
            && self.guides.is_empty()
            && self.brush.is_none()
        {
            return Err(fail(
                "an interaction must declare selection, a callout or a guide",
            ));
        }
        if self.callouts.len() > 8 {
            return Err(fail("a chart may declare up to eight callouts"));
        }
        let mut anchors = std::collections::BTreeSet::new();
        for callout in &self.callouts {
            if !(1..=96).contains(&callout.label.chars().take(97).count())
                || callout.label.trim().is_empty()
                || callout.label.chars().any(char::is_control)
            {
                return Err(fail(
                    "callout labels need 1 through 96 non-control characters",
                ));
            }
            if !anchors.insert(callout.anchor) {
                return Err(fail("callout anchors must be unique"));
            }
            match callout.anchor {
                CalloutAnchor::Selection if !self.select => {
                    return Err(fail("a selection callout requires interact select"));
                }
                CalloutAnchor::Mark { series, index }
                    if series >= series_count || index >= max_rows =>
                {
                    return Err(Diagnostic::new("E_INTERACTION",
                        format!("mark({series}, {index}) must name one of {series_count} series and a zero-based slot below {max_rows}"))
                        .details(serde_json::json!({"series":series,"index":index,"max_rows":max_rows})));
                }
                _ => {}
            }
        }
        if let Some(animation) = self.animation {
            if !self.select {
                return Err(fail("selection animation requires interact select"));
            }
            if !(1..=10_000).contains(&animation.duration_ms) {
                return Err(fail(
                    "selection animation duration must be 1 through 10000 ms",
                ));
            }
        }
        if let Some(update) = self.update {
            if !self.select || self.key.is_none() || kind != Kind::Scatter || series_count != 1 {
                return Err(fail(
                    "update animation requires one scatter series with interact select by a typed key",
                ));
            }
            if !(1..=10_000).contains(&update.duration_ms) {
                return Err(fail("update animation duration must be 1 through 10000 ms"));
            }
            if self
                .callouts
                .iter()
                .any(|callout| matches!(callout.anchor, CalloutAnchor::Mark { .. }))
            {
                return Err(fail("update animation supports selection callouts only"));
            }
        }
        if let Some(timeline) = &self.timeline {
            if !self.select || !matches!(kind, Kind::Line | Kind::Scatter) || series_count != 1 {
                return Err(fail(
                    "timeline animation requires interact select and one line or scatter series",
                ));
            }
            if self.update.is_some() {
                return Err(fail("timeline and update animation cannot be combined"));
            }
            if !crate::syntax::valid_name(&timeline.column) {
                return Err(fail("timeline must name one declared f64 parameter"));
            }
            if !(16..=60_000).contains(&timeline.period_ms) {
                return Err(fail("timeline period must be 16 through 60000 ms"));
            }
        }
        if !self.guides.is_empty() {
            if !matches!(kind, Kind::Line | Kind::Scatter) {
                return Err(fail("guides require a reference line or scatter"));
            }
            if self.guides.len() > 4 {
                return Err(fail("a chart may declare up to four guides"));
            }
            for (index, guide) in self.guides.iter().enumerate() {
                if !(1..=96).contains(&guide.label.chars().take(97).count())
                    || guide.label.trim().is_empty()
                    || guide.label.chars().any(char::is_control)
                {
                    return Err(fail(
                        "guide labels need 1 through 96 non-control characters",
                    ));
                }
                let start = guide.start.get();
                let end = guide.end.map(GuideNumber::get);
                if end.is_some_and(|end| end <= start) {
                    return Err(fail("region bounds must be strictly ascending"));
                }
                if self.guides[..index].iter().any(|prior| {
                    prior.label == guide.label
                        || (prior.axis == guide.axis
                            && prior.start.get() == start
                            && prior.end.map(GuideNumber::get) == end)
                }) {
                    return Err(fail("guide labels and positions must be unique"));
                }
            }
        }
        if let Some(brush) = &self.brush {
            let Some(guide) = self.brush_region() else {
                return Err(fail("brush must name exactly one x-axis region"));
            };
            let start = guide.start.get();
            let end = guide.end.expect("checked x-axis region").get();
            let step = brush.step.get();
            validate_brush_range([start, end], step)?;
        }
        Ok(())
    }
}

impl Plot {
    pub(crate) fn supports_interaction(&self) -> bool {
        Interaction::supports_kind(self.kind)
            && !self.gpu
            && self.performance.is_none()
            && self.links.is_none()
            && self.facet.is_none()
            && self.sampling.is_none()
            && self.uncertainty.is_none()
            && self.summary.is_none()
            && self.missing != Missing::Drop
    }

    pub fn check_interaction(&self) -> VizResult<()> {
        let Some(interaction) = &self.interaction else {
            return Ok(());
        };
        let fail = |message| Diagnostic::new("E_INTERACTION", message);
        if !self.supports_interaction() {
            return Err(fail(
                "interactions require a materialized reference scatter, line, area, interval or bar with missing reject or gap and no table or layout layers",
            ));
        }
        interaction.validate(self.kind, self.marks.len())
    }

    /// Check the interaction against a typed definition, including definitions
    /// constructed directly or deserialized without a preceding parse.
    pub fn check_interaction_with_params(&self, params: &[Param]) -> VizResult<()> {
        self.check_interaction()?;
        if let Some(interaction) = &self.interaction {
            interaction.key_column(params)?;
            if let Some((_, param)) = interaction.timeline_column(params)?
                && !matches!(self.marks[0].coordinates.first(), Some(Expr::Var(column)) if *column == param.name)
            {
                return Err(Diagnostic::new(
                    "E_INTERACTION",
                    "timeline column must be the direct x coordinate of the mark",
                ));
            }
        }
        Ok(())
    }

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
