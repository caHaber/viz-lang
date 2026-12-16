//! Typed, hash-guarded edits for chart definitions.
use crate::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct FieldEdit {
    pub id: String,
    pub hash: String,
    pub value: Value,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct Field {
    pub id: String,
    pub hash: String,
    pub group: String,
    pub label: String,
    pub control: String,
    pub value: Value,
    pub choices: Vec<String>,
    pub hint: String,
}

fn field(
    id: &str,
    group: &str,
    label: &str,
    control: &str,
    value: Value,
    choices: Vec<String>,
    hint: &str,
) -> Field {
    let hash = crate::graph::hash(&(id, &value));
    Field {
        id: id.into(),
        hash,
        group: group.into(),
        label: label.into(),
        control: control.into(),
        value,
        choices,
        hint: hint.into(),
    }
}
fn s(v: &str) -> Value {
    Value::String(v.into())
}
fn expr_source(e: &Expr) -> String {
    render_expr(e)
}
fn kinds() -> Vec<String> {
    [
        "interval",
        "line",
        "area",
        "bar",
        "scatter",
        "histogram",
        "heatmap",
        "donut",
        "surface",
        "line3d",
        "scatter3d",
        "bar3d",
    ]
    .iter()
    .map(|x| x.to_string())
    .collect()
}

pub fn fields(p: &Program, facts: &BTreeMap<String, Fact>, name: &str) -> VizResult<Vec<Field>> {
    let d = p
        .get(name)
        .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such definition").at(name))?;
    if !facts.contains_key(name) {
        return Err(Diagnostic::new("E_FACT", "missing checked definition fact").at(name));
    }
    let plot = match &d.body {
        Body::Chart(x) => x,
        _ => return Err(Diagnostic::new("E_EDITOR", "field editing expects a chart").at(name)),
    };
    let kind_choices = kinds()
        .into_iter()
        .filter(|name| {
            let k = match name.as_str() {
                "interval" => Kind::Interval,
                "line" => Kind::Line,
                "area" => Kind::Area,
                "bar" => Kind::Bar,
                "scatter" => Kind::Scatter,
                "histogram" => Kind::Histogram,
                "heatmap" => Kind::Heatmap,
                "donut" => Kind::Donut,
                "surface" => Kind::Surface,
                "line3d" => Kind::Line3d,
                "scatter3d" => Kind::Scatter3d,
                _ => Kind::Bar3d,
            };
            plot.marks
                .iter()
                .all(|m| m.coordinates.len() == k.dimensions())
                && (!k.single() || plot.marks.len() == 1)
        })
        .collect();
    let mut out = vec![
        field(
            "presentation/title",
            "Presentation",
            "Chart title",
            "text",
            s(&plot.title),
            vec![],
            "Set the title shown above the chart.",
        ),
        field(
            "missing",
            "Data",
            "Missing values",
            "select",
            s(&format!("{:?}", plot.missing).to_lowercase()),
            vec!["reject".into(), "gap".into(), "drop".into()],
            "Choose how rows with missing values are handled.",
        ),
        field(
            "backend/compute",
            "Compute",
            "Compute target",
            "select",
            s(if plot.gpu { "gpu" } else { "reference" }),
            vec!["gpu".into(), "reference".into()],
            "Choose GPU compute or the reference implementation.",
        ),
        field(
            "presentation/kind",
            "Presentation",
            "Chart kind",
            "select",
            s(plot.kind.name()),
            kind_choices,
            "Choose a chart kind supported by the current coordinate dimensions.",
        ),
    ];
    if let Some(l) = &plot.links {
        for (id, label, axis) in [
            ("links/horizontal", "Projection horizontal", l.projection[0]),
            ("links/vertical", "Projection vertical", l.projection[1]),
            ("links/histogram", "Histogram channel", l.histogram),
        ] {
            out.push(field(
                id,
                "Linked views",
                label,
                "select",
                s(axis.name()),
                vec!["x".into(), "y".into(), "z".into()],
                "Use the transformed X, Y or Z coordinate.",
            ));
        }
        out.push(field(
            "links/bins",
            "Linked views",
            "Histogram bins",
            "number",
            Value::from(l.bins),
            vec![],
            "Choose 4 through 128 bins.",
        ));
    }
    for i in 0..3 {
        out.push(field(
            &format!("presentation/axes/{i}"),
            "Presentation",
            ["Horizontal axis", "Vertical axis", "Depth axis"][i],
            "text",
            s(&plot.axes[i]),
            vec![],
            "Set the label shown for this axis.",
        ));
    }
    if matches!(plot.kind, Kind::Histogram) {
        out.push(field(
            "presentation/bins",
            "Presentation",
            "Bin count",
            "number",
            Value::from(plot.bins as u64),
            vec![],
            "Set the number of histogram bins.",
        ));
    }
    for (i, m) in plot.marks.iter().enumerate() {
        out.push(field(
            &format!("marks/{i}/name"),
            "Series",
            "Series name",
            "text",
            s(&m.name),
            vec![],
            "Set the name used to identify this series.",
        ));
        for (j, e) in m.coordinates.iter().enumerate() {
            let c = ["x", "y", "z"][j.min(2)];
            let choices = d.params.iter().map(|x| x.name.clone()).collect();
            out.push(field(
                &format!("marks/{i}/{c}"),
                "Series",
                &format!("{} {c} expression", m.name),
                "expression",
                s(&expr_source(e)),
                choices,
                "Enter an expression using chart columns and available functions.",
            ));
        }
        if plot.summary.is_none() {
            out.push(field(
                &format!("marks/{i}/when"),
                "Series",
                &format!("{} visibility condition", m.name),
                "expression",
                s(&m.when.as_ref().map(expr_source).unwrap_or_default()),
                d.params.iter().map(|x| x.name.clone()).collect(),
                "Enter a condition, or leave empty to show every row.",
            ));
        }
    }
    if let Some(sm) = &plot.summary {
        out.push(field(
            "summary/group",
            "Summary",
            "Group rows by",
            "select",
            sm.group.as_ref().map(|x| s(x)).unwrap_or(Value::Null),
            d.params.iter().map(|x| x.name.clone()).collect(),
            "Choose a column that identifies each group, or clear the selection.",
        ));
        out.push(field(
            "summary/order",
            "Summary",
            "Order groups by",
            "select",
            sm.sort.as_ref().map(|x| s(x)).unwrap_or(Value::Null),
            sm.aggregates.iter().map(|x| x.alias.clone()).collect(),
            "Choose a summary value for ordering, or clear the selection.",
        ));
        for a in &sm.aggregates {
            out.push(field(
                &format!("summary/reducers/{}/statistic", a.alias),
                "Summary",
                &format!("{} statistic", a.alias),
                "select",
                s(&format!("{:?}", a.kind).to_lowercase()),
                [
                    "count", "sum", "mean", "min", "max", "median", "sd", "se", "q1", "q3",
                ]
                .iter()
                .map(|x| x.to_string())
                .collect(),
                "Choose how this summary value is calculated.",
            ));
        }
    }
    Ok(out)
}

fn bad(msg: &str) -> Diagnostic {
    Diagnostic::new("E_EDIT", msg)
}

pub fn edit(
    p: &Program,
    facts: &BTreeMap<String, Fact>,
    name: &str,
    edits: &[FieldEdit],
) -> VizResult<Program> {
    let available = fields(p, facts, name)?;
    let mut seen = BTreeSet::new();
    for e in edits {
        if !seen.insert(e.id.as_str()) {
            return Err(bad("the same field appears more than once"));
        }
        let f = available
            .iter()
            .find(|f| f.id == e.id)
            .ok_or_else(|| bad("field does not exist"))?;
        if f.hash != e.hash {
            return Err(bad("field changed since it was read"));
        }
    }
    let mut candidate = p.clone();
    let d = candidate.get_mut(name).unwrap();
    let plot = match &mut d.body {
        Body::Chart(x) => x,
        _ => unreachable!(),
    };
    for e in edits {
        let f = available.iter().find(|f| f.id == e.id).unwrap();
        let val = e.value.as_str().unwrap_or("");
        if f.control != "number"
            && !e.value.is_string()
            && !(e.value.is_null() && (e.id == "summary/group" || e.id == "summary/order"))
        {
            return Err(bad("field value has the wrong type"));
        }
        if f.control == "number" && !e.value.is_number() {
            return Err(bad("field value must be a number"));
        }
        if f.control == "select" && !e.value.is_null() && !f.choices.iter().any(|x| x == val) {
            return Err(bad("choice is not available for this field"));
        }
        if e.value == f.value {
            continue;
        }
        match e.id.as_str() {
            "links/horizontal" | "links/vertical" | "links/histogram" | "links/bins" => {
                let links = plot
                    .links
                    .as_mut()
                    .ok_or_else(|| bad("linked views are unavailable"))?;
                match e.id.as_str() {
                    "links/horizontal" => links.projection[0] = Axis::from_name(val)?,
                    "links/vertical" => links.projection[1] = Axis::from_name(val)?,
                    "links/histogram" => links.histogram = Axis::from_name(val)?,
                    _ => {
                        links.bins = e
                            .value
                            .as_u64()
                            .filter(|n| (4..=128).contains(n))
                            .ok_or_else(|| bad("choose 4 through 128 bins"))?
                            as u32
                    }
                }
            }
            "presentation/title" => plot.title = val.into(),
            "missing" => {
                plot.missing = match val {
                    "reject" => Missing::Reject,
                    "gap" => Missing::Gap,
                    "drop" => Missing::Drop,
                    _ => return Err(bad("unknown missing value policy")),
                }
            }
            "backend/compute" => {
                plot.gpu = match val {
                    "gpu" => true,
                    "reference" => false,
                    _ => return Err(bad("unknown compute target")),
                }
            }
            "presentation/kind" => {
                plot.kind = match val {
                    "interval" => Kind::Interval,
                    "line" => Kind::Line,
                    "area" => Kind::Area,
                    "bar" => Kind::Bar,
                    "scatter" => Kind::Scatter,
                    "histogram" => Kind::Histogram,
                    "heatmap" => Kind::Heatmap,
                    "donut" => Kind::Donut,
                    "surface" => Kind::Surface,
                    "line3d" => Kind::Line3d,
                    "scatter3d" => Kind::Scatter3d,
                    "bar3d" => Kind::Bar3d,
                    _ => return Err(bad("unknown chart kind")),
                }
            }
            "presentation/bins" => {
                plot.bins = e
                    .value
                    .as_u64()
                    .filter(|x| *x > 0 && *x <= 200)
                    .ok_or_else(|| bad("bin count must be between 1 and 200"))?
                    as usize;
            }
            "presentation/axes/0" => plot.axes[0] = val.into(),
            "presentation/axes/1" => plot.axes[1] = val.into(),
            "presentation/axes/2" => plot.axes[2] = val.into(),
            id if id.starts_with("marks/") => {
                let parts = id.split('/').collect::<Vec<_>>();
                let i: usize = parts[1].parse().map_err(|_| bad("invalid series field"))?;
                let m = plot
                    .marks
                    .get_mut(i)
                    .ok_or_else(|| bad("series no longer exists"))?;
                match parts[2] {
                    "name" => m.name = val.into(),
                    "when" => {
                        m.when = if val.is_empty() {
                            None
                        } else {
                            Some(parse_expression(val)?)
                        }
                    }
                    c => {
                        let j = match c {
                            "x" => 0,
                            "y" => 1,
                            "z" => 2,
                            _ => return Err(bad("unknown coordinate")),
                        };
                        if j >= m.coordinates.len() {
                            return Err(bad("coordinate is not used by this series"));
                        }
                        m.coordinates[j] = parse_expression(val)?;
                    }
                }
            }
            "summary/group" => {
                let sm = plot
                    .summary
                    .as_mut()
                    .ok_or_else(|| bad("summary is unavailable"))?;
                sm.group = if e.value.is_null() {
                    None
                } else {
                    Some(val.into())
                };
            }
            "summary/order" => {
                let sm = plot
                    .summary
                    .as_mut()
                    .ok_or_else(|| bad("summary is unavailable"))?;
                sm.sort = if e.value.is_null() {
                    None
                } else {
                    Some(val.into())
                };
            }
            id if id.starts_with("summary/reducers/") => {
                let alias = id
                    .trim_start_matches("summary/reducers/")
                    .trim_end_matches("/statistic");
                let sm = plot
                    .summary
                    .as_mut()
                    .ok_or_else(|| bad("summary is unavailable"))?;
                let a = sm
                    .aggregates
                    .iter_mut()
                    .find(|a| a.alias == alias)
                    .ok_or_else(|| bad("summary value does not exist"))?;
                a.kind = match val {
                    "count" => Statistic::Count,
                    "sum" => Statistic::Sum,
                    "mean" => Statistic::Mean,
                    "min" => Statistic::Min,
                    "max" => Statistic::Max,
                    "median" => Statistic::Median,
                    "sd" => Statistic::Sd,
                    "se" => Statistic::Se,
                    "q1" => Statistic::Q1,
                    "q3" => Statistic::Q3,
                    _ => return Err(bad("unknown statistic")),
                };
            }
            _ => return Err(bad("field cannot be edited")),
        }
    }
    // Check the edited projection too. AST updates must satisfy syntax-only
    // constraints (unique labels and bin ranges) and be exportable as text.
    if parse(&render(&candidate))? != candidate {
        return Err(bad("edit cannot be represented as source"));
    }
    Ok(candidate)
}
