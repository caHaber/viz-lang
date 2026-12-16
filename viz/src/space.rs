//! Spatial marks in world coordinates. The camera and depth buffer belong to
//! the renderer, so rotating the plot does not rebuild the data geometry.
use crate::{Chart, Kind, Scene, Series};
use std::collections::{BTreeMap, BTreeSet};

type Point = [f32; 3];
type Sample = [f64; 3];
type Cell = (usize, usize);

const Z: f32 = 0.65;
const INK: u8 = 4;
const GRID: u8 = 5;
const AXIS: u8 = 7;

/// Palette slots for single-series bars that straddle the zero plane.
#[derive(Debug, serde::Serialize)]
pub struct BarSigns {
    pub negative: u8,
    pub positive: u8,
    pub zero: u8,
}

pub fn layout(chart: &Chart) -> Result<Scene, String> {
    let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
    let mut count = 0;
    for p in chart.series.iter().flat_map(|s| s.points.iter().flatten()) {
        for i in 0..3 {
            if !p[i].is_finite() {
                return Err("spatial coordinates must be finite".into());
            }
            bounds[i][0] = bounds[i][0].min(p[i]);
            bounds[i][1] = bounds[i][1].max(p[i]);
        }
        count += 1;
    }
    if count == 0 {
        return Err("a spatial plot needs at least one x, y, z sample".into());
    }
    if chart.kind == Kind::Bar3d {
        bounds[2][0] = bounds[2][0].min(0.0);
        bounds[2][1] = bounds[2][1].max(0.0);
    }
    let mut ranges = bounds.map(expand_constant);
    let mut positions = None;
    if chart.kind == Kind::Bar3d {
        let coords = columns(&chart.series);
        for i in 0..2 {
            if coords[i].len() > 1 {
                let gap = min_gap(&coords[i]);
                let [lo, hi] = ranges[i];
                ranges[i] = [
                    (lo - gap * 0.5).max(f64::MIN),
                    (hi + gap * 0.5).min(f64::MAX),
                ];
            }
        }
        positions = Some(coords);
    }

    let mut scene = Scene {
        spatial: true,
        ranges,
        sign_bars: (chart.kind == Kind::Bar3d
            && chart.series.len() == 1
            && bounds[2][0] < 0.0
            && bounds[2][1] > 0.0)
            .then_some(BarSigns {
                negative: 0,
                positive: 3,
                zero: AXIS,
            }),
        ..Default::default()
    };
    axes(&mut scene, chart, positions.as_ref());
    match chart.kind {
        Kind::Surface => surface(&mut scene, chart)?,
        Kind::Line3d | Kind::Scatter3d => paths(&mut scene, chart, count),
        Kind::Bar3d => bars(&mut scene, chart, positions.as_ref().unwrap())?,
        _ => return Err("expected a surface, line3d, scatter3d or bar3d".into()),
    }
    Ok(scene)
}

fn expand_constant([lo, hi]: [f64; 2]) -> [f64; 2] {
    [false, true].map(|upper| crate::plane::spatial_domain_endpoint(lo, hi, upper))
}

fn coordinate(v: f64, [lo, hi]: [f64; 2]) -> f32 {
    (crate::plane::axis_fraction(v, lo, hi) * 2.0 - 1.0) as f32
}

fn position(scene: &Scene, p: Sample) -> Point {
    let [x, y, z] = scene.ranges;
    [
        coordinate(p[0], x),
        coordinate(p[1], y),
        Z * coordinate(p[2], z),
    ]
}

fn columns(series: &[Series]) -> [Vec<f64>; 2] {
    [0, 1].map(|i| {
        let mut values: Vec<_> = series
            .iter()
            .flat_map(|s| s.points.iter().flatten().map(|p| p[i]))
            .collect();
        values.sort_by(f64::total_cmp);
        values.dedup();
        values
    })
}

fn cell(columns: &[Vec<f64>; 2], p: Sample) -> Cell {
    // Numeric equality intentionally identifies positive and negative zero.
    let [x, y] = [0, 1].map(|i| columns[i].partition_point(|&v| v < p[i]));
    (x, y)
}

