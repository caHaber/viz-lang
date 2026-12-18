//! Validate materialized interactions and place static callouts in CSS pixels.
use crate::{Chart, Scene, plane};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashMap;
use viz_lang_compiler::{CalloutAnchor, Diagnostic, GuideAxis, VizResult};
use viz_lang_compiler::{Param, Plot, Table, Type};

#[derive(Debug, Serialize)]
pub struct CalloutPlacement {
    pub series: usize,
    pub index: usize,
    pub label: String,
    pub text: String,
    pub point: [f32; 2],
    /// Endpoint of the leader on the box perimeter.
    pub leader: [f32; 2],
    /// The fitted text is centered within these edges.
    pub bounds: [f32; 4],
}

/// Visibility in the projected CSS-pixel geometry, before browser rasterization.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum GuideVisibility {
    Visible,
    Clipped,
    Outside,
    BelowResolution,
}

/// Checked guide values and their clipped CSS-pixel position. A vertical or
/// horizontal rule has a degenerate bounding box; an invisible guide has none.
#[derive(Debug, Serialize)]
pub struct GuidePlacement {
    pub label: String,
    pub axis: GuideAxis,
    pub start: f64,
    pub end: Option<f64>,
    /// True when either original endpoint was outside the domain, even
    /// when the remaining interval is below resolution.
    pub clipped: bool,
    pub visibility: GuideVisibility,
    pub bounds: Option<[f32; 4]>,
}

fn error(message: &str) -> Diagnostic {
    Diagnostic::new("E_INTERACTION", message)
}

fn anchor_error(series: usize, index: usize, reason: &str) -> Diagnostic {
    error(&format!("callout mark({series}, {index}) {reason}"))
        .details(serde_json::json!({"series":series,"index":index}))
}

/// A decimal string carries an exact signed integer through JSON.parse, even
/// outside the range of JavaScript's Number. Strings retain their original
/// spelling. The two namespaces are distinct in every host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SelectionKeyType {
    I64,
    String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectionKeys {
    pub column: String,
    pub kind: SelectionKeyType,
    pub values: Vec<String>,
}

pub(crate) fn keys(
    plot: &Plot,
    params: &[Param],
    table: &Table,
) -> VizResult<Option<SelectionKeys>> {
    let Some(spec) = &plot.interaction else {
        return Ok(None);
    };
    let Some((column, key)) = spec.key_column(params)? else {
        return Ok(None);
    };
    let kind = match key.ty {
        Type::I64 => SelectionKeyType::I64,
        Type::String => SelectionKeyType::String,
        _ => return Err(error("invalid selection key type")),
    };
    // Interactive plots retain the original slots. Check gaps and filtered
    // slots too, so a different filter cannot make an ambiguous key valid.
    if table.dropped != 0
        || table.retained.len() != table.rows.len()
        || !table.retained.iter().copied().eq(0..table.rows.len())
    {
        return Err(error("selection keys require original input slots"));
    }
    let values = table
        .rows
        .iter()
        .enumerate()
        .map(|(row, fields)| {
            let value = fields.get(column);
            match kind {
                SelectionKeyType::I64 => value.and_then(|v| v.as_i64()).map(|i| i.to_string()),
                SelectionKeyType::String => value.and_then(|v| v.as_str()).map(str::to_owned),
            }
            .ok_or_else(|| {
                error("every input slot needs a non-null selection key")
                    .details(json!({"row":row,"column":key.name}))
            })
        })
        .collect::<VizResult<Vec<_>>>()?;
    Ok(Some(SelectionKeys {
        kind,
        column: key.name.clone(),
        values,
    }))
}

/// Timed observation counts. Duration is the span in the declared x input's
/// units; period_ms is the wall-clock delay between successive playback slots.
#[derive(Debug, Serialize)]
pub struct TimelineSummary {
    pub period_ms: u32,
    pub frames: usize,
    pub gaps: usize,
    pub duration: f64,
}

