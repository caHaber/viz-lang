//! Bounded directed diagrams. Edge identity is the projected row slot even
//! when sorting nodes or allocating Sankey ports in a different order.
mod graph;
mod layers;
use super::{pos, rect, shorten, stroke};
use crate::{Chart, Kind, Scene};
pub use graph::{GraphFlow, graph_flow, numeric_flow};
use serde::Serialize;
use std::collections::BTreeSet;

pub const MAX_NODES: usize = 64;
pub const MAX_EDGES: usize = 256;

#[derive(Debug, Serialize)]
pub struct Diagram {
    pub kind: Kind,
    pub viewport: [f32; 2],
    pub vertical: bool,
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}
#[derive(Debug, Serialize)]
pub struct Node {
    pub id: usize,
    pub label: String,
    pub layer: usize,
    pub incoming: f64,
    pub outgoing: f64,
    pub bounds: [f32; 4],
}
#[derive(Debug, Serialize)]
pub struct Edge {
    pub slot: usize,
    pub source: usize,
    pub target: usize,
    pub weight: f64,
    pub thickness: f32,
    pub feedback: bool,
    /// Cubic Bezier controls in CSS pixels. A matrix cell has a rectangle instead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub curve: Option<[[f32; 2]; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell: Option<[f32; 4]>,
}
impl Edge {
    fn value(&self) -> [f64; 3] {
        [self.source as f64, self.target as f64, self.weight]
    }
}
fn valid_label(label: &str) -> bool {
    !label.trim().is_empty() && label.chars().count() <= 96 && !label.contains(char::is_control)
}
fn endpoint(n: f64) -> Result<usize, String> {
    if n.fract() != 0.0 || !(0.0..MAX_NODES as f64).contains(&n) {
        return Err(format!(
            "source and target must be integer node IDs from 0 to {}",
            MAX_NODES - 1
        ));
    }
    Ok(n as usize)
}
fn diagram(chart: &Chart, viewport: [f32; 2]) -> Result<Diagram, String> {
    let mut edges = Vec::new();
    let mut count = 0;
    let mut seen = BTreeSet::new();
    for (slot, row) in chart.series[0].points.iter().enumerate() {
        let Some([a, b, weight]) = *row else { continue };
        if edges.len() == MAX_EDGES {
            return Err(format!(
                "diagrams support at most {MAX_EDGES} visible edges"
            ));
        }
        let source = endpoint(a)?;
        let target = endpoint(b)?;
        if weight < 0.0 || (chart.kind == Kind::Sankey && weight == 0.0) {
            return Err(format!(
                "edge {slot} needs a nonnegative weight and a Sankey edge needs a positive weight"
            ));
        }
        if chart.kind == Kind::Matrix && !seen.insert((source, target)) {
            return Err(format!(
                "duplicate matrix cell at source {source}, target {target}"
            ));
        }
        count = count.max(source.max(target) + 1);
        edges.push(Edge {
            slot,
            source,
            target,
            weight,
            thickness: 0.,
            feedback: false,
            curve: None,
            cell: None,
        });
    }
    if edges.is_empty() {
        return Err("a diagram needs at least one visible edge".into());
    }
    if !chart.categories.is_empty() {
        if chart.categories.len() < count || chart.categories.len() > MAX_NODES {
            return Err(format!(
                "supply one label per node ID, up to {MAX_NODES} nodes"
            ));
        }
        count = chart.categories.len();
    }
    let mut nodes = Vec::with_capacity(count);
    for id in 0..count {
        let label = chart
            .categories
            .get(id)
            .cloned()
            .unwrap_or_else(|| id.to_string());
        if !valid_label(&label) {
            return Err(format!(
                "node {id} needs a printable label of 1–96 characters"
            ));
        }
        nodes.push(Node {
            id,
            label,
            layer: 0,
            incoming: 0.,
            outgoing: 0.,
            bounds: [0.; 4],
        });
    }
    for edge in &edges {
        nodes[edge.source].outgoing += edge.weight;
        nodes[edge.target].incoming += edge.weight;
    }
    if nodes
        .iter()
        .any(|node| !node.incoming.is_finite() || !node.outgoing.is_finite())
    {
        return Err("diagram totals exceed the finite f64 range".into());
    }
    Ok(Diagram {
        kind: chart.kind,
        viewport,
        vertical: false,
        nodes,
        edges,
    })
}

