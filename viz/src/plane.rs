//! Cartesian and radial geometry. All positions and mark sizes are CSS pixels.
//! Scale calculations stay in f64 until the final projection into the viewport.
pub mod diagram;

use crate::{Chart, GuidePlacement, GuideVisibility, Kind, Scene};
use std::f32::consts::{FRAC_PI_2, TAU};
use viz_lang_compiler::GuideAxis;

include!(concat!(env!("OUT_DIR"), "/layout.rs"));

pub fn cartesian_tick_layout_id() -> &'static str {
    compiled_layout_id(viz_lang_compiler::stdlib::LayoutOp::CartesianStep)
}

/// The reference layout entry points and their transitive definition IDs.
pub fn reference_layout_helpers(kind: Kind) -> std::collections::BTreeMap<String, String> {
    viz_lang_compiler::stdlib::LayoutOp::for_mark(kind)
        .map(|op| (op.qualified(), compiled_layout_id(op).to_owned()))
        .collect()
}

type Point = [f32; 3];
const GRID: u8 = 5;
const PAPER: u8 = 6;
const MUTED: u8 = 7;

fn pos(x: f32, y: f32) -> Point {
    [x, y, 0.]
}

fn rect(scene: &mut Scene, bounds: [f32; 4], color: u8) {
    let [l, t, r, b] = bounds;
    if l < r && t < b {
        scene.triangle(pos(l, t), pos(r, t), pos(r, b), color);
        scene.triangle(pos(l, t), pos(r, b), pos(l, b), color);
    }
}

// Extrude the segment along its normal to give the series a consistent
// stroke width at every zoom level and on both rendering backends.
fn stroke(scene: &mut Scene, a: Point, b: Point, width: f32, color: u8) {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length = dx.hypot(dy);
    if length == 0. {
        return;
    }
    let k = width * 0.5 / length;
    let offset = |p: Point, s: f32| pos(p[0] - s * dy * k, p[1] + s * dx * k);
    scene.triangle(offset(a, 1.), offset(a, -1.), offset(b, 1.), color);
    scene.triangle(offset(b, 1.), offset(a, -1.), offset(b, -1.), color);
}

fn limits(values: impl Iterator<Item = f64>) -> Result<[f64; 2], String> {
    let [lo, hi] = values.fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], v| {
        [lo.min(v), hi.max(v)]
    });
    if lo > hi {
        Err("The chart has no observations".into())
    } else {
        Ok([lo, hi])
    }
}

fn extent(chart: &Chart, axis: usize) -> Result<[f64; 2], String> {
    limits(
        chart
            .series
            .iter()
            .flat_map(|s| s.points.iter().flatten().map(|p| p[axis])),
    )
}

fn distinct(chart: &Chart, axis: usize) -> Vec<f64> {
    let mut values: Vec<_> = chart
        .series
        .iter()
        .flat_map(|s| s.points.iter().flatten().map(|p| p[axis]))
        .collect();
    values.sort_unstable_by(f64::total_cmp);
    values.dedup();
    values
}

fn slot(values: &[f64], v: f64) -> usize {
    // Equal signed zeros occupy the same category even with total-order sorting.
    values.partition_point(|x| *x < v)
}

fn fraction(x: f64, [lo, hi]: [f64; 2]) -> f64 {
    axis_fraction(x, lo, hi)
}

pub(crate) fn nonempty([lo, hi]: [f64; 2]) -> [f64; 2] {
    [false, true].map(|upper| cartesian_domain_endpoint(lo, hi, upper))
}

struct Scale {
    range: [f64; 2],
    ticks: Vec<f64>,
    step: f64,
}

impl Scale {
    // A zero baseline is essential to lengths and filled areas. Lines and
    // scatter plots may use a narrower range for small changes at large offsets.
    fn new(mut data: [f64; 2], steps: usize, zero: bool, whole: bool) -> Self {
        if zero {
            data = [data[0].min(0.), data[1].max(0.)];
        }
        if data == [0., 0.] && zero {
            data = [0., 1.];
        }
        let [lo, hi] = nonempty(data);
        let n = steps.max(2) as f64;
        let rough = if (hi - lo).is_finite() {
            (hi - lo) / n
        } else {
            hi / n - lo / n
        };
        let base = 10f64.powf(rough.log10().floor());
        let step = cartesian_tick_step(rough, base, whole);
        // Adjacent representable floats can have no useful intermediate ticks.
        // Falling back also handles subnormals and unrepresentable end ticks.
        let fallback = || Self {
            range: [lo, hi],
            ticks: vec![lo, hi],
            step: rough,
        };
        if step <= 0. || !step.is_finite() {
            return fallback();
        }
        let first = (lo / step).floor();
        let last = (hi / step).ceil();
        let count = (last - first) as usize;
        if count == 0 || count > 32 {
            return fallback();
        }
        let mut ticks: Vec<_> = (0..=count).map(|i| (first + i as f64) * step).collect();
        ticks.dedup();
        let range = [ticks[0], *ticks.last().unwrap()];
        if !range[0].is_finite()
            || !range[1].is_finite()
            || range[0] > lo
            || range[1] < hi
            || range[0] == range[1]
        {
            return fallback();
        }
        Self { range, ticks, step }
    }
}

fn number(v: f64, step: f64) -> String {
    if v == 0. {
        return "0".into();
    }
    let magnitude = v.abs();
    if !(0.001..1e15).contains(&magnitude) {
        return format!("{v:.2e}");
    }
    let (factor, suffix) = if magnitude >= 1e12 {
        (1e12, "T")
    } else if magnitude >= 1e9 {
        (1e9, "B")
    } else if magnitude >= 1e6 {
        (1e6, "M")
    } else if magnitude >= 1e4 {
        (1e3, "k")
    } else {
        (1., "")
    };
    let precision = if step > 0. {
        1. - (step / factor).log10().floor()
    } else {
        // Keep six significant digits for category names, totals and edges.
        5. - (magnitude / factor).log10().floor()
    }
    .clamp(0., 8.) as usize;
    let mut text = format!("{:.*}", precision, v / factor);
    if text.contains('.') {
        text = text.trim_end_matches('0').trim_end_matches('.').into();
    }
    format!("{text}{suffix}")
}

pub(crate) fn width(text: &str) -> f32 {
    text.chars()
        .map(|c| if c.is_ascii() { 7.3 } else { 12. })
        .sum()
}

pub(crate) fn shorten(text: &str, available: f32) -> String {
    if width(text) <= available {
        return text.into();
    }
    let mut result = String::new();
    let mut left = available - 12.;
    for viz in text.chars() {
        left -= if viz.is_ascii() { 7.3 } else { 12. };
        if left < 0. {
            break;
        }
        result.push(viz);
    }
    result.push('…');
    result
}