fn min_gap(values: &[f64]) -> f64 {
    values
        .windows(2)
        .map(|v| v[1] - v[0])
        .fold(f64::MAX, f64::min)
}

fn ticks([lo, hi]: [f64; 2]) -> Vec<f64> {
    let target = (hi - lo) / 4.0;
    if target == 0.0 || !target.is_finite() {
        return if lo < 0.0 && hi > 0.0 {
            vec![lo, 0.0, hi]
        } else {
            vec![lo, hi]
        };
    }
    let base = 10.0f64.powf(target.log10().floor());
    let step = crate::plane::spatial_tick_step(target, base);
    if step <= 0.0 {
        return vec![lo, hi];
    }
    let first = (lo / step).ceil();
    let mut ticks = Vec::new();
    for i in 0..=5 {
        let value = (first + i as f64) * step;
        if value >= lo && value <= hi && ticks.last() != Some(&value) {
            ticks.push(value);
        }
    }
    if ticks.len() < 2 { vec![lo, hi] } else { ticks }
}

fn number(x: f64) -> String {
    if x == 0.0 {
        return "0".to_string();
    }
    if !(0.0001..100_000.0).contains(&x.abs()) {
        return format!("{x:.2e}");
    }
    format!("{x:.6}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

fn axes(scene: &mut Scene, chart: &Chart, columns: Option<&[Vec<f64>; 2]>) {
    let [lo, hi] = scene.ranges[2];
    let base = Z * coordinate(0.0, scene.ranges[2]);
    for i in 0..3 {
        let mut values = if let Some(cols) = columns
            && i < 2
        {
            let col = &cols[i];
            let n = col.len().min(5);
            (0..n)
                .map(|j| col[j * (col.len() - 1) / (n - 1).max(1)])
                .collect()
        } else {
            ticks(scene.ranges[i])
        };
        if i == 2 && scene.sign_bars.is_some() && !values.contains(&0.0) {
            values.insert(values.partition_point(|v| *v < 0.0), 0.0);
        }
        let mut text: Vec<_> = values.iter().copied().map(number).collect();
        let mut title = chart.axes[i].clone();
        // Show small differences around a large common offset without labelling
        // two distinct ticks identically.
        if text.windows(2).any(|a| a[0] == a[1]) {
            let reference = values[0];
            text = values.iter().map(|v| number(v - reference)).collect();
            title = format!("{title} (Δ from {reference:e})");
        }
        for (v, mut label) in values.into_iter().zip(text) {
            let t = coordinate(v, scene.ranges[i]);
            if let Some(cols) = columns
                && i == 0
                && chart.categories.len() == cols[0].len()
            {
                let k = cols[0].partition_point(|&x| x < v);
                label = chart.categories[k].clone();
            }
            if i < 2 {
                let a = if i == 0 { [t, -1.0, -Z] } else { [-1.0, t, -Z] };
                let b = if i == 0 { [t, 1.0, -Z] } else { [1.0, t, -Z] };
                scene.line(a, b, GRID);
                let tick = if i == 0 {
                    [t, -1.12, -Z - 0.04]
                } else {
                    [-1.12, t, -Z - 0.04]
                };
                scene.label(tick, label, if i == 0 { "left" } else { "right" }, false);
            } else {
                scene.line([-1.0, 1.0, t * Z], [-1.05, 1.05, t * Z], AXIS);
                scene.label(
                    [-1.08, 1.08, t * Z],
                    label,
                    "right",
                    v == 0.0 && scene.sign_bars.is_some(),
                );
            }
        }
        if !title.is_empty() {
            let anchor = [
                [0.0, -1.31, -Z - 0.12],
                [-1.31, 0.0, -Z - 0.12],
                [-1.0, 1.0, Z + 0.16],
            ][i];
            scene.label(anchor, title, "center", true);
        }
    }
    let zero_plane = (chart.kind == Kind::Bar3d && lo < 0.0 && hi > 0.0).then_some(base);
    for z in std::iter::once(-Z).chain(zero_plane) {
        let perimeter = [
            [-1.0, -1.0, z],
            [1.0, -1.0, z],
            [1.0, 1.0, z],
            [-1.0, 1.0, z],
        ];
        for i in 0..4 {
            scene.line(perimeter[i], perimeter[(i + 1) % 4], AXIS);
        }
    }
    scene.line([-1.0, 1.0, -Z], [-1.0, 1.0, Z], AXIS);
}

fn paths(scene: &mut Scene, chart: &Chart, count: usize) {
    for (series, s) in chart.series.iter().enumerate() {
        let mut previous = None;
        for (index, p) in s.points.iter().enumerate() {
            let Some(sample) = *p else {
                previous = None;
                continue;
            };
            let q = position(scene, sample);
            scene.hit(q, series, index, sample);
            if chart.kind == Kind::Scatter3d {
                let radius = if count > 5000 {
                    2.0
                } else if count > 500 {
                    3.2
                } else {
                    4.5
                };
                scene.dot(q, s.color, radius);
            } else {
                if let Some(a) = previous {
                    if count <= 2500 {
                        stroke(scene, a, q, s.color)
                    } else {
                        scene.line(a, q, s.color)
                    }
                }
                let end = s.points.get(index + 1).is_none_or(Option::is_none);
                if count <= 60 || previous.is_none() || end {
                    scene.dot(
                        q,
                        s.color,
                        if count <= 60 || previous.is_none() && end {
                            3.5
                        } else {
                            2.0
                        },
                    );
                }
            }
            previous = Some(q);
        }
    }
}

// Four flat sides give a path visible weight even when viewed edge-on.
// Use an auxiliary axis that cannot be parallel to the segment direction.
fn stroke(scene: &mut Scene, a: Point, b: Point, color: u8) {
    fn cross([x, y, z]: Point, [u, v, w]: Point) -> Point {
        [y * w - z * v, z * u - x * w, x * v - y * u]
    }
    fn unit(v: Point) -> Point {
        let length = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        v.map(|x| x / length)
    }
    let d: Point = std::array::from_fn(|i| b[i] - a[i]);
    if d.iter().all(|x| x.abs() < 1e-7) {
        return;
    }
    let v = unit(d);
    let reference = if v[2].abs() > 0.8 {
        [1., 0., 0.]
    } else {
        [0., 0., 1.]
    };
    let u = unit(cross(v, reference));
    let w = cross(v, u);
    let offsets = [u, w, u.map(|x| -x), w.map(|x| -x)];
    let vertex = |p: Point, k: usize| std::array::from_fn(|i| p[i] + 0.013 * offsets[k % 4][i]);
    for k in 0..4 {
        scene.triangle(vertex(a, k), vertex(a, k + 1), vertex(b, k), color);
        scene.triangle(vertex(b, k + 1), vertex(b, k), vertex(a, k + 1), color);
    }
}

fn bars(scene: &mut Scene, chart: &Chart, columns: &[Vec<f64>; 2]) -> Result<(), String> {
    let spacing = |axis: usize| {
        let map = |x| coordinate(x, scene.ranges[axis]);
        columns[axis]
            .windows(2)
            .map(|v| map(v[1]) - map(v[0]))
            .fold(1.0, f32::min)
    };
    let group_width = spacing(0) * 0.80;
    let group_depth = spacing(1) * 0.75;
    if group_width == 0.0 || group_depth == 0.0 {
        return Err("bar3d positions are too close for the displayed range".into());
    }
    let slot = group_width / chart.series.len() as f32;
    let half_width = slot * 0.45;
    let half_depth = group_depth * 0.5;
    let zero = Z * coordinate(0.0, scene.ranges[2]);
    for (series, s) in chart.series.iter().enumerate() {
        let mut seen = BTreeSet::new();
        for (index, p) in s.points.iter().enumerate() {
            let Some(value) = *p else { continue };
            if !seen.insert(cell(columns, value)) {
                return Err(format!(
                    "bar3d series {} repeats an x, y position at row {}",
                    s.name,
                    index + 1
                ));
            }
            let [x, y, z] = position(scene, value);
            let x = x.clamp(-1.0 + group_width / 2., 1.0 - group_width / 2.) - group_width / 2.
                + slot * (series as f32 + 0.5);
            let y = y.clamp(-1.0 + half_depth, 1.0 - half_depth);
            scene.hit([x, y, z], series, index, value);
            let color = scene.sign_bars.as_ref().map_or(s.color, |signs| {
                if value[2] < 0.0 {
                    signs.negative
                } else if value[2] > 0.0 {
                    signs.positive
                } else {
                    signs.zero
                }
            });
            let face = |h| {
                [
                    [x - half_width, y - half_depth, h],
                    [x + half_width, y - half_depth, h],
                    [x + half_width, y + half_depth, h],
                    [x - half_width, y + half_depth, h],
                ]
            };
            let (base, cap) = (face(zero), face(z));
            scene.triangle(cap[0], cap[1], cap[2], color);
            scene.triangle(cap[2], cap[3], cap[0], color);
            if z != zero {
                scene.triangle(base[0], base[3], base[2], color);
                scene.triangle(base[2], base[1], base[0], color);
            }
            for i in 0..4 {
                let j = (i + 1) % 4;
                scene.line(cap[i], cap[j], INK);
                if z != zero {
                    scene.triangle(base[i], base[j], cap[j], color);
                    scene.triangle(cap[j], cap[i], base[i], color);
                    scene.line(base[i], base[j], INK);
                    scene.line(base[i], cap[i], INK);
                }
            }
        }
    }
    Ok(())
}

// Work on sparse cell coordinates. Never allocate width × height just because
// two columns happen to contain many distinct values. A missing corner
// suppresses the entire quad instead of fabricating a measurement there.
fn surface(scene: &mut Scene, chart: &Chart) -> Result<(), String> {
    let [s] = chart.series.as_slice() else {
        return Err("a surface needs exactly one series".into());
    };
    let columns = columns(&chart.series);
    let mut grid = BTreeMap::new();
    for (index, sample) in s.points.iter().enumerate() {
        let Some(p) = *sample else { continue };
        let q = position(scene, p);
        if grid
            .insert(cell(&columns, p), (q, scene.hits.len()))
            .is_some()
        {
            return Err(format!(
                "surface has more than one height at ({}, {})",
                p[0], p[1]
            ));
        }
        scene.hit(q, 0, index, p);
    }

    let mut joined = vec![false; scene.hits.len()];
    let quad = |x, y| {
        Some([
            *grid.get(&(x, y))?,
            *grid.get(&(x + 1, y))?,
            *grid.get(&(x + 1, y + 1))?,
            *grid.get(&(x, y + 1))?,
        ])
    };
    let [sx, sy] = columns.each_ref().map(|v| v.len().div_ceil(13));
    for &(x, y) in grid.keys() {
        let Some(corners) = quad(x, y) else {
            continue;
        };
        let [a, b, c, d] = corners.map(|(pos, k)| {
            joined[k] = true;
            pos
        });
        // Keep the shorter diagonal to avoid spurious tall ridges.
        if (a[2] - c[2]).abs() <= (b[2] - d[2]).abs() {
            shaded(scene, [a, b, c]);
            shaded(scene, [a, c, d]);
        } else {
            shaded(scene, [a, b, d]);
            shaded(scene, [b, c, d]);
        }
        // Draw each shared edge at most once. Outline the rim and all holes
        // even on grids dense enough to warrant thinning the internal mesh.
        if y.is_multiple_of(sy) || quad(x, y - 1).is_none() {
            scene.line(a, b, INK);
        }
        if x.is_multiple_of(sx) || quad(x - 1, y).is_none() {
            scene.line(a, d, INK);
        }
        if quad(x + 1, y).is_none() {
            scene.line(b, c, INK);
        }
        if quad(x, y + 1).is_none() {
            scene.line(d, c, INK);
        }
    }
    if scene.triangles.is_empty() {
        return Err("surface needs a complete rectangle of x, y coordinates. Use scatter3d for unstructured samples".into());
    }
    // The remaining measurements still deserve a visible hover target even
    // if a nearby gap made every adjacent quad invalid.
    for (i, connected) in joined.into_iter().enumerate() {
        if !connected {
            let p = scene.hits[i].pos;
            scene.dot(p, band(p), 2.5);
        }
    }
    Ok(())
}

fn clip(vertices: &[Point], z: f32, above: bool) -> Vec<Point> {
    let mut out = Vec::with_capacity(5);
    let Some(&last) = vertices.last() else {
        return out;
    };
    let inside = |v: Point| if above { v[2] >= z } else { v[2] <= z };
    let mut a = last;
    for &b in vertices {
        if inside(a) != inside(b) {
            let t = (z - a[2]) / (b[2] - a[2]);
            let edge = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, z];
            if edge != a && edge != b {
                out.push(edge);
            }
        }
        if inside(b) {
            out.push(b);
        }
        a = b;
    }
    out
}

fn band(p: Point) -> u8 {
    [-Z * 0.5, 0.0, Z * 0.5].partition_point(|&cut| cut <= p[2]) as u8
}

// Split triangles exactly where they meet each height threshold. Colors are
// piecewise constant and topology is preserved without smoothing the data.
fn shaded(scene: &mut Scene, triangle: [Point; 3]) {
    let colors = triangle.map(band);
    let low = *colors.iter().min().unwrap();
    let high = *colors.iter().max().unwrap();
    if high == low {
        scene.triangle(triangle[0], triangle[1], triangle[2], low);
        return;
    }
    for color in low..=high {
        let level = |band: u8| (band as f32 - 2.) * Z * 0.5;
        let bottom = clip(&triangle, level(color), true);
        let polygon = clip(&bottom, level(color + 1), false);
        for i in 2..polygon.len() {
            scene.triangle(polygon[0], polygon[i - 1], polygon[i], color);
        }
    }
}

/// Axes draw independently from device-resident data. Numeric labels can be
/// added after the first mesh has already been submitted for presentation.
pub fn axes_only(chart: &Chart, ranges: [[f64; 2]; 3]) -> Scene {
    let mut scene = Scene {
        spatial: true,
        ranges,
        ..Default::default()
    };
    // Direct Rust users can also supply ranges, independently of Wasm's
    // request validation. Do not invoke a checked scalar on invalid bounds.
    if ranges
        .iter()
        .all(|[lo, hi]| lo.is_finite() && hi.is_finite() && lo <= hi)
    {
        axes(&mut scene, chart, None);
    }
    scene
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chart(kind: Kind, rows: impl IntoIterator<Item = Sample>) -> Chart {
        Chart {
            facets: Vec::new(),
            uncertainty: None,
            interaction: None,
            selection_keys: None,
            frame_times: None,
            kind,
            title: "Test".into(),
            axes: ["x".into(), "y".into(), "z".into()],
            series: vec![Series {
                name: "A".into(),
                points: rows.into_iter().map(Some).collect(),
                color: 3,
            }],
            bins: 12,
            categories: vec![],
        }
    }

    fn assert_geometry(scene: &Scene) {
        assert!(scene.spatial);
        assert!(
            scene
                .ranges
                .iter()
                .all(|[a, b]| a.is_finite() && b.is_finite() && a < b)
        );
        assert_eq!(scene.triangles.len() % 12, 0);
        assert_eq!(scene.lines.len() % 8, 0);
        assert_eq!(scene.dots.len() % 5, 0);
        assert!(
            scene
                .triangles
                .iter()
                .chain(&scene.lines)
                .chain(&scene.dots)
                .all(|v| v.is_finite())
        );
        assert!(
            scene
                .labels
                .iter()
                .all(|l| l.pos.iter().all(|v| v.is_finite()))
        );
        assert!(
            scene
                .hits
                .iter()
                .all(|h| h.pos.iter().all(|v| v.is_finite()))
        );
        for p in scene.triangles.as_chunks::<4>().0 {
            assert!(p[0].abs() <= 1.02 && p[1].abs() <= 1.02 && p[2].abs() <= Z + 0.02);
            let neutral_cap = scene
                .sign_bars
                .as_ref()
                .is_some_and(|signs| p[3] == f32::from(signs.zero));
            assert!((0.0..=3.0).contains(&p[3]) || neutral_cap);
        }
    }

    fn projected_area(scene: &Scene) -> f64 {
        scene
            .triangles
            .as_chunks::<12>()
            .0
            .iter()
            .map(|t| {
                (((t[4] - t[0]) * (t[9] - t[1]) - (t[5] - t[1]) * (t[8] - t[0])).abs() * 0.5) as f64
            })
            .sum()
    }

    #[test]
    fn stepped_surface_preserves_area_and_height_bands_for_any_row_order() {
        let mut c = chart(
            Kind::Surface,
            [[0., 0., 0.], [1., 1., 1.], [1., 0., 1.], [0., 1., 0.]],
        );
        let s = layout(&c).unwrap();
        assert_geometry(&s);
        assert!((projected_area(&s) - 4.0).abs() < 1e-5);
        let mut seen = [false; 4];
        for t in s.triangles.as_chunks::<12>().0 {
            let color = t[3] as usize;
            seen[color] = true;
            for vertex in t.as_chunks::<4>().0 {
                let low = Z * (color as f32 * 0.5 - 1.0);
                assert!((low - 1e-6..=low + Z * 0.5 + 1e-6).contains(&vertex[2]));
                assert_eq!(vertex[3], color as f32);
            }
        }
        assert!(seen.into_iter().all(|v| v));
        c.series[0].points.reverse();
        let reversed = layout(&c).unwrap();
        assert_eq!(s.triangles, reversed.triangles);
        assert_eq!(s.lines, reversed.lines);
        assert_eq!(reversed.hits[0].value, [0., 1., 0.]);
    }

    #[test]
    fn cuts_through_vertices_preserve_total_area() {
        let heights = [-Z, -Z * 0.5, -Z * 0.25, 0.0, Z * 0.5, Z];
        for a in heights {
            for b in heights {
                for c in heights {
                    let mut s = Scene::default();
                    shaded(&mut s, [[0., 0., a], [1., 0., b], [0., 1., c]]);
                    assert!((projected_area(&s) - 0.5).abs() < 1e-6, "{a}, {b}, {c}");
                }
            }
        }
    }

    #[test]
    fn missing_surface_corner_preserves_a_hole() {
        let mut c = chart(
            Kind::Surface,
            (0..4).flat_map(|x| (0..4).map(move |y| [x as f64, y as f64, 10.0])),
        );
        c.series[0].points[5] = None;
        let scene = layout(&c).unwrap();
        assert_geometry(&scene);
        assert_eq!(scene.hits.len(), 15);
        assert_eq!(scene.dots.len(), 3 * 5);
        assert_eq!(scene.dots[..3], scene.hits[0].pos);
        assert_eq!(scene.triangles.len(), 5 * 2 * 12);
        assert!((projected_area(&scene) - 4.0 * 5.0 / 9.0).abs() < 1e-5);
        c.series[0].points.push(Some([-0., 0., -10.]));
        assert!(layout(&c).unwrap_err().contains("more than one height"));
        let sparse = chart(Kind::Surface, (0..500).map(|x| [x as f64, x as f64, 1.0]));
        assert!(layout(&sparse).unwrap_err().contains("scatter3d"));
    }

    #[test]
    fn signed_grouped_bars_have_zero_plane_separate_caps_and_one_hit_each() {
        let mut c = chart(Kind::Bar3d, [[0., 0., 3.], [1., 0., -2.]]);
        let mut second = c.series[0].clone();
        second.color = 2;
        second.name = "B".into();
        c.series.push(second);
        c.categories = vec!["Spring".into(), "Autumn".into()];
        let scene = layout(&c).unwrap();
        assert_geometry(&scene);
        assert!(scene.sign_bars.is_none());
        assert_eq!(scene.ranges[2], [-2., 3.]);
        assert_eq!(scene.hits.len(), 4);
        assert_eq!(scene.triangles.len(), 4 * 12 * 12);
        assert!(scene.labels.iter().any(|l| l.text == "Spring"));
        assert!(scene.hits[0].pos[0] < scene.hits[2].pos[0]);
        assert!(scene.hits[2].pos[0] < scene.hits[1].pos[0]);
        let baseline = Z * coordinate(0., scene.ranges[2]);
        for (cap, hit) in scene.triangles.as_chunks::<144>().0.iter().zip(&scene.hits) {
            assert_eq!(cap[2], hit.pos[2]);
            assert_eq!(cap[2 * 12 + 2], baseline);
            assert!(
                cap.as_chunks::<4>()
                    .0
                    .iter()
                    .all(|vertex| vertex[3] == c.series[hit.series].color as f32)
            );
        }
        c.series[0].points.push(Some([0., 0., -1.]));
        assert!(layout(&c).is_err());
    }

    #[test]
    fn single_series_colors_signed_bars_without_reassigning_hits() {
        let mut c = chart(Kind::Bar3d, [[0., 0., -3.], [1., 0., 2.], [2., 0., -0.]]);
        c.series[0].points.insert(1, None);
        let scene = layout(&c).unwrap();
        assert_geometry(&scene);
        let BarSigns {
            negative,
            positive,
            zero,
        } = *scene.sign_bars.as_ref().unwrap();
        assert_ne!(negative, positive);
        assert_eq!(zero, AXIS);
        assert_eq!(scene.ranges[2], [-3., 2.]);
        let mut vertex = 0;
        let baseline = Z * coordinate(0., scene.ranges[2]);
        for (hit, (index, color, triangles)) in
            scene
                .hits
                .iter()
                .zip([(0, negative, 12), (2, positive, 12), (3, zero, 2)])
        {
            let count = triangles * 12;
            let bar = &scene.triangles[vertex..vertex + count];
            assert_eq!(hit.series, 0);
            assert_eq!(hit.index, index);
            assert_eq!(hit.value, c.series[0].points[index].unwrap());
            assert_eq!(bar[2], hit.pos[2]);
            assert!(bar.as_chunks::<4>().0.iter().all(|v| v[3] == color as f32));
            assert!(bar.as_chunks::<4>().0.iter().any(|v| v[2] == baseline));
            vertex += count;
        }
        assert_eq!(vertex, scene.triangles.len());
        assert!(
            scene
                .labels
                .iter()
                .any(|l| l.text == "0" && l.pos[2] == baseline)
        );
        c.series[0].points[0] = Some([0., 0., 3.]);
        let nonnegative = layout(&c).unwrap();
        assert!(nonnegative.sign_bars.is_none());
        assert!(
            nonnegative
                .triangles
                .as_chunks::<4>()
                .0
                .iter()
                .all(|v| v[3] == c.series[0].color as f32)
        );
    }

    #[test]
    fn paths_respect_gaps_indices_and_independent_series() {
        let mut c = chart(Kind::Line3d, [[2., 1., 7.], [2., 1., 8.], [2., 1., 9.]]);
        c.series[0].points.insert(2, None);
        c.series.push(c.series[0].clone());
        let s = layout(&c).unwrap();
        assert_geometry(&s);
        assert_eq!(s.triangles.len(), 2 * 8 * 12);
        assert_eq!(s.hits.len(), 6);
        assert_eq!((s.hits[5].series, s.hits[5].index), (1, 3));
        c.kind = Kind::Scatter3d;
        let dots = layout(&c).unwrap();
        assert_eq!(dots.dots.len(), 6 * 5);
        assert!(dots.triangles.is_empty());
    }

    #[test]
    fn finite_extremes_constant_and_adjacent_coordinates_stay_distinguishable() {
        for [a, b] in [
            [f64::MIN, f64::MAX],
            [1e30f64, 1e30f64.next_up()],
            [0., f64::from_bits(1)],
            [42., 42.],
            [f64::MAX, f64::MAX],
        ] {
            let s = layout(&chart(Kind::Scatter3d, [[a; 3], [b; 3]])).unwrap();
            assert_geometry(&s);
            if a != b {
                assert_eq!(s.hits[0].pos, [-1., -1., -Z]);
                assert_eq!(s.hits[1].pos, [1., 1., Z]);
            }
        }
        assert!(layout(&chart(Kind::Line3d, [])).is_err());
        assert!(layout(&chart(Kind::Scatter3d, [[f64::NAN; 3]])).is_err());
        assert_geometry(&layout(&chart(Kind::Bar3d, [[0.; 3]])).unwrap());
    }
}