pub(crate) fn frame_times(
    plot: &Plot,
    params: &[Param],
    table: &Table,
) -> VizResult<Option<Vec<f64>>> {
    let Some(spec) = &plot.interaction else {
        return Ok(None);
    };
    let Some((column, param)) = spec.timeline_column(params)? else {
        return Ok(None);
    };
    if table.dropped != 0 || !table.retained.iter().copied().eq(0..table.rows.len()) {
        return Err(error("a timeline requires every original input slot"));
    }
    validate_frame_count(table.rows.len())?;
    let times = table
        .rows
        .iter()
        .enumerate()
        .map(|(row, fields)| {
            fields
                .get(column)
                .and_then(|cell| cell.as_f64())
                .filter(|time| time.is_finite())
                .ok_or_else(|| {
                    error("every timeline input slot needs a finite time")
                        .details(json!({"row":row,"column":param.name}))
                })
        })
        .collect::<VizResult<Vec<_>>>()?;
    Ok(Some(times))
}

fn validate_frame_count(frames: usize) -> VizResult<()> {
    if !(1..=crate::MAX_POINTS).contains(&frames) {
        return Err(error(
            "a timeline requires 1 through 50,000 original input slots",
        ));
    }
    Ok(())
}

pub(crate) fn timeline_summary(chart: &Chart) -> VizResult<Option<TimelineSummary>> {
    let descriptor = chart
        .interaction
        .as_ref()
        .and_then(|spec| spec.timeline.as_ref().map(|timeline| (spec, timeline)));
    let (spec, timeline, times) = match (descriptor, &chart.frame_times) {
        (None, None) => return Ok(None),
        (Some((spec, timeline)), Some(times)) => (spec, timeline, times),
        _ => {
            return Err(error(
                "timeline declaration and frame times must both be present",
            ));
        }
    };
    let [series] = chart.series.as_slice() else {
        return Err(error("timeline times require one projected series"));
    };
    spec.validate(chart.kind, 1)?;
    if !chart.facets.is_empty() || chart.uncertainty.is_some() {
        return Err(error(
            "a timeline requires a plain materialized reference chart",
        ));
    }
    validate_frame_count(times.len())?;
    if times.len() != series.points.len() {
        return Err(error(
            "timeline times must match the original projected slots",
        ));
    }
    let mut previous = None;
    let mut gaps = 0;
    for (slot, (&time, point)) in times.iter().zip(&series.points).enumerate() {
        if !time.is_finite() || previous.is_some_and(|last| time <= last) {
            return Err(
                error("timeline times must be finite and strictly increasing")
                    .details(json!({"row":slot,"column":timeline.column})),
            );
        }
        if let Some(point) = point {
            if time.to_bits() != point[0].to_bits() {
                return Err(
                    error("timeline time disagrees with the projected x coordinate")
                        .details(json!({"row":slot,"column":timeline.column})),
                );
            }
        } else {
            gaps += 1;
        }
        previous = Some(time);
    }
    let duration = times[times.len() - 1] - times[0];
    if !duration.is_finite() {
        return Err(error("timeline observation span must be finite"));
    }
    Ok(Some(TimelineSummary {
        period_ms: timeline.period_ms,
        frames: times.len(),
        gaps,
        duration,
    }))
}

fn validate_keys(chart: &Chart) -> VizResult<()> {
    let declared = chart
        .interaction
        .as_ref()
        .and_then(|spec| spec.key.as_deref());
    let Some(keys) = &chart.selection_keys else {
        if declared.is_some() {
            return Err(error("missing selection keys"));
        }
        return Ok(());
    };
    if declared != Some(&keys.column)
        || !viz_lang_compiler::valid_name(&keys.column)
        || chart
            .series
            .iter()
            .any(|s| s.points.len() != keys.values.len())
    {
        return Err(error(
            "selection keys must match the declared column and each projected slot",
        ));
    }
    let mut seen = HashMap::with_capacity(keys.values.len());
    for (row, value) in keys.values.iter().enumerate() {
        if keys.kind == SelectionKeyType::I64
            && !value.parse::<i64>().is_ok_and(|n| n.to_string() == *value)
        {
            return Err(error("expected an exact decimal i64 selection key")
                .details(json!({"row":row,"column":keys.column})));
        }
        if let Some(first) = seen.insert(value, row) {
            return Err(error("selection keys must be unique")
                .details(json!({"row":row,"first_row":first,"column":keys.column})));
        }
    }
    Ok(())
}