struct Plot {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}
impl Plot {
    fn x(&self, f: f64) -> f32 {
        self.left + f as f32 * (self.right - self.left)
    }
    fn y(&self, f: f64) -> f32 {
        self.bottom - f as f32 * (self.bottom - self.top)
    }
    fn point(&self, x: f64, y: f64) -> Point {
        pos(self.x(x), self.y(y))
    }
    fn width(&self) -> f32 {
        self.right - self.left
    }
}

fn plot(scene: &mut Scene, chart: &Chart, w: f32, h: f32, y: &Scale) -> Plot {
    let heat = chart.kind == Kind::Heatmap;
    let caption = if chart.axes[1].is_empty() && chart.kind == Kind::Histogram {
        "Count"
    } else {
        &chart.axes[1]
    };
    let labels: Vec<_> = y.ticks.iter().map(|v| number(*v, y.step)).collect();
    let label_width = labels
        .iter()
        .map(|text| width(text))
        .fold(24f32, f32::max)
        .min(w * 0.25);
    let plot = Plot {
        left: label_width + 17.,
        right: w - 18.,
        top: if caption.is_empty() { 15. } else { 34. },
        bottom: h - if chart.axes[0].is_empty() { 35. } else { 57. } - if heat { 32. } else { 0. },
    };
    if !caption.is_empty() {
        scene.label(
            pos(plot.left, 11.),
            shorten(caption, plot.width()),
            "left",
            true,
        );
    }
    if !chart.axes[0].is_empty() {
        scene.label(
            pos(plot.x(0.5), plot.bottom + 43.),
            shorten(&chart.axes[0], plot.width()),
            "center",
            true,
        );
    }
    let mut previous = f32::INFINITY;
    for (i, (value, label)) in y.ticks.iter().zip(labels).enumerate() {
        let frac = if heat {
            (i as f64 + 0.5) / y.ticks.len() as f64
        } else {
            fraction(*value, y.range)
        };
        let py = plot.y(frac);
        if previous - py < 20. {
            continue;
        }
        previous = py;
        if !heat {
            let color = if *value == 0. { MUTED } else { GRID };
            scene.line(pos(plot.left, py), pos(plot.right, py), color);
        }
        scene.label(
            pos(plot.left - 9., py),
            shorten(&label, label_width),
            "right",
            false,
        );
    }
    plot
}

fn x_labels(scene: &mut Scene, plot: &Plot, w: f32, mut labels: Vec<(f32, String)>, grid: bool) {
    labels.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut end = 0.;
    for (x, label) in labels {
        if label.is_empty() {
            continue;
        }
        let text = shorten(&label, plot.width().min(120.));
        let half = width(&text) / 2.;
        let center = x.clamp(half + 3., w - half - 3.);
        if center - half < end {
            continue;
        }
        end = center + half + 12.;
        if grid {
            scene.line(pos(x, plot.top), pos(x, plot.bottom), GRID);
        }
        scene.label(pos(center, plot.bottom + 18.), text, "center", false);
    }
}

fn ordinal(i: usize, n: usize) -> f64 {
    (i as f64 + 0.5) / n as f64
}
fn steps(pixels: f32, spacing: f32) -> usize {
    ((pixels / spacing).round() as usize).clamp(2, 10)
}

pub fn layout(chart: &Chart, width: f32, height: f32) -> Result<Scene, String> {
    if chart
        .interaction
        .as_ref()
        .is_some_and(|spec| !spec.guides.is_empty())
    {
        crate::interaction::validate(chart).map_err(|error| error.message)?;
    }
    layout_validated(chart, width, height)
}

pub(crate) fn layout_validated(chart: &Chart, width: f32, height: f32) -> Result<Scene, String> {
    if !chart.facets.is_empty() {
        return facets(chart, width, height);
    }
    let mut scene = Scene::default();
    match chart.kind {
        Kind::Line | Kind::Scatter | Kind::Area => curves(&mut scene, chart, width, height, None)?,
        Kind::Interval => intervals(&mut scene, chart, width, height)?,
        Kind::Bar => bars(&mut scene, chart, width, height)?,
        Kind::Histogram => histogram(&mut scene, chart, width, height)?,
        Kind::Heatmap => heatmap(&mut scene, chart, width, height)?,
        Kind::Donut => donut(&mut scene, chart, width, height)?,
        Kind::Flow | Kind::Sankey | Kind::Matrix => {
            diagram::draw(&mut scene, chart, width, height)?
        }
        _ => return Err("Expected a 2D chart".into()),
    }
    Ok(scene)
}

// Subdivide at zero instead of drawing a self-intersecting quadrilateral
// whenever a filled curve crosses its baseline.
fn fill_segment(scene: &mut Scene, a: Point, b: Point, zero: f32, color: u8) {
    let bottom_a = pos(a[0], zero);
    let bottom_b = pos(b[0], zero);
    if (a[1] - zero) * (b[1] - zero) < 0. {
        let t = (zero - a[1]) / (b[1] - a[1]);
        let cut = pos(a[0] + t * (b[0] - a[0]), zero);
        scene.triangle(a, cut, bottom_a, color);
        scene.triangle(cut, b, bottom_b, color);
    } else {
        scene.triangle(a, b, bottom_b, color);
        scene.triangle(a, bottom_b, bottom_a, color);
    }
}

// A large opaque fill would otherwise cover every smaller series. Between
// aligned samples, split at curve crossings and paint each strip from the
// farthest contour to the nearest. This retains every visible band while
// keeping the original, unstacked vertical scale.
fn fill_areas(scene: &mut Scene, chart: &Chart, project: impl Fn([f64; 3]) -> Point, zero: f32) {
    let rows = chart
        .series
        .iter()
        .map(|s| s.points.len())
        .max()
        .unwrap_or(0);
    let mut segments = Vec::with_capacity(chart.series.len());
    let mut cuts = Vec::with_capacity(8);
    for i in 1..rows {
        segments.clear();
        for s in &chart.series {
            if let Some([Some(a), Some(b)]) = s.points.get(i - 1..=i) {
                segments.push((project(*a), project(*b), s.color));
            }
        }
        if segments.is_empty() {
            continue;
        }
        if segments.len() == 1
            || !segments
                .iter()
                .all(|(a, b, _)| a[0] == segments[0].0[0] && b[0] == segments[0].1[0])
        {
            for &(a, b, color) in &segments {
                fill_segment(scene, a, b, zero, color);
            }
            continue;
        }
        cuts.clear();
        cuts.extend([0., 1.]);
        for (i, (a, b, _)) in segments.iter().enumerate() {
            for (c, d, _) in &segments[..i] {
                let (lo, hi) = (a[1] - c[1], b[1] - d[1]);
                if lo * hi < 0. {
                    cuts.push(lo / (lo - hi));
                }
            }
        }
        cuts.sort_by(f32::total_cmp);
        cuts.dedup();
        for window in cuts.windows(2) {
            let mid = (window[0] + window[1]) * 0.5;
            let depth = |a: Point, b: Point| (a[1] + mid * (b[1] - a[1]) - zero).abs();
            segments.sort_by(|(a, b, _), (c, d, _)| depth(*c, *d).total_cmp(&depth(*a, *b)));
            for &(a, b, color) in &segments {
                let sample = |t: f32| pos(a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]));
                fill_segment(scene, sample(window[0]), sample(window[1]), zero, color);
            }
        }
    }
}

