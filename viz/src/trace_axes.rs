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
    if !rough.is_finite() || rough <= 0. {
        return vec![lo, hi];
    }
    let mag = 10f64.powf(rough.log10().floor());
    let step = crate::plane::cartesian_tick_step(rough, mag, false);
    if step <= 0. {
        return vec![lo, hi];
    }
    let start = (lo / step).ceil();
    let end = (hi / step).floor();
    if !start.is_finite() || !end.is_finite() || !(0.0..=20.0).contains(&(end - start)) {
        return vec![lo, hi];
    }
    let mut values = (0..=(end - start) as usize)
        .map(|i| (start + i as f64) * step)
        .filter(|v| *v >= lo && *v <= hi)
        .collect::<Vec<_>>();
    values.dedup();
    if values.len() < 2 {
        vec![lo, hi]
    } else {
        values
    }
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
    if [xr, yr]
        .iter()
        .any(|[lo, hi]| !lo.is_finite() || !hi.is_finite() || lo >= hi)
    {
        return scene;
    }
    for v in ticks(xr) {
        let x = left + crate::plane::axis_fraction(v, xr[0], xr[1]) as f32 * (right - left);
        scene.line([x, top, 0.], [x, bottom, 0.], GRID);
        scene.label([x, bottom + 17., 0.], label(v), "center", false);
    }
    for v in ticks(yr) {
        let y = bottom - crate::plane::axis_fraction(v, yr[0], yr[1]) as f32 * (bottom - top);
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
            facets: Vec::new(),
            uncertainty: None,
            interaction: None,
            selection_keys: None,
            frame_times: None,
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
    fn extreme_and_adjacent_domains_produce_finite_coordinates() {
        for extent in [
            [-f64::MAX, f64::MAX],
            [0., f64::from_bits(1)],
            [f64::MAX.next_down(), f64::MAX],
            [1., 1.0_f64.next_up()],
        ] {
            let scene = axes(&chart(), 400., 260., [extent, extent, [0., 0.]]);
            assert!(!scene.lines.is_empty());
            assert!(scene.lines.iter().all(|x| x.is_finite()));
            assert!(ticks(extent).windows(2).all(|pair| pair[0] < pair[1]));
        }
    }

    #[test]
    fn empty_domain_does_not_panic() {
        let s = axes(&chart(), 320., 260., [[0., 0.], [0., 0.], [0., 0.]]);
        assert_eq!(s.ranges[0], [0., 0.]);
    }
}