pub(crate) fn validate(chart: &Chart) -> VizResult<()> {
    validate_keys(chart)?;
    let timeline = timeline_summary(chart)?;
    let Some(interaction) = &chart.interaction else {
        return Ok(());
    };
    if !chart.facets.is_empty() || chart.uncertainty.is_some() {
        return Err(error(
            "interactions require a plain materialized reference chart",
        ));
    }
    if timeline.is_none() {
        interaction.validate(chart.kind, chart.series.len())?;
    }
    for callout in &interaction.callouts {
        match callout.anchor {
            CalloutAnchor::Mark { series, index } => {
                match chart.series.get(series).and_then(|s| s.points.get(index)) {
                    None => {
                        return Err(anchor_error(
                            series,
                            index,
                            "does not name an existing slot",
                        ));
                    }
                    Some(None) => return Err(anchor_error(series, index, "points to a gap")),
                    Some(Some(_)) => {}
                }
            }
            CalloutAnchor::Selection => {}
        }
    }
    Ok(())
}

type Bounds = [f32; 4];

fn overlap(a: Bounds, b: Bounds) -> f32 {
    (a[2].min(b[2]) - a[0].max(b[0])).max(0.) * (a[3].min(b[3]) - a[1].max(b[1])).max(0.)
}

fn contains([l, t, r, b]: Bounds, [x, y]: [f32; 2]) -> bool {
    (l..=r).contains(&x) && (t..=b).contains(&y)
}

fn leader([l, t, r, b]: Bounds, [x, y]: [f32; 2]) -> [f32; 2] {
    if contains([l, t, r, b], [x, y]) {
        // Choose the nearest edge even when the fallback box covers its anchor.
        [[l, y], [r, y], [x, t], [x, b]]
            .into_iter()
            .min_by(|a, b| {
                (a[0] - x)
                    .hypot(a[1] - y)
                    .total_cmp(&(b[0] - x).hypot(b[1] - y))
            })
            .expect("four edges")
    } else {
        [x.clamp(l, r), y.clamp(t, b)]
    }
}