pub(crate) fn layout_fixed_curves(
    chart: &Chart,
    w: f32,
    h: f32,
    domains: [[f64; 2]; 2],
) -> Result<Scene, String> {
    let mut scene = Scene::default();
    curves(&mut scene, chart, w, h, Some(domains))?;
    Ok(scene)
}

fn line_y_extent(chart: &Chart) -> Result<[f64; 2], String> {
    if let Some(band) = &chart.uncertainty {
        return limits(band.iter().flatten().flatten().copied());
    }
    extent(chart, 1)
}

fn facets(chart: &Chart, width: f32, height: f32) -> Result<Scene, String> {
    let columns = if width >= 560.0 {
        chart.facets.len().min(2)
    } else {
        1
    };
    let rows = chart.facets.len().div_ceil(columns);
    let panel_width = width / columns as f32;
    let panel_height = height / rows as f32;
    if panel_height < 240.0 {
        return Err(format!(
            "line facets need at least {} CSS px height at this width",
            rows * 240
        ));
    }
    let domains = [nonempty(extent(chart, 0)?), nonempty(line_y_extent(chart)?)];
    let mut scene = Scene {
        ranges: [domains[0], domains[1], [0.0, 0.0]],
        ..Scene::default()
    };
    let series = &chart.series[0];
    for (index, panel) in chart.facets.iter().enumerate() {
        let chart = Chart {
            kind: Kind::Line,
            title: String::new(),
            axes: chart.axes.clone(),
            series: vec![crate::Series {
                name: series.name.clone(),
                points: panel
                    .slots
                    .iter()
                    .map(|&slot| series.points[slot])
                    .collect(),
                color: series.color,
            }],
            categories: Vec::new(),
            bins: chart.bins,
            facets: Vec::new(),
            uncertainty: chart
                .uncertainty
                .as_ref()
                .map(|bounds| panel.slots.iter().map(|&slot| bounds[slot]).collect()),
            interaction: None,
            selection_keys: None,
            frame_times: None,
        };
        let mut layer = Scene::default();
        const HEADER: f32 = 24.0;
        curves(
            &mut layer,
            &chart,
            panel_width,
            panel_height - HEADER,
            Some(domains),
        )?;
        let x = (index % columns) as f32 * panel_width;
        let y = (index / columns) as f32 * panel_height;
        scene.label(
            pos(x + 17.0, y + 12.0),
            shorten(&panel.label, panel_width - 34.0),
            "left",
            true,
        );
        translate(&mut layer.triangles, 4, x, y + HEADER);
        translate(&mut layer.lines, 4, x, y + HEADER);
        translate(&mut layer.dots, 5, x, y + HEADER);
        scene.triangles.append(&mut layer.triangles);
        scene.lines.append(&mut layer.lines);
        scene.dots.append(&mut layer.dots);
        for mut label in layer.labels {
            label.pos[0] += x;
            label.pos[1] += y + HEADER;
            scene.labels.push(label);
        }
        for mut hit in layer.hits {
            hit.pos[0] += x;
            hit.pos[1] += y + HEADER;
            hit.index = panel.slots[hit.index];
            scene.hits.push(hit);
        }
    }
    Ok(scene)
}

fn translate(vertices: &mut [f32], stride: usize, x: f32, y: f32) {
    for vertex in vertices.chunks_exact_mut(stride) {
        vertex[0] += x;
        vertex[1] += y;
    }
}

fn draw_guides(scene: &mut Scene, chart: &Chart, plot: &Plot, x: &Scale, y: &Scale) {
    let Some(interaction) = &chart.interaction else {
        return;
    };
    if interaction.guides.is_empty() {
        return;
    }
    let guides: Vec<_> = interaction
        .guides
        .iter()
        .map(|guide| {
            let start = guide.start.get();
            let end = guide.end.map(|end| end.get());
            let (domain, pixels) = match guide.axis {
                GuideAxis::X => (x.range, [plot.left, plot.right]),
                GuideAxis::Y => (y.range, [plot.bottom, plot.top]),
            };
            let [lo, hi] = domain;
            let project = |value| {
                let f = fraction(value, domain);
                match guide.axis {
                    GuideAxis::X => plot.x(f),
                    GuideAxis::Y => plot.y(f),
                }
                .clamp(pixels[0].min(pixels[1]), pixels[0].max(pixels[1]))
            };
            let [a, b] = [start.max(lo), end.unwrap_or(start).min(hi)];
            let region = end.is_some();
            let clipped = a != start || b != end.unwrap_or(start);
            let (visibility, bounds) = if a > b || region && a == b {
                (GuideVisibility::Outside, None)
            } else {
                let (p, q) = (project(a), project(b));
                if region && p == q {
                    (GuideVisibility::BelowResolution, None)
                } else {
                    let visibility = if clipped {
                        GuideVisibility::Clipped
                    } else {
                        GuideVisibility::Visible
                    };
                    let bounds = match guide.axis {
                        GuideAxis::X => [p, plot.top, q, plot.bottom],
                        GuideAxis::Y => [plot.left, q, plot.right, p],
                    };
                    (visibility, Some(bounds))
                }
            };
            GuidePlacement {
                label: guide.label.clone(),
                axis: guide.axis,
                start,
                end,
                clipped,
                visibility,
                bounds,
            }
        })
        .collect();
    // Planar WebGPU renders line primitives before all triangles. Use
    // the triangle buffer for both guide styles so rules stay above
    // overlapping bands and the plotted marks stay above both.
    for bounds in guides
        .iter()
        .filter(|guide| guide.end.is_some())
        .filter_map(|guide| guide.bounds)
    {
        rect(scene, bounds, GRID);
        region_grid(scene, bounds);
    }
    for guide in guides.iter().filter(|guide| guide.end.is_none()) {
        if let Some(bounds) = guide.bounds {
            dash_rule(scene, guide.axis, bounds, plot);
        }
    }
    scene.guides = guides;
}

