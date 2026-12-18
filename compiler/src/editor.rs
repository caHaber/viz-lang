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
    /// A null value removes the optional operation or parameter.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub nullable: bool,
    pub hint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numeric: Option<NumericControl>,
}

#[derive(Deserialize, Serialize, Clone, Debug, PartialEq)]
pub struct NumericControl {
    pub min: f64,
    pub max: f64,
    /// None means the control accepts continuous values.
    pub step: Option<f64>,
}

impl Field {
    fn with_numeric(mut self, min: f64, max: f64, step: Option<f64>) -> Self {
        self.numeric = Some(NumericControl { min, max, step });
        self
    }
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
        nullable: matches!(id, "summary/group" | "summary/order" | "facet/column"),
        hint: hint.into(),
        numeric: None,
    }
}
fn s(v: &str) -> Value {
    Value::String(v.into())
}
fn expr_source(e: &Expr) -> String {
    render_expr(e)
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
        Body::Fn(e) | Body::Kernel(e) => {
            return Ok(vec![field(
                "body",
                "Implementation",
                "Expression",
                "expression",
                s(&render_expr(e)),
                vec![],
                &format!(
                    "{}{} · preserves signature and requirements",
                    name,
                    d.signature()
                ),
            )]);
        }
        _ => {
            return Err(
                Diagnostic::new("E_EDITOR", "expected a chart, function or kernel").at(name),
            );
        }
    };
    plot.check_interaction_with_params(&d.params)
        .map_err(|error| error.at(name))?;
    let kind_choices = Kind::ALL
        .into_iter()
        .filter(|k| {
            plot.marks
                .iter()
                .all(|m| m.coordinates.len() == k.dimensions())
                && plot.interaction.as_ref().is_none_or(|interaction| {
                    Interaction::supports_kind(*k)
                        && (interaction.update.is_none() || *k == Kind::Scatter)
                        && (interaction.guides.is_empty()
                            || matches!(k, Kind::Line | Kind::Scatter))
                        && (interaction.timeline.is_none()
                            || matches!(k, Kind::Line | Kind::Scatter))
                })
                && (!k.single() || plot.marks.len() == 1)
                && (!k.diagram()
                    || (!plot.gpu && plot.performance.is_none() && plot.summary.is_none()))
        })
        .map(|kind| kind.name().to_owned())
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
            if plot.interaction.is_some() {
                vec!["reject".into(), "gap".into()]
            } else {
                vec!["reject".into(), "gap".into(), "drop".into()]
            },
            "Choose how rows with missing values are handled.",
        ),
        field(
            "backend/compute",
            "Compute",
            "Compute target",
            "select",
            s(if plot.gpu { "gpu" } else { "reference" }),
            if plot.kind.diagram() || plot.interaction.is_some() {
                vec!["reference".into()]
            } else {
                vec!["gpu".into(), "reference".into()]
            },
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
    if plot.supports_interaction() {
        let declaration = plot
            .interaction
            .as_ref()
            .map(crate::syntax::render_interaction)
            .unwrap_or_default();
        out.push(field(
            "interaction/declaration",
            "Interaction",
            "Selection, callouts and animation",
            "expression",
            s(declaration.trim_end()),
            vec![],
            if plot.interaction.as_ref().is_some_and(|interaction| interaction.brush.is_some()) {
                "Edit interaction clauses together. A brush names an x-axis region and declares a positive step."
            } else if plot.interaction.as_ref().is_some_and(|interaction| interaction.timeline.is_some()) {
                "Edit interaction clauses together. Use animate timeline by the direct f64 x column every 16 through 60000 ms."
            } else if plot.kind == Kind::Scatter && plot.marks.len() == 1 && plot.interaction.as_ref().is_some_and(|interaction| interaction.key.is_some()) {
                "Edit interaction clauses together. Use animate update with interact select by a declared i64 or String column. Clear this field to remove the clauses."
            } else {
                "Edit interaction clauses together. Use interact select by with a declared i64 or String column. Clear this field to remove the clauses."
            },
        ));
    }
    if let Some(interaction) = &plot.interaction {
        if let Some(brush) = &interaction.brush {
            let region = interaction.brush_region().expect("checked brush region");
            let regions: Vec<_> = interaction
                .guides
                .iter()
                .filter(|guide| guide.axis == GuideAxis::X && guide.end.is_some())
                .collect();
            let mut target = field(
                "interaction/brush/label",
                "Guides",
                "Brush region",
                "select",
                s(&brush.label),
                regions.iter().map(|guide| guide.label.clone()).collect(),
                "Move the brush to another checked x-axis region.",
            );
            target.hash = crate::graph::hash(&(&target.id, brush, &regions));
            out.push(target);
            let min_step = brush_inward_gap(region.start.get(), true).max(brush_inward_gap(
                region.end.expect("checked brush region").get(),
                false,
            ));
            let mut step = field(
                "interaction/brush/step",
                "Guides",
                "Brush step",
                "number",
                serde_json::json!(brush.step),
                vec![],
                "Set the step in chart-axis units. It must span one inward f64 gap at each endpoint.",
            )
            .with_numeric(min_step, f64::MAX, None);
            step.hash = crate::graph::hash(&(&step.id, brush, region));
            out.push(step);
        }
        for (index, guide) in interaction.guides.iter().enumerate() {
            let mut guide_field = |property: &str, title: &str, control, value, choices, hint| {
                let id = format!("interaction/guide/{index}/{property}");
                let label = format!("{title} · {}", guide.label);
                let mut descriptor = field(&id, "Guides", &label, control, value, choices, hint);
                if control == "number" {
                    descriptor = descriptor.with_numeric(f64::MIN, f64::MAX, None);
                }
                // Bind indexed fields to the entire guide so an edit cannot
                // move to a different guide after a reorder or replacement.
                descriptor.hash = crate::graph::hash(&(id, guide, &descriptor.value));
                out.push(descriptor);
            };
            let start = if guide.end.is_some() {
                "Start"
            } else {
                "Position"
            };
            guide_field(
                "label",
                "Label",
                "text",
                s(&guide.label),
                vec![],
                "Set the visible guide label.",
            );
            guide_field(
                "axis",
                "Axis",
                "select",
                s(guide.axis.name()),
                vec!["x".into(), "y".into()],
                "Use the units of this axis.",
            );
            guide_field(
                "start",
                start,
                "number",
                serde_json::json!(guide.start),
                vec![],
                "Set the position in chart units.",
            );
            if let Some(value) = guide.end {
                guide_field(
                    "end",
                    "End",
                    "number",
                    serde_json::json!(value),
                    vec![],
                    "Set the region's upper bound in chart units.",
                );
            }
        }
    }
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
        for (id, label, value) in [
            ("links/bin", "Bin function", &l.bin),
            ("links/selection", "Selection function", &l.selection),
        ] {
            let choices = p
                .keys()
                .filter(|name| {
                    let mut trial = l.clone();
                    if id == "links/bin" {
                        trial.bin.clone_from(name);
                    } else {
                        trial.selection.clone_from(name);
                    }
                    trial.compile(p).is_ok()
                })
                .cloned()
                .collect();
            out.push(field(id, "Linked views", label, "select", s(value), choices,
                "Choose a checked helper from this program. Inspect its expression with viz fields."));
        }
        let normalization = std::iter::once(crate::LINKED_NORMALIZATION.to_owned())
            .chain(
                p.keys()
                    .filter(|name| crate::LinkedNormalization::compile(p, name).is_ok())
                    .cloned(),
            )
            .collect();
        out.push(field(
            "links/normalization",
            "Linked views",
            "Coordinate normalization",
            "select",
            s(l.normalization
                .as_deref()
                .unwrap_or(crate::LINKED_NORMALIZATION)),
            normalization,
            "Choose a checked unit quotient for the expanded device bounds.",
        ));
        out.push(
            field(
                "links/bins",
                "Linked views",
                "Histogram bins",
                "number",
                Value::from(l.bins),
                vec![],
                "Choose 4 through 128 bins.",
            )
            .with_numeric(4.0, 128.0, Some(1.0)),
        );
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
    if plot.kind.unit_axes().is_some()
        && !plot
            .summary
            .as_ref()
            .is_some_and(|summary| summary.group.is_some())
    {
        out.push(field(
            "presentation/units",
            "Presentation",
            "Axis units",
            "text",
            s(&plot.units.as_ref().map(crate::syntax::axis_units_text).unwrap_or_default()),
            vec![],
            "Enter quoted units in axis order, such as \"cm\", \"cm\". An empty field clears the declaration.",
        ));
    }
    if plot.interaction.is_none() && plot.reference_line_layer_allowed(&d.params) {
        let facet_columns = d
            .params
            .iter()
            .filter(|param| param.ty == Type::String)
            .map(|param| param.name.clone())
            .collect::<Vec<_>>();
        if plot.summary.is_none() && plot.sampling.is_none() && !facet_columns.is_empty() {
            out.push(field(
                "facet/column",
                "Data",
                "Facet column",
                "select",
                plot.facet.as_ref().map_or(Value::Null, |name| s(name)),
                facet_columns,
                "Group up to four line panels by a String column.",
            ));
        }
        out.push(field(
            "uncertainty/bounds",
            "Data",
            "Uncertainty bounds",
            "text",
            s(&plot
                .uncertainty
                .as_ref()
                .map(|[lower, upper]| format!("{}, {}", render_expr(lower), render_expr(upper)))
                .unwrap_or_default()),
            vec![],
            "Enter lower and upper expressions separated by a comma. Clear to remove the band.",
        ));
    }
    if plot.interaction.is_none() && plot.sampling_allowed(&d.params) {
        out.push(
            field(
                "sampling/budget",
                "Data",
                "Line sample budget",
                "number",
                Value::from(plot.sampling.map_or(0, |option| option.budget) as u64),
                vec![],
                "Set a reference min/max budget for the line and any uncertainty band, or use 0 to disable sampling.",
            )
            .with_numeric(0.0, webgpu::MAX_PAIRS as f64, Some(1.0)),
        );
    }
    if matches!(plot.kind, Kind::Histogram) {
        out.push(
            field(
                "presentation/bins",
                "Presentation",
                "Bin count",
                "number",
                Value::from(plot.bins as u64),
                vec![],
                "Set the number of histogram bins.",
            )
            .with_numeric(1.0, 200.0, Some(1.0)),
        );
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
                &format!("{} {} expression", m.name, plot.kind.channels()[j]),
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
            let prefix = format!("summary/reducers/{}", a.alias);
            let mut choices = vec![
                "count", "sum", "mean", "min", "max", "median", "sd", "se", "q1", "q3",
            ];
            if !plot.gpu && a.column.is_some() {
                choices.push("quantile");
            }
            let kind = match a.kind {
                Statistic::Quantile(_) => "quantile".into(),
                other => format!("{other:?}").to_lowercase(),
            };
            out.push(field(
                &format!("{prefix}/statistic"),
                "Summary",
                &format!("{} statistic", a.alias),
                "select",
                s(&kind),
                choices.into_iter().map(str::to_owned).collect(),
                "Choose how this summary value is calculated.",
            ));
            if let Statistic::Quantile(bits) = a.kind {
                out.push(
                    field(
                        &format!("{prefix}/probability"),
                        "Summary",
                        &format!("{} quantile probability", a.alias),
                        "number",
                        Value::from(f64::from_bits(bits)),
                        vec![],
                        "Enter a finite probability from 0 through 1.",
                    )
                    .with_numeric(0.0, 1.0, None),
                );
            }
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
    if edits
        .iter()
        .any(|edit| edit.id == "interaction/declaration")
        && edits.iter().any(|edit| {
            edit.id.starts_with("interaction/guide/") || edit.id.starts_with("interaction/brush/")
        })
    {
        return Err(bad(
            "edit the interaction declaration separately from guide and brush fields",
        ));
    }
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
    if let Body::Fn(body) | Body::Kernel(body) = &mut d.body {
        if let Some(edit) = edits.first() {
            *body = parse_expression(
                edit.value
                    .as_str()
                    .ok_or_else(|| bad("expected an expression"))?,
            )?;
            if parse(&render(&candidate))? != candidate {
                return Err(bad("expression cannot be represented as source"));
            }
        }
        return Ok(candidate);
    }
    let plot = match &mut d.body {
        Body::Chart(x) => x,
        _ => unreachable!(),
    };
    for e in edits {
        let f = available.iter().find(|f| f.id == e.id).unwrap();
        let val = e.value.as_str().unwrap_or("");
        if f.control != "number" && !e.value.is_string() && !(e.value.is_null() && f.nullable) {
            return Err(bad("field value has the wrong type"));
        }
        if f.control == "number" && !e.value.is_number() {
            return Err(bad("field value must be a number"));
        }
        if f.control == "select" && !e.value.is_null() && !f.choices.iter().any(|x| x == val) {
            return Err(bad("choice is not available for this field"));
        }
        if let Some(path) = e.id.strip_prefix("interaction/guide/") {
            let (index, property) = path
                .split_once('/')
                .ok_or_else(|| bad("invalid guide field"))?;
            let index = index
                .parse::<usize>()
                .map_err(|_| bad("invalid guide index"))?;
            let interaction = plot
                .interaction
                .as_mut()
                .ok_or_else(|| bad("guide is unavailable"))?;
            let guide = interaction
                .guides
                .get_mut(index)
                .ok_or_else(|| bad("guide is unavailable"))?;
            match property {
                "label" => {
                    // A brush names its region by label, and its own label field only offers
                    // regions present before the edit, so the brush follows a renamed region.
                    if let Some(brush) = interaction
                        .brush
                        .as_mut()
                        .filter(|brush| brush.label == guide.label)
                    {
                        brush.label = val.into();
                    }
                    guide.label = val.into();
                }
                "axis" => {
                    guide.axis = if val == "x" {
                        GuideAxis::X
                    } else {
                        GuideAxis::Y
                    }
                }
                "start" | "end" => {
                    let coordinate = GuideNumber::new(
                        e.value
                            .as_f64()
                            .ok_or_else(|| bad("expected a finite guide coordinate"))?,
                    )?;
                    if property == "start" {
                        guide.start = coordinate;
                    } else {
                        guide.end = Some(coordinate);
                    }
                }
                _ => return Err(bad("invalid guide field")),
            }
            continue;
        }
        if let Some(property) = e.id.strip_prefix("interaction/brush/") {
            let brush = plot
                .interaction
                .as_mut()
                .and_then(|interaction| interaction.brush.as_mut())
                .ok_or_else(|| bad("brush is unavailable"))?;
            match property {
                "label" => brush.label = val.into(),
                "step" => {
                    brush.step = GuideNumber::new(
                        e.value
                            .as_f64()
                            .ok_or_else(|| bad("expected a finite brush step"))?,
                    )?;
                }
                _ => return Err(bad("invalid brush field")),
            }
            continue;
        }
        if e.value == f.value {
            continue;
        }
        match e.id.as_str() {
            "links/bin"
            | "links/selection"
            | "links/normalization"
            | "links/horizontal"
            | "links/vertical"
            | "links/histogram"
            | "links/bins" => {
                let links = plot
                    .links
                    .as_mut()
                    .ok_or_else(|| bad("linked views are unavailable"))?;
                match e.id.as_str() {
                    "links/bin" => links.bin = val.into(),
                    "links/selection" => links.selection = val.into(),
                    "links/normalization" => {
                        links.normalization =
                            (val != crate::LINKED_NORMALIZATION).then(|| val.into());
                    }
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
            "interaction/declaration" => plot.interaction = crate::syntax::parse_interaction(val)?,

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
                plot.kind = Kind::ALL
                    .into_iter()
                    .find(|kind| kind.name() == val)
                    .ok_or_else(|| bad("unknown chart kind"))?;
            }
            "facet/column" => plot.facet = e.value.as_str().map(str::to_owned),
            "uncertainty/bounds" => {
                plot.uncertainty = crate::syntax::parse_uncertainty_bounds(val)?
            }
            "sampling/budget" => {
                let budget = e
                    .value
                    .as_u64()
                    .filter(|budget| *budget <= webgpu::MAX_PAIRS as u64)
                    .ok_or_else(|| bad("sample budget must be between 0 and 50,000"))?
                    as usize;
                plot.sampling = (budget != 0).then_some(Sampling { budget });
            }
            "presentation/bins" => {
                plot.bins = e
                    .value
                    .as_u64()
                    .filter(|x| *x > 0 && *x <= 200)
                    .ok_or_else(|| bad("bin count must be between 1 and 200"))?
                    as usize;
            }
            "presentation/units" => plot.units = crate::syntax::parse_axis_units(val)?,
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
                let (alias, field) = id["summary/reducers/".len()..]
                    .rsplit_once('/')
                    .ok_or_else(|| bad("invalid summary field"))?;
                let sm = plot
                    .summary
                    .as_mut()
                    .ok_or_else(|| bad("summary is unavailable"))?;
                let a = sm
                    .aggregates
                    .iter_mut()
                    .find(|a| a.alias == alias)
                    .ok_or_else(|| bad("summary value does not exist"))?;
                if field == "probability" {
                    if !matches!(a.kind, Statistic::Quantile(_)) {
                        return Err(bad("probability belongs to a quantile"));
                    }
                    let probability = e
                        .value
                        .as_f64()
                        .ok_or_else(|| bad("expected a quantile probability"))?;
                    a.kind = Statistic::quantile(probability)?;
                } else {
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
                        "quantile" => Statistic::quantile(a.kind.probability().unwrap_or(0.5))?,
                        _ => return Err(bad("unknown statistic")),
                    };
                }
            }
            _ => return Err(bad("field cannot be edited")),
        }
    }
    plot.check_units()?;
    plot.check_sampling(&d.params)?;
    plot.check_line_layers(&d.params)?;
    plot.check_interaction_with_params(&d.params)
        .map_err(|error| error.at(name))?;
    // Check the edited projection too. AST updates must satisfy syntax-only
    // constraints (unique labels and bin ranges) and be exportable as text.
    if parse(&render(&candidate))? != candidate {
        return Err(bad("edit cannot be represented as source"));
    }
    Ok(candidate)
}