pub(crate) fn place(
    chart: &Chart,
    scene: &Scene,
    [w, h]: [f32; 2],
) -> VizResult<Vec<CalloutPlacement>> {
    let Some(interaction) = &chart.interaction else {
        return Ok(Vec::new());
    };
    let mut anchors = Vec::new();
    for callout in &interaction.callouts {
        let CalloutAnchor::Mark { series, index } = callout.anchor else {
            continue;
        };
        let point = scene
            .hits
            .iter()
            .find(|hit| hit.series == series && hit.index == index)
            .map(|hit| [hit.pos[0], hit.pos[1]])
            .filter(|&point| contains([0., 0., w, h], point))
            .ok_or_else(|| anchor_error(series, index, "does not have a visible chart position"))?;
        anchors.push((series, index, &callout.label, point));
    }
    if anchors.is_empty() {
        return Ok(Vec::new());
    }
    // Project occupied screen cells once. A fixed 2 KiB mask makes the
    // candidate cost independent of observation count, including dense lines.
    // Named anchors and label boxes are checked separately at full precision.
    let column = |x: f32| (x * 128. / w).clamp(0., 127.) as usize;
    let row = |y: f32| (y * 128. / h).clamp(0., 127.) as usize;
    let mut occupied = [0_u128; 128];
    for hit in &scene.hits {
        occupied[row(hit.pos[1])] |= 1 << column(hit.pos[0]);
    }
    let covers_point = |[l, t, r, b]: Bounds| {
        let mask = (u128::MAX << column(l - 5.)) & (u128::MAX >> (127 - column(r + 5.)));
        occupied[row(t - 5.)..=row(b + 5.)]
            .iter()
            .any(|bits| bits & mask != 0)
    };
    let labels = scene
        .labels
        .iter()
        .map(|label| {
            let [x, y, _] = label.pos;
            let width = plane::width(&label.text);
            let left = match label.align.as_str() {
                "right" => x - width,
                "center" => x - width / 2.,
                _ => x,
            };
            [left, y - 8., left + width, y + 8.]
        })
        .collect::<Vec<_>>();
    let mut placed: Vec<CalloutPlacement> = Vec::with_capacity(anchors.len());
    const HEIGHT: f32 = 24.;
    const MARGIN: f32 = 8.;
    const GAP: f32 = 12.;
    let center = [w * 0.33, h * 0.33, w * 0.67, h * 0.67];
    for &(series, index, label, point) in &anchors {
        let text = plane::shorten(label, (w * 0.42).min(240.) - 16.);
        let width = plane::width(&text) + 16.;
        let x_max = w - MARGIN - width;
        let y_max = h - MARGIN - HEIGHT;
        let [x, y] = point;
        let candidates = [
            [x + GAP, y - GAP - HEIGHT],
            [x - GAP - width, y - GAP - HEIGHT],
            [x + GAP, y + GAP],
            [x - GAP - width, y + GAP],
            [x - width / 2., y - GAP - HEIGHT],
            [x - width / 2., y + GAP],
            [x + GAP, y - HEIGHT / 2.],
            [x - GAP - width, y - HEIGHT / 2.],
        ]
        .into_iter()
        .chain((0..12).flat_map(|row| {
            (0..6).map(move |column| {
                [
                    MARGIN + (x_max - MARGIN) * column as f32 / 5.,
                    MARGIN + (y_max - MARGIN) * row as f32 / 11.,
                ]
            })
        }));
        let score = |bounds: Bounds| {
            let padded = [
                bounds[0] - 2.,
                bounds[1] - 2.,
                bounds[2] + 2.,
                bounds[3] + 2.,
            ];
            let box_overlap = placed
                .iter()
                .map(|p| overlap(padded, p.bounds))
                .sum::<f32>();
            let obscured = anchors.iter().filter(|a| contains(padded, a.3)).count() as f32;
            let label_overlap = labels.iter().map(|&l| overlap(bounds, l)).sum::<f32>();
            let end = leader(bounds, point);
            [
                box_overlap,
                obscured,
                label_overlap,
                u8::from(covers_point(bounds)) as f32,
                (end[0] - x).hypot(end[1] - y) + 0.04 * overlap(bounds, center),
            ]
        };
        let bounds = candidates
            .map(|[l, t]| {
                let l = l.clamp(MARGIN, x_max);
                let t = t.clamp(MARGIN, y_max);
                [l, t, l + width, t + HEIGHT]
            })
            .map(|bounds| (bounds, score(bounds)))
            .min_by(|a, b| {
                a.1.iter()
                    .zip(b.1)
                    .map(|(x, y)| x.total_cmp(&y))
                    .find(|order| !order.is_eq())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .expect("static placement candidates")
            .0;
        placed.push(CalloutPlacement {
            series,
            index,
            label: label.clone(),
            text,
            point,
            leader: leader(bounds, point),
            bounds,
        });
    }
    // Give crowded anchors a second layout using two side lanes. Eight
    // boxes fit here even at the minimum viewport, regardless of anchor pileup.
    if placed.iter().enumerate().any(|(i, current)| {
        placed[..i]
            .iter()
            .any(|prior| overlap(prior.bounds, current.bounds) > 0.)
    }) {
        let rows = placed.len().div_ceil(2);
        for (i, callout) in placed.iter_mut().enumerate() {
            let width = callout.bounds[2] - callout.bounds[0];
            let left = if i % 2 == 0 {
                MARGIN
            } else {
                w - MARGIN - width
            };
            let stride = (h - 2. * MARGIN - HEIGHT) / rows.saturating_sub(1).max(1) as f32;
            let top = if rows == 1 {
                (h - HEIGHT) * 0.5
            } else {
                MARGIN + (i / 2) as f32 * stride
            };
            callout.bounds = [left, top, left + width, top + HEIGHT];
            callout.leader = leader(callout.bounds, callout.point);
        }
    }
    Ok(placed)
}