fn region_grid(scene: &mut Scene, [l, t, r, b]: [f32; 4]) {
    // Intersections of existing tick lines with the band. The region tint
    // uses the grid pigment, so use paper inside it to retain contrast.
    const HALF_WIDTH: f32 = 0.5;
    for i in 0..scene.lines.len() / 8 {
        let [ax, ay, _, color, bx, by, _, _] = scene.lines.as_chunks::<8>().0[i];
        let theme = if color == f32::from(MUTED) {
            MUTED
        } else {
            PAPER
        };
        if ay == by && (t..=b).contains(&ay) {
            rect(
                scene,
                [
                    l.max(ax.min(bx)),
                    t.max(ay - HALF_WIDTH),
                    r.min(ax.max(bx)),
                    b.min(ay + HALF_WIDTH),
                ],
                theme,
            );
        } else if ax == bx && (l..=r).contains(&ax) {
            rect(
                scene,
                [
                    l.max(ax - HALF_WIDTH),
                    t.max(ay.min(by)),
                    r.min(ax + HALF_WIDTH),
                    b.min(ay.max(by)),
                ],
                theme,
            );
        }
    }
}

fn dash_rule(scene: &mut Scene, axis: GuideAxis, [l, t, r, b]: [f32; 4], plot: &Plot) {
    const LIMIT: usize = 128;
    const HALF_WIDTH: f32 = 0.65;
    let (start, end) = match axis {
        GuideAxis::X => (t, b),
        GuideAxis::Y => (l, r),
    };
    let step = ((end - start) / LIMIT as f32).max(12.);
    for i in 0..LIMIT {
        let p = start + i as f32 * step;
        if p >= end {
            break;
        }
        let q = (p + step * 0.6).min(end);
        let dash = match axis {
            GuideAxis::X => [
                (l - HALF_WIDTH).max(plot.left),
                p,
                (r + HALF_WIDTH).min(plot.right),
                q,
            ],
            GuideAxis::Y => [
                p,
                (t - HALF_WIDTH).max(plot.top),
                q,
                (b + HALF_WIDTH).min(plot.bottom),
            ],
        };
        rect(scene, dash, MUTED);
    }
}

fn curves(
    scene: &mut Scene,
    chart: &Chart,
    w: f32,
    h: f32,
    domains: Option<[[f64; 2]; 2]>,
) -> Result<(), String> {
    let area = chart.kind == Kind::Area;
    let scatter = chart.kind == Kind::Scatter;
    let mut y = Scale::new(
        match domains {
            Some(d) => d[1],
            None => line_y_extent(chart)?,
        },
        steps(h - 80., 48.),
        area,
        false,
    );
    if let Some(d) = domains {
        y.range = d[1];
        y.ticks.retain(|v| (d[1][0]..=d[1][1]).contains(v));
        if y.ticks.len() < 2 {
            y.ticks = d[1].to_vec();
        }
    }
    let plot = plot(scene, chart, w, h, &y);
    let range = match domains {
        Some(d) => d[0],
        None => extent(chart, 0)?,
    };
    let whole = !scatter
        && range[1] - range[0] >= 1.
        && chart
            .series
            .iter()
            .flat_map(|s| s.points.iter().flatten())
            .all(|p| p[0].fract() == 0.);
    let mut x = Scale::new(range, steps(plot.width(), 76.), false, whole);
    // An extra partial interval can consume a quarter of a small viewport.
    // Keep all available horizontal space for the observed domain.
    if range[0] < range[1] {
        x.range = range;
        x.ticks.retain(|v| (range[0]..=range[1]).contains(v));
        if x.ticks.len() < 2 {
            x.ticks = range.to_vec();
        }
    }
    scene.ranges = [x.range, y.range, [0., 0.]];
    let project = |p: [f64; 3]| plot.point(fraction(p[0], x.range), fraction(p[1], y.range));
    let labels = if chart.categories.is_empty() {
        x.ticks
            .iter()
            .map(|v| (plot.x(fraction(*v, x.range)), number(*v, x.step)))
            .collect()
    } else {
        chart
            .categories
            .iter()
            .enumerate()
            .filter_map(|(i, name)| {
                let v = chart
                    .series
                    .iter()
                    .find_map(|s| s.points.get(i).copied().flatten())?;
                Some((project(v)[0], name.clone()))
            })
            .collect()
    };
    x_labels(scene, &plot, w, labels, scatter);
    draw_guides(scene, chart, &plot, &x, &y);
    scene.brush = crate::brush::place(
        chart,
        x.range,
        [plot.left, plot.top, plot.right, plot.bottom],
    )
    .map_err(|error| error.message)?;
    if area {
        fill_areas(scene, chart, project, plot.y(fraction(0., y.range)));
    }
    if let Some(band) = &chart.uncertainty {
        uncertainty_band(scene, &chart.series[0].points, band, project);
    }
    // Draw all outlines after all fills. A paper-coloured stroke below each
    // contour keeps multiple solid areas distinguishable where they overlap.
    for (si, series) in chart.series.iter().enumerate() {
        let sparse = series.points.len() as f32 <= plot.width() / 13.;
        let radius = if series.points.len() > 1500 {
            2.25
        } else {
            4.25
        };
        for (i, value) in series.points.iter().enumerate() {
            let Some(value) = value else {
                continue;
            };
            let p = project(*value);
            scene.hit(p, si, i, *value);
            if scatter {
                scene.dot(p, series.color, radius);
                continue;
            }
            let previous = i.checked_sub(1).and_then(|j| series.points[j]);
            if let Some(prev) = previous {
                if area {
                    stroke(scene, project(prev), p, 4.8, PAPER);
                }
                stroke(scene, project(prev), p, 2.6, series.color);
            }
            let isolated =
                previous.is_none() && series.points.get(i + 1).is_none_or(Option::is_none);
            if sparse || isolated {
                scene.dot(p, PAPER, 4.7);
                scene.dot(p, series.color, 3.25);
            } else {
                // Close the joint between adjacent extruded segments.
                scene.dot(p, series.color, 1.3);
            }
        }
    }
    Ok(())
}

