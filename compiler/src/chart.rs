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
    Surface,
    Line3d,
    Scatter3d,
    Bar3d,
}

impl Kind {
    pub fn spatial(self) -> bool {
        matches!(
            self,
            Self::Surface | Self::Line3d | Self::Scatter3d | Self::Bar3d
        )
    }
    pub fn dimensions(self) -> usize {
        match self {
            Self::Histogram => 1,
            Self::Heatmap
            | Self::Interval
            | Self::Surface
            | Self::Line3d
            | Self::Scatter3d
            | Self::Bar3d => 3,
            _ => 2,
        }
    }
    pub fn single(self) -> bool {
        matches!(
            self,
            Self::Surface | Self::Heatmap | Self::Donut | Self::Histogram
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
    pub bins: usize,
    pub marks: Vec<Mark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub performance: Option<Performance>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub links: Option<LinkedViews>,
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