pub(super) fn draw(scene: &mut Scene, chart: &Chart, w: f32, h: f32) -> Result<(), String> {
    let mut d = diagram(chart, [w, h])?;
    let max_weight = d.edges.iter().map(|e| e.weight).fold(0., f64::max);
    let last = (d.nodes.len() - 1) as f64;
    scene.ranges = [[0., last], [0., last], [0., max_weight]];
    if chart.kind == Kind::Matrix {
        matrix(scene, &mut d, max_weight)?;
    } else {
        route(scene, &mut d, max_weight)?;
    }
    scene.diagram = Some(d);
    Ok(())
}

fn matrix(scene: &mut Scene, d: &mut Diagram, max_weight: f64) -> Result<(), String> {
    let [w, h] = d.viewport;
    let n = d.nodes.len() as f32;
    let gutter = (w * 0.24).min(150.);
    let side = (w - gutter - 12.).min(h - 58.);
    let step = side / n;
    if step < 5. {
        return Err("matrix cells need at least 5 CSS pixels each".into());
    }
    let left = (w + gutter - side) * 0.5;
    let top = (h + 36. - side) * 0.5;
    let inset = (step * 0.04).min(2.);
    for node in &mut d.nodes {
        let offset = (node.id as f32 + 0.5) * step;
        let y = top + offset;
        node.layer = node.id;
        node.bounds = [left - gutter, y - step / 2., left - 4., y + step / 2.];
        if step >= 15. {
            scene.label(
                pos(left - 10., y),
                shorten(&node.label, gutter - 12.),
                "right",
                true,
            );
            scene.label(
                pos(left + offset, top - 14.),
                shorten(&node.label, step - 4.),
                "center",
                true,
            );
        }
    }
    let cell = |row: usize, col: usize| {
        let x = left + col as f32 * step;
        let y = top + row as f32 * step;
        [x + inset, y + inset, x + step - inset, y + step - inset]
    };
    for i in 0..d.nodes.len() {
        for j in 0..d.nodes.len() {
            rect(scene, cell(i, j), 5);
        }
    }
    for e in &mut d.edges {
        let bounds = cell(e.source, e.target);
        let fraction = if max_weight > 0. {
            e.weight / max_weight
        } else {
            0.
        };
        let color = if fraction > 0.7 {
            0
        } else if fraction > 0.3 {
            2
        } else {
            1
        };
        rect(scene, bounds, color);
        e.cell = Some(bounds);
        if step > 27. {
            let [l, t, r, b] = bounds;
            let x = (l + r) / 2.;
            let y = (t + b) / 2.;
            if color == 0 {
                rect(scene, [x - 11., y - 10., x + 11., y + 10.], 6);
            }
            scene.label(
                pos(x, y),
                shorten(&e.weight.to_string(), step - 6.),
                "center",
                true,
            );
        }
        scene.hit_rect(bounds, 0, e.slot, e.value());
    }
    Ok(())
}