fn uncertainty_band(
    scene: &mut Scene,
    points: &[Option<[f64; 3]>],
    band: &[Option<[f64; 2]>],
    project: impl Fn([f64; 3]) -> Point,
) {
    const FILL: u8 = 1;
    let mut previous = None;
    for (i, (point, bounds)) in points.iter().zip(band).enumerate() {
        let (Some([x, _, _]), Some([lo, hi])) = (point, bounds) else {
            previous = None;
            continue;
        };
        let low = project([*x, *lo, 0.0]);
        let high = project([*x, *hi, 0.0]);
        if let Some((prior_low, prior_high)) = previous {
            if prior_low != low || prior_high != high {
                scene.triangle(prior_low, prior_high, high, FILL);
                scene.triangle(high, low, prior_low, FILL);
            }
        } else if band.get(i + 1).is_none_or(Option::is_none) {
            stroke(scene, low, high, 3.0, FILL);
        }
        previous = Some((low, high));
    }
}

fn group_bounds(plot: &Plot, group: usize, groups: usize, series: usize, total: usize) -> [f32; 2] {
    let slot = plot.width() / groups as f32;
    let usable = (slot * 0.78).min(66. * total as f32);
    let space = usable / total as f32;
    let gap = if total == 1 {
        0.
    } else {
        (space * 0.1).min(3.)
    };
    let left = plot.x(ordinal(group, groups)) - usable / 2. + space * series as f32;
    [left + gap / 2., left + space - gap / 2.]
}

// A symmetric interval is encoded as [group, estimate, half-width].
// Domain fitting must happen on the endpoints, not just the central dots.
fn intervals(scene: &mut Scene, chart: &Chart, w: f32, h: f32) -> Result<(), String> {
    let xs = distinct(chart, 0);
    let groups = xs.len();
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for p in chart.series.iter().flat_map(|s| s.points.iter().flatten()) {
        let (low, high) = (p[1] - p[2], p[1] + p[2]);
        if p[2] < 0. || !low.is_finite() || !high.is_finite() {
            return Err("Intervals need a nonnegative radius and finite endpoints".into());
        }
        lo = lo.min(low);
        hi = hi.max(high);
    }
    if groups == 0 {
        return Err("No intervals to plot".into());
    }
    let y = Scale::new([lo, hi], steps(h - 80., 52.), false, false);
    let plot = plot(scene, chart, w, h, &y);
    let labels = xs
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let name = chart
                .categories
                .get(i)
                .cloned()
                .unwrap_or_else(|| number(*v, 0.));
            (plot.x(ordinal(i, groups)), name)
        })
        .collect();
    x_labels(scene, &plot, w, labels, false);
    scene.ranges = [extent(chart, 0)?, y.range, extent(chart, 2)?];
    for (si, s) in chart.series.iter().enumerate() {
        let mut seen = vec![false; groups];
        for (i, p) in s.points.iter().enumerate() {
            let Some(point) = *p else {
                continue;
            };
            let group = slot(&xs, point[0]);
            if seen[group] {
                return Err(format!("Repeated interval in {}", s.name));
            }
            seen[group] = true;
            let [left, right] = group_bounds(&plot, group, groups, si, chart.series.len());
            let x = (left + right) / 2.;
            let py = |v| plot.y(fraction(v, y.range));
            let bottom = py(point[1] - point[2]);
            let top = py(point[1] + point[2]);
            let middle = py(point[1]);
            let radius = ((right - left) * 0.19).clamp(1.0, 17.0);
            let height = bottom - top;
            let stroke_width = (radius / 4.).clamp(1.0, 3.0);
            if height > 0. {
                stroke(scene, pos(x, top), pos(x, bottom), stroke_width, s.color);
                for y in [bottom, top] {
                    stroke(
                        scene,
                        pos(x - radius, y),
                        pos(x + radius, y),
                        stroke_width,
                        s.color,
                    );
                }
            }
            scene.dot(pos(x, middle), PAPER, (radius * 0.65).clamp(2., 10.));
            scene.dot(pos(x, middle), s.color, (radius * 0.49).clamp(1.5, 7.));
            scene.hit(pos(x, middle), si, i, point);
            scene.hits.last_mut().unwrap().bounds =
                Some([x - radius, top - 6., x + radius, bottom + 6.]);
        }
    }
    Ok(())
}

fn bars(scene: &mut Scene, chart: &Chart, w: f32, h: f32) -> Result<(), String> {
    let y = Scale::new(extent(chart, 1)?, steps(h - 80., 48.), true, false);
    let plot = plot(scene, chart, w, h, &y);
    let xs = distinct(chart, 0);
    let named = !chart.categories.is_empty();
    let count = if named {
        chart.categories.len()
    } else {
        xs.len()
    };
    let zero = plot.y(fraction(0., y.range));
    let labels = (0..count)
        .map(|i| {
            let label = if named {
                chart.categories[i].clone()
            } else {
                number(xs[i], 0.)
            };
            (plot.x(ordinal(i, count)), label)
        })
        .collect();
    x_labels(scene, &plot, w, labels, false);
    scene.ranges = [extent(chart, 0)?, y.range, [0., 0.]];
    for (si, series) in chart.series.iter().enumerate() {
        let mut seen = vec![false; count];
        for (i, value) in series.points.iter().enumerate() {
            let Some(p) = value else {
                continue;
            };
            let col = if named { i } else { slot(&xs, p[0]) };
            if col >= count {
                return Err("Provide a category for every group of bars".into());
            }
            if seen[col] {
                return Err(format!("Repeated x value {} in {}", p[0], series.name));
            }
            seen[col] = true;
            let [left, right] = group_bounds(&plot, col, count, si, chart.series.len());
            let py = plot.y(fraction(p[1], y.range));
            let bounds = [left, py.min(zero), right, py.max(zero)];
            rect(scene, bounds, series.color);
            scene.hit_rect(bounds, si, i, *p);
        }
    }
    Ok(())
}

