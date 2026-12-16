//! Pixel aligned axes for GPU resident trace charts.
use crate::{Chart, Scene};

const GRID: u8 = 5;
const MUTED: u8 = 7;
const LEFT: f32 = 72.0;
const RIGHT: f32 = 18.0;
const TOP: f32 = 34.0;
const BOTTOM: f32 = 57.0;

fn ticks([lo, hi]: [f64; 2]) -> Vec<f64> {
    if !lo.is_finite() || !hi.is_finite() || lo >= hi {
        return vec![lo, hi];
    }
    let rough = (hi - lo) / 5.0;
    let mag = 10f64.powf(rough.log10().floor());
    let step = [1., 2., 2.5, 5., 10.]
        .into_iter()
        .map(|m| m * mag)
        .find(|s| *s >= rough)
        .unwrap_or(rough);
    let start = (lo / step).ceil();
    let end = (hi / step).floor();
    if end - start > 20. {
        return vec![lo, hi];
    }
    if start > end {
        return vec![lo, hi];
    }
    (0..=(end - start) as usize)
        .map(|i| (start + i as f64) * step)
        .collect()
}

fn label(v: f64) -> String {
    if v == 0. {
        return "0".into();
    }
    if v.abs() >= 1e6 || v.abs() < 0.001 {
        format!("{v:.2e}")
    } else {
        let s = format!("{v:.4}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// Build only the axes, grid and labels for a trace chart. The plot rectangle
/// exactly matches the pixel rectangle used by `compiler/src/trace.wgsl`.
pub fn axes(chart: &Chart, width: f32, height: f32, ranges: [[f64; 2]; 3]) -> Scene {
    let mut scene = Scene {
        ranges,
        spatial: false,
        ..Scene::default()
    };
    let (left, right, top, bottom) = (LEFT, width - RIGHT, TOP, height - BOTTOM);
    let xr = ranges[0];
    let yr = ranges[1];
    let xden = xr[1] - xr[0];
    let yden = yr[1] - yr[0];
    if xden <= 0. || yden <= 0. {
        return scene;
    }
    for v in ticks(xr) {
        let x = left + ((v - xr[0]) / xden) as f32 * (right - left);
        scene.line([x, top, 0.], [x, bottom, 0.], GRID);
        scene.label([x, bottom + 17., 0.], label(v), "center", false);
    }
    for v in ticks(yr) {
        let y = bottom - ((v - yr[0]) / yden) as f32 * (bottom - top);
        scene.line([left, y, 0.], [right, y, 0.], GRID);
        scene.label([left - 8., y, 0.], label(v), "right", false);
    }
    scene.line([left, bottom, 0.], [right, bottom, 0.], MUTED);
    scene.line([left, top, 0.], [left, bottom, 0.], MUTED);
    if !chart.axes[0].is_empty() {
        scene.label(
            [(left + right) * 0.5, height - 10., 0.],
            chart.axes[0].clone(),
            "center",
            true,
        );
    }
    if !chart.axes[1].is_empty() {
        scene.label([left, 12., 0.], chart.axes[1].clone(), "left", true);
    }
    scene
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, Series};

    fn chart() -> Chart {
        Chart {
            kind: Kind::Line,
            title: String::new(),
            axes: ["time".into(), "value".into(), String::new()],
            series: vec![Series {
                name: String::new(),
                points: vec![],
                color: 0,
            }],
            categories: vec![],
            bins: 12,
        }
    }

    #[test]
    fn axes_follow_trace_plot_bounds() {
        let s = axes(&chart(), 640., 480., [[0., 10.], [0., 20.], [0., 1.]]);
        assert_eq!(s.ranges, [[0., 10.], [0., 20.], [0., 1.]]);
        assert!(!s.lines.is_empty());
        assert!(s.labels.iter().any(|l| l.text == "time"));
        assert!(s.labels.iter().any(|l| l.text == "value"));
        assert_eq!(s.lines[0], 72.);
    }

    #[test]
    fn empty_domain_does_not_panic() {
        let s = axes(&chart(), 320., 260., [[0., 0.], [0., 0.], [0., 0.]]);
        assert_eq!(s.ranges[0], [0., 0.]);
    }
}