// Work in (forward, transverse) coordinates. Mirror the result on narrow
// screens so ports, path widths, labels and hit tests share the same layout.
fn route(scene: &mut Scene, d: &mut Diagram, max_weight: f64) -> Result<(), String> {
    let pairs = d
        .edges
        .iter()
        .map(|edge| (edge.source, edge.target))
        .collect::<Vec<_>>();
    let flow = d.kind == Kind::Flow;
    let ranks = layers::layers(d.nodes.len(), &pairs, flow)?;
    for (index, layer) in ranks.iter().enumerate() {
        for &id in layer {
            d.nodes[id].layer = index
        }
    }
    let [w, h] = d.viewport;
    let vertical = w < 620. && h > w;
    d.vertical = vertical;
    let (along, across) = if vertical { (h, w) } else { (w, h) };
    let xy = |x, y| if vertical { [y, x] } else { [x, y] };
    let feedback = d
        .edges
        .iter()
        .any(|e| d.nodes[e.source].layer >= d.nodes[e.target].layer);
    let lane = if feedback { 35.0 } else { 0.0 };
    let cross = across - 24. - lane;
    let step = along / ranks.len() as f32;
    let depth = if flow {
        (step * 0.74).min(if vertical { 52. } else { 164. })
    } else {
        13.
    };
    let mass = |node: &Node| node.incoming.max(node.outgoing);
    let mut scale = f64::INFINITY;
    let mut span_limit = f32::INFINITY;
    for layer in &ranks {
        let count = layer.len() as f32;
        let min = if flow {
            if vertical { 44. } else { 28. }
        } else {
            3.
        };
        // A narrow vertical rank can trade a little whitespace for its
        // 44 px touch targets. Keep normal layouts and Sankey spacing stable.
        let gaps = count - 1.;
        let space = match (flow, vertical) {
            (true, true) => (cross - count * min).clamp(gaps * 8., gaps * 12.),
            (true, false) => gaps * 12.,
            _ => gaps * 28.,
        };
        let free = cross - space;
        if step < depth + 12. || free < count * min {
            return Err(
                "diagram is too crowded for this viewport, enlarge the chart or filter nodes"
                    .into(),
            );
        }
        span_limit = span_limit.min(free / count);
        if !flow {
            let total = layer.iter().map(|&i| mass(&d.nodes[i])).sum::<f64>();
            if !total.is_finite() {
                return Err("Sankey layer weight overflow".into());
            }
            if total > 0. {
                scale = scale.min(f64::from(free) / total);
            }
        }
    }
    let span = |node: &Node| {
        if flow {
            span_limit.min(if vertical { 192. } else { 62. })
        } else {
            (mass(node) * scale) as f32
        }
    };
    let mut ports = vec![[0.; 2]; d.nodes.len()];
    for (rank, layer) in ranks.iter().enumerate() {
        let x = if ranks.len() == 1 {
            along / 2.
        } else {
            let margin = if flow { depth / 2. + 10. } else { 20. };
            margin + rank as f32 * (along - 2. * margin) / (ranks.len() - 1) as f32
        };
        let used = layer.iter().map(|&id| span(&d.nodes[id])).sum::<f32>();
        let space = (cross - used) / (layer.len().max(1) as f32);
        let mut cursor = 12. + lane + space * 0.5;
        for &id in layer {
            let node = &mut d.nodes[id];
            let length = span(node);
            if !length.is_finite() {
                return Err("Sankey weights cannot be represented at this scale".into());
            }
            let [l, t] = xy(x - depth / 2., cursor);
            let [r, b] = xy(x + depth / 2., cursor + length);
            node.bounds = [l, t, r, b];
            ports[id] = if flow {
                [cursor + length / 2.; 2]
            } else {
                [node.incoming, node.outgoing].map(|v| cursor + (length - (v * scale) as f32) * 0.5)
            };
            cursor += length + space;
        }
    }
    // Sort ports by the opposite node's cross-axis position. Keep original
    // edges in input order for picking, including gaps in the projected series.
    let cross_axis = usize::from(!vertical);
    let mut starts = vec![0.; d.edges.len()];
    let mut ends = starts.clone();
    for e in &mut d.edges {
        e.thickness = if flow {
            2. + if max_weight > 0. {
                2. * (e.weight / max_weight) as f32
            } else {
                0.
            }
        } else {
            (e.weight * scale) as f32
        };
        if !(e.thickness > 0. && e.thickness.is_finite()) {
            return Err("Sankey width cannot be represented at this scale".into());
        }
    }
    for (side, positions) in [(&mut ends), (&mut starts)].into_iter().enumerate() {
        let mut order: Vec<_> = (0..d.edges.len()).collect();
        let other = |i: usize| {
            if side == 1 {
                d.edges[i].target
            } else {
                d.edges[i].source
            }
        };
        order.sort_by(|&a, &b| {
            d.nodes[other(a)].bounds[cross_axis].total_cmp(&d.nodes[other(b)].bounds[cross_axis])
        });
        for i in order {
            let e = &d.edges[i];
            let node = if side == 1 { e.source } else { e.target };
            let size = if flow { 0. } else { e.thickness };
            positions[i] = ports[node][side] + size / 2.;
            ports[node][side] += size;
        }
    }
    let axis = usize::from(vertical);
    for (i, e) in d.edges.iter_mut().enumerate() {
        let a = &d.nodes[e.source];
        let b = &d.nodes[e.target];
        e.feedback = a.layer >= b.layer;
        let curve = if e.feedback {
            let x = (a.bounds[axis] + a.bounds[axis + 2]) * 0.5;
            let y = (b.bounds[axis] + b.bounds[axis + 2]) * 0.5;
            let offset = if e.source == e.target {
                depth * 0.22
            } else {
                0.
            };
            [
                xy(x + offset, a.bounds[cross_axis]),
                xy(x + offset, 4.),
                xy(y - offset, 4.),
                xy(y - offset, b.bounds[cross_axis]),
            ]
        } else {
            let x = a.bounds[axis + 2];
            let y = b.bounds[axis];
            let middle = (x + y) * 0.5;
            [
                xy(x, starts[i]),
                xy(middle, starts[i]),
                xy(middle, ends[i]),
                xy(y, ends[i]),
            ]
        };
        e.curve = Some(curve);
        draw_edge(scene, e, curve, flow, vertical);
    }
    for node in &d.nodes {
        let [l, t, r, b] = node.bounds;
        let y = (t + b) * 0.5;
        let x = (l + r) * 0.5;
        if flow {
            rect(scene, node.bounds, 0);
            rect(
                scene,
                [l + 1.5, t + 1.5, r - 1.5, b - 1.5],
                if node.layer == 0 { 1 } else { 6 },
            );
            scene.label(pos(x, y), shorten(&node.label, r - l - 8.), "center", true);
        } else {
            rect(scene, node.bounds, 0);
            if vertical {
                let y = if node.layer == 0 { b + 12. } else { t - 12. };
                scene.label(
                    pos(x, y),
                    shorten(&node.label, (r - l).max(36.)),
                    "center",
                    true,
                );
            } else {
                let end = node.layer + 1 == ranks.len();
                scene.label(
                    pos(if end { l - 6. } else { r + 6. }, y),
                    shorten(&node.label, step - 22.),
                    if end { "right" } else { "left" },
                    true,
                );
            }
        }
    }
    Ok(())
}