fn histogram(scene: &mut Scene, chart: &Chart, w: f32, h: f32) -> Result<(), String> {
    if chart.series.len() != 1 || !(1..=200).contains(&chart.bins) {
        return Err("Histograms require a single series and 1–200 bins".into());
    }
    // Each bin includes its left endpoint. The last bin also includes the
    // right endpoint. A constant sample occupies a single bin.
    let raw = extent(chart, 0)?;
    let range = nonempty(raw);
    let count = if raw[0] == raw[1] { 1 } else { chart.bins };
    let n = count as f64;
    let span = range[1] - range[0];
    let step = if span.is_finite() {
        span / n
    } else {
        range[1] / n - range[0] / n
    };
    if !step.is_finite() || step <= 0. {
        return Err("Histogram bin width is outside the numeric range".into());
    }
    let at = |t: f64| range[0] * (1. - t) + range[1] * t;
    let series = &chart.series[0];
    let mut bins = vec![0usize; count];
    for p in series.points.iter().flatten() {
        let index = histogram_slot(p[0], raw[0], raw[1], n) as usize;
        bins[index] += 1;
    }
    let max_count = bins.iter().copied().max().unwrap();
    let y = Scale::new([0., max_count as f64], steps(h - 80., 48.), true, true);
    let plot = plot(scene, chart, w, h, &y);
    scene.ranges = [range, y.range, [0., 0.]];
    let stride = count.div_ceil(steps(plot.width(), 72.));
    let labels = (0..=count)
        .filter(|i| i % stride == 0 || *i == count)
        .map(|i| {
            let t = i as f64 / n;
            (plot.x(t), number(at(t), step))
        })
        .collect();
    x_labels(scene, &plot, w, labels, false);
    let gap = (plot.width() / count as f32 * 0.04).min(0.75);
    for (i, samples) in bins.iter().enumerate() {
        let left = plot.x(i as f64 / n) + gap;
        let right = plot.x((i + 1) as f64 / n) - gap;
        let py = plot.y(fraction(*samples as f64, y.range));
        let bounds = [left, py, right, plot.bottom];
        rect(scene, bounds, series.color);
        let middle = at(ordinal(i, count));
        scene.hit_rect(bounds, 0, i, [middle, *samples as f64, step]);
    }
    Ok(())
}

fn heatmap(scene: &mut Scene, chart: &Chart, w: f32, h: f32) -> Result<(), String> {
    if chart.series.len() != 1 {
        return Err("A heatmap expects a single series of x, y, value triples".into());
    }
    let z = extent(chart, 2)?;
    let xs = distinct(chart, 0);
    let ys = distinct(chart, 1);
    let y = Scale {
        range: extent(chart, 1)?,
        ticks: ys,
        step: 0.,
    };
    let plot = plot(scene, chart, w, h, &y);
    scene.ranges = [extent(chart, 0)?, y.range, z];
    let labels = xs
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let label = chart
                .categories
                .get(i)
                .cloned()
                .unwrap_or_else(|| number(*v, 0.));
            (plot.x(ordinal(i, xs.len())), label)
        })
        .collect();
    x_labels(scene, &plot, w, labels, false);
    let dx = plot.width() / xs.len() as f32;
    let dy = (plot.bottom - plot.top) / y.ticks.len() as f32;
    let half_w = dx / 2. - (dx * 0.05).min(1.5);
    let half_h = dy / 2. - (dy * 0.05).min(1.5);
    let mut occupied = std::collections::BTreeSet::new();
    for (i, p) in chart.series[0].points.iter().enumerate() {
        let Some(p) = p else {
            continue;
        };
        let col = slot(&xs, p[0]);
        let row = slot(&y.ticks, p[1]);
        if !occupied.insert((col, row)) {
            return Err(format!("Repeated heatmap cell at ({}, {})", p[0], p[1]));
        }
        let x = plot.x(ordinal(col, xs.len()));
        let y = plot.y(ordinal(row, y.ticks.len()));
        let bounds = [x - half_w, y - half_h, x + half_w, y + half_h];
        let color = ((fraction(p[2], z) * 4.) as u8).min(3);
        rect(scene, bounds, color);
        scene.hit_rect(bounds, 0, i, *p);
    }
    let cy = h - 15.;
    let caption = shorten(&chart.axes[2], plot.width() * 0.30);
    let reserved = if caption.is_empty() {
        0.
    } else {
        width(&caption) + 12.
    };
    let space = plot.width() - reserved;
    let band = (space * 0.36).min(172.);
    let mid = plot.left + reserved + space * 0.5;
    let half = band / 2.;
    if !caption.is_empty() {
        scene.label(pos(plot.left, cy), caption, "left", true);
    }
    if z[0] == z[1] {
        rect(scene, [mid - 24., cy - 4., mid - 8., cy + 4.], 2);
        scene.label(pos(mid, cy), number(z[0], 0.), "left", false);
    } else {
        for k in 0..4 {
            let left = mid - half + band * k as f32 / 4.;
            rect(scene, [left, cy - 4., left + band / 4. - 1., cy + 4.], k);
        }
        let available = (space - band) / 2. - 7.;
        scene.label(
            pos(mid - half - 7., cy),
            shorten(&number(z[0], 0.), available),
            "right",
            false,
        );
        scene.label(
            pos(mid + half + 7., cy),
            shorten(&number(z[1], 0.), available),
            "left",
            false,
        );
    }
    Ok(())
}

fn donut(scene: &mut Scene, chart: &Chart, w: f32, h: f32) -> Result<(), String> {
    if chart.series.len() != 1 {
        return Err("A donut expects one series".into());
    }
    let series = &chart.series[0];
    let mut total = 0.;
    let mut positive = 0;
    for p in series.points.iter().flatten() {
        if p[1] < 0. {
            return Err("Donut values must be nonnegative".into());
        }
        if p[1] > 0. {
            positive += 1;
            total += p[1];
        }
    }
    if total <= 0. || !total.is_finite() {
        return Err("A donut needs a finite, positive sum".into());
    }
    scene.ranges = [extent(chart, 0)?, [0., total], [0., 0.]];
    let (cx, cy) = (w / 2., h / 2.);
    let radius = (w * 0.31).min(h * 0.42);
    let hole = radius * 0.60;
    let on_circle = |angle: f32, r: f32| pos(cx + angle.cos() * r, cy + angle.sin() * r);
    let mut sides = [Vec::new(), Vec::new()];
    let mut cursor = 0.;
    for (i, p) in series.points.iter().enumerate() {
        let Some(value) = p else {
            continue;
        };
        if value[1] == 0. {
            continue;
        }
        let share = value[1] / total;
        let a = cursor as f32 * TAU - FRAC_PI_2;
        cursor += share;
        let b = cursor as f32 * TAU - FRAC_PI_2;
        let gap = if positive == 1 {
            0.
        } else {
            (1.5 / radius).min((b - a) * 0.12)
        };
        let color = ((series.color as usize + i) % 4) as u8;
        let sweep = b - a - 2. * gap;
        let steps = ((sweep * radius / 5.).ceil() as usize).clamp(1, 512);
        for j in 0..steps {
            let start = a + gap + sweep * j as f32 / steps as f32;
            let end = a + gap + sweep * (j + 1) as f32 / steps as f32;
            let (outer_a, outer_b) = (on_circle(start, radius), on_circle(end, radius));
            let (inner_a, inner_b) = (on_circle(start, hole), on_circle(end, hole));
            scene.triangle(outer_a, outer_b, inner_b, color);
            scene.triangle(inner_b, inner_a, outer_a, color);
        }
        let mid = (a + b) / 2.;
        scene.hit(on_circle(mid, (radius + hole) * 0.5), 0, i, *value);
        let anchor = on_circle(mid, radius);
        let side = usize::from(mid.cos() >= 0.);
        sides[side].push((anchor, share, i));
    }
    scene.label(pos(cx, cy - 10.), "Total", "center", false);
    scene.label(
        pos(cx, cy + 10.),
        shorten(&number(total, 0.), 2. * hole - 8.),
        "center",
        true,
    );
    for (side, mut labels) in sides.into_iter().enumerate() {
        let sign = if side == 0 { -1. } else { 1. };
        let align = if side == 0 { "right" } else { "left" };
        let x = cx + sign * (radius + 17.);
        let available = cx - radius - 21.;
        // If many slices share a side, prioritize the largest for visible
        // labels. Every slice remains available to pointer interactions.
        labels.sort_by(|a, b| b.1.total_cmp(&a.1));
        labels.truncate(((h - 22.) / 23.).floor() as usize + 1);
        labels.sort_by(|a, b| a.0[1].total_cmp(&b.0[1]));
        let mut previous = 11. - 23.;
        let n = labels.len();
        for (k, (anchor, share, i)) in labels.into_iter().enumerate() {
            let last = h - 11. - (n - k - 1) as f32 * 23.;
            let y = anchor[1].max(previous + 23.).min(last);
            previous = y;
            let percent = if share < 0.01 {
                "<1%".into()
            } else if share > 0.99 && positive > 1 {
                ">99%".into()
            } else {
                format!("{:.0}%", share * 100.)
            };
            let mut text = percent.clone();
            if let Some(category) = chart.categories.get(i) {
                let space = available - width(&percent) - 8.;
                if space >= 24. && !category.is_empty() {
                    text = format!("{} {}", shorten(category, space), percent);
                }
            }
            let elbow = pos(cx + sign * (radius + 7.), y);
            scene.line(anchor, elbow, MUTED);
            scene.line(elbow, pos(x - sign * 4., y), MUTED);
            scene.label(pos(x, y), text, align, false);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Series;

    fn chart(kind: Kind, rows: &[[f64; 3]]) -> Chart {
        Chart {
            facets: Vec::new(),
            uncertainty: None,
            interaction: None,
            selection_keys: None,
            frame_times: None,
            kind,
            title: "Sample".into(),
            axes: ["Time".into(), "Amount".into(), "Level".into()],
            series: vec![Series {
                name: "A".into(),
                points: rows.iter().copied().map(Some).collect(),
                color: 0,
            }],
            categories: Vec::new(),
            bins: 4,
        }
    }

    fn check_scene(s: &Scene, w: f32, h: f32) {
        assert!(!s.spatial);
        assert!(s.ranges.iter().flatten().all(|n| n.is_finite()));
        assert!(!s.hits.is_empty());
        assert!(!s.labels.is_empty());
        for (vertices, stride) in [(&s.lines, 8), (&s.triangles, 12), (&s.dots, 5)] {
            assert_eq!(vertices.len() % stride, 0);
            for vertex in vertices.chunks_exact(if stride == 5 { 5 } else { 4 }) {
                assert!((0.0..=w).contains(&vertex[0]));
                assert!((0.0..=h).contains(&vertex[1]));
                assert_eq!(vertex[2], 0.);
                assert!((0.0..8.).contains(&vertex[3]));
            }
        }
        for label in &s.labels {
            assert!((0.0..=h).contains(&label.pos[1]));
            let text_width = width(&label.text);
            let left = label.pos[0]
                - match label.align.as_str() {
                    "right" => text_width,
                    "center" => text_width / 2.,
                    _ => 0.,
                };
            assert!(
                left >= -0.01 && left + text_width <= w + 0.01,
                "{label:?} at width {w}"
            );
        }
        for hit in &s.hits {
            assert!(hit.value.iter().all(|v| v.is_finite()));
            assert!((0.0..=w).contains(&hit.pos[0]) && (0.0..=h).contains(&hit.pos[1]));
            if let Some([l, t, r, b]) = hit.bounds {
                assert!(l <= hit.pos[0] && hit.pos[0] <= r && t <= hit.pos[1] && hit.pos[1] <= b);
            }
        }
    }

    #[test]
    fn responsive_bounds_and_empty_inputs() {
        for kind in [
            Kind::Line,
            Kind::Area,
            Kind::Scatter,
            Kind::Bar,
            Kind::Histogram,
            Kind::Donut,
            Kind::Heatmap,
        ] {
            let mut c = chart(
                kind,
                &[[1., 9., 9.], [2., 2., 10.], [4., 6., 2.], [5., 4., 5.]],
            );
            c.axes = [
                "Very long horizontal axis name ".repeat(6),
                "Very long vertical axis name ".repeat(6),
                "Measure of value".into(),
            ];
            c.categories = (0..4)
                .map(|i| format!("Extraordinarily long category number {i}"))
                .collect();
            for (w, h) in [(280., 240.), (640., 340.), (1080., 560.)] {
                let s = layout(&c, w, h).unwrap();
                check_scene(&s, w, h);
            }
            c.series[0].points.fill(None);
            assert!(layout(&c, 640., 360.).is_err());
        }
    }

    #[test]
    fn gaps_break_strokes_and_fills_and_keep_source_indexes() {
        let mut c = chart(Kind::Line, &[[1., 2., 0.], [3., 4., 0.], [5., 4., 0.]]);
        c.series[0].points.insert(2, None);
        let s = layout(&c, 600., 360.).unwrap();
        assert_eq!(
            s.hits.iter().map(|hit| hit.index).collect::<Vec<_>>(),
            [0, 1, 3]
        );
        assert_eq!(s.triangles.len(), 24); // one extruded segment
        c.kind = Kind::Area;
        let s = layout(&c, 600., 360.).unwrap();
        assert_eq!(s.triangles.len(), 72); // one fill and two stroke layers
        assert_eq!(s.ranges[1][0], 0.);
        c.kind = Kind::Scatter;
        let s = layout(&c, 600., 360.).unwrap();
        assert_eq!(s.dots.len(), 3 * 5);
        assert!(s.triangles.is_empty());
    }

    #[test]
    fn area_bands_swap_order_at_curve_crossings() {
        let mut c = chart(Kind::Area, &[[0., 3., 0.], [4., 1., 0.]]);
        c.series.push(Series {
            name: "B".into(),
            color: 3,
            points: vec![Some([0., 1., 0.]), Some([4., 3., 0.])],
        });
        let mut s = Scene::default();
        fill_areas(&mut s, &c, |p| pos(p[0] as f32, p[1] as f32), 0.);
        let cells = s.triangles.as_chunks::<24>().0;
        assert_eq!(
            cells.iter().map(|quad| quad[3]).collect::<Vec<_>>(),
            [0., 3., 3., 0.]
        );
        assert_eq!(&cells[0][4..6], &[2., 2.]);
        assert_eq!(&cells[2][..2], &[2., 2.]);
    }

    #[test]
    fn signed_areas_split_at_the_interpolated_crossing() {
        let mut s = Scene::default();
        fill_segment(&mut s, pos(0., 3.), pos(8., 11.), 5., 3);
        let (v, _) = s.triangles.as_chunks::<4>();
        assert_eq!(v[1], [2., 5., 0., 3.]);
        assert_eq!(v[1], v[3]);
    }

    #[test]
    fn bars_align_by_x_across_unsorted_series_with_missing_groups() {
        let mut c = chart(Kind::Bar, &[[100., 9., 0.], [10., -2., 0.], [50., 4., 0.]]);
        c.series.push(Series {
            name: "B".into(),
            color: 3,
            points: vec![Some([10., -1., 0.]), None, Some([100., 2., 0.])],
        });
        let s = layout(&c, 740., 400.).unwrap();
        let rect = |i: usize| s.hits[i].bounds.unwrap();
        assert_eq!(s.hits.len(), 5);
        assert_eq!(rect(0)[3], rect(1)[1]); // positive and negative share zero
        assert!(rect(1)[2] < rect(3)[0] && rect(3)[2] < rect(2)[0]);
        assert!(rect(2)[2] < rect(0)[0] && rect(0)[2] < rect(4)[0]);
        c.series[0].points.push(Some([100., 1., 0.]));
        assert!(layout(&c, 740., 400.).is_err());
    }

    #[test]
    fn compiled_ticks_match_the_previous_ladder_over_decimal_and_float_boundaries() {
        for exponent in -324..=308 {
            let decade = 10.0f64.powf(exponent as f64);
            for multiplier in [0.5, 1.0, 2.0, 2.5, 5.0, 10.0] {
                let boundary = decade * multiplier;
                if !boundary.is_finite() {
                    continue;
                }
                for rough in [boundary.next_down().max(0.0), boundary, boundary.next_up()] {
                    if !rough.is_finite() {
                        continue;
                    }
                    for whole in [false, true] {
                        let legacy = [1.0, 2.0, 2.5, 5.0, 10.0]
                            .into_iter()
                            .map(|multiplier| multiplier * decade)
                            .find(|candidate| *candidate >= rough)
                            .unwrap_or(rough);
                        let legacy = if whole {
                            legacy.ceil().max(1.0)
                        } else {
                            legacy
                        };
                        let expected = if legacy.is_finite() { legacy } else { 0.0 };
                        assert_eq!(cartesian_tick_step(rough, decade, whole), expected);
                    }
                }
            }
        }
        assert_eq!(
            cartesian_tick_layout_id(),
            viz_lang_compiler::stdlib::cartesian_tick_fact().unwrap().id,
        );
    }

    #[test]
    fn histogram_assigns_boundaries_once_and_includes_max() {
        let mut c = chart(
            Kind::Histogram,
            &[[0.1, 0., 0.], [0.3, 0., 0.], [0.4, 0., 0.], [0.7, 0., 0.]],
        );
        c.bins = 6;
        c.series[0].points.insert(1, None);
        let s = layout(&c, 480., 300.).unwrap();
        assert_eq!(
            s.hits.iter().map(|hit| hit.value[1]).collect::<Vec<_>>(),
            [1., 0., 1., 1., 0., 1.]
        );
        assert!(s.hits.iter().all(|hit| (hit.value[2] - 0.1).abs() < 1e-12));
        c.series[0].points = vec![Some([7., 0., 0.]); 5];
        let s = layout(&c, 480., 300.).unwrap();
        assert_eq!(s.hits.len(), 1);
        assert_eq!(s.hits[0].value[1], 5.);
        for n in [0, 201] {
            c.bins = n;
            assert!(layout(&c, 480., 300.).is_err());
        }
    }

    #[test]
    fn heatmap_sparse_cells_quantize_values_and_reject_duplicates() {
        let mut c = chart(
            Kind::Heatmap,
            &[[0., 1., -2.], [10., 1., -1.], [0., 4., 0.], [10., 10., 2.]],
        );
        let s = layout(&c, 490., 280.).unwrap();
        assert_eq!(s.hits.len(), 4);
        assert!(s.hits[0].pos[0] < s.hits[1].pos[0]);
        assert!(s.hits[0].pos[1] > s.hits[2].pos[1]);
        assert_eq!(s.ranges[2], [-2., 2.]);
        let colors: Vec<_> = s
            .triangles
            .as_chunks::<24>()
            .0
            .iter()
            .map(|cell| cell[3])
            .collect();
        assert_eq!(colors, [0., 1., 2., 3., 0., 1., 2., 3.]);
        c.series[0].points.push(Some([-0., 1., 0.]));
        assert!(layout(&c, 490., 280.).is_err());
    }

    #[test]
    fn donut_orders_slices_clockwise_and_omits_empty_rows() {
        let mut c = chart(Kind::Donut, &[[1., 1., 0.], [2., 0., 0.], [3., 3., 0.]]);
        c.series[0].points.insert(2, None);
        c.categories = vec!["One".into(), "".into(), "".into(), "Other".into()];
        let s = layout(&c, 640., 360.).unwrap();
        assert_eq!(s.hits.len(), 2);
        assert_eq!(s.hits[1].index, 3);
        assert!(s.hits[0].pos[0] > 320. && s.hits[0].pos[1] < 180.);
        assert!(s.hits[1].pos[0] < 320. && s.hits[1].pos[1] > 180.);
        assert!(s.labels.iter().any(|l| l.text == "One 25%"));
        for invalid in [-1., 0.] {
            c.series[0].points = vec![Some([0., invalid, 0.])];
            assert!(layout(&c, 640., 360.).is_err());
        }
    }

    #[test]
    fn constant_and_extreme_values_remain_finite() {
        for values in [
            vec![[0., 3., 0.]],
            vec![[f64::MIN, f64::MAX, 0.], [f64::MAX, f64::MIN, 0.]],
            vec![[1., f64::from_bits(1), 0.], [1., f64::from_bits(2), 0.]],
        ] {
            for kind in [Kind::Line, Kind::Area, Kind::Scatter] {
                let c = chart(kind, &values);
                let s = layout(&c, 280., 240.).unwrap();
                check_scene(&s, 280., 240.);
            }
        }
        assert_eq!(number(0.001, 0.), "0.001");
        assert_eq!(number(-25_000., 5_000.), "-25k");
    }
}