fn draw_edge(scene: &mut Scene, e: &Edge, c: [[f32; 2]; 4], flow: bool, vertical: bool) {
    let color = if e.feedback {
        3
    } else if flow {
        0
    } else {
        [1, 2, 1, 5][e.target % 4]
    };
    let mut previous = pos(c[0][0], c[0][1]);
    let mut middle = previous;
    let offset = |p: [f32; 3], sign: f32| {
        let amount = e.thickness * 0.5 * sign;
        if vertical {
            pos(p[0] + amount, p[1])
        } else {
            pos(p[0], p[1] + amount)
        }
    };
    for step in 1..=32 {
        let t = step as f32 / 32.;
        let s = 1. - t;
        let coord = |i: usize| {
            s * s * s * c[0][i]
                + 3. * s * s * t * c[1][i]
                + 3. * s * t * t * c[2][i]
                + t * t * t * c[3][i]
        };
        let p = pos(coord(0), coord(1));
        if step == 16 {
            middle = p;
        }
        if flow {
            stroke(scene, previous, p, e.thickness, color);
            if step == 32 {
                let dx = p[0] - previous[0];
                let dy = p[1] - previous[1];
                let k = 9. / dx.hypot(dy).max(0.01);
                let wing = |sign: f32| {
                    pos(
                        p[0] - k * (dx + dy * sign * 0.56),
                        p[1] - k * (dy - dx * sign * 0.56),
                    )
                };
                scene.triangle(wing(-1.), p, wing(1.), color);
            }
        } else {
            scene.triangle(
                offset(previous, 1.),
                offset(previous, -1.),
                offset(p, 1.),
                color,
            );
            scene.triangle(offset(p, 1.), offset(p, -1.), offset(previous, -1.), color);
        }
        previous = p;
    }
    scene.hit(middle, 0, e.slot, e.value());
}
