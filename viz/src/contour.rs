//! Checked CPU marching squares on local Cartesian sample centres.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use viz_lang_compiler::{CHECKER, Diagnostic, VizResult, hash};

mod generated {
    include!(concat!(env!("OUT_DIR"), "/contour_field.rs"));
}

const FORMAT: &str = "viz-contours@1";
const IMPLEMENTATION: &str = env!("VIZ_CONTOUR_IMPLEMENTATION");
const SAMPLE_LIMIT: f32 = 1e18;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContourSpec {
    pub dimensions: [u32; 2],
    pub origin: [f64; 2],
    pub spacing: [f64; 2],
    pub spatial_units: String,
    pub value_units: String,
    pub level: f64,
}

#[derive(Default, Serialize)]
struct Stats {
    samples: usize,
    cells: usize,
    scanned_cells: usize,
    range: [f32; 2],
    ambiguous_cells: usize,
    saddle_ties: usize,
    zero_length_segments: usize,
    duplicate_segments: usize,
    segments: usize,
}

fn invalid(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_CONTOUR", message)
}

impl ContourSpec {
    fn centres(&self) -> VizResult<[Vec<f64>; 2]> {
        if !self.dimensions.iter().all(|n| (2..=128).contains(n))
            || !self.origin.iter().all(|at| at.abs() <= 1e12)
            || !self.spacing.iter().all(|step| (1e-9..=1e9).contains(step))
        {
            return Err(invalid(
                "expected dimensions 2 through 128, spacings from 1e-9 through 1e9 and finite origins within ±1e12",
            ));
        }
        if !matches!(self.spatial_units.as_str(), "mm" | "cm" | "m" | "km") {
            return Err(invalid("spatial_units must be mm, cm, m or km"));
        }
        if !self.level.is_finite() {
            return Err(invalid("the contour level must be finite"));
        }
        let centres = std::array::from_fn(|axis| {
            (0..self.dimensions[axis])
                .map(|index| self.origin[axis] + f64::from(index) * self.spacing[axis])
                .collect::<Vec<_>>()
        });
        for (axis, coordinates) in centres.iter().enumerate() {
            if coordinates.windows(2).any(|pair| pair[0] >= pair[1]) {
                return Err(invalid(format!(
                    "adjacent sample centres coincide on axis {axis}; increase spacing or choose a local origin"
                )));
            }
        }
        Ok(centres)
    }

    fn checked_units(&self) -> VizResult<&str> {
        // The volume profile uses ECMAScript trim and counts UTF-16 units.
        let units = self.value_units.trim_matches(|c| {
            matches!(c,
                '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}'
                    | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}'
                    | '\u{205f}' | '\u{3000}' | '\u{feff}'
            )
        });
        if units.is_empty() || self.value_units.encode_utf16().count() > 32 {
            return Err(invalid(
                "provide a nonempty value units label of at most 32 UTF-16 units",
            ));
        }
        Ok(units)
    }
}

type Point = [f64; 2];

trait IsolineMath {
    const IMPLEMENTATION: &'static str;
    const PLACEMENT: &'static str;
    const FRACTION_ID: &'static str;
    const DETERMINANT_ID: &'static str;

    fn fraction(a: f64, b: f64, level: f64) -> f64;
    fn determinant(a: f64, b: f64, c: f64, d: f64, level: f64) -> f64;
}

struct Checked;

impl IsolineMath for Checked {
    const IMPLEMENTATION: &'static str = IMPLEMENTATION;
    const PLACEMENT: &'static str = "checked generated CPU";
    const FRACTION_ID: &'static str = generated::ISOLINE_FRACTION_ID;
    const DETERMINANT_ID: &'static str = generated::ISOLINE_DETERMINANT_ID;

    fn fraction(a: f64, b: f64, level: f64) -> f64 {
        generated::isoline_fraction(a, b, level)
    }

    fn determinant(a: f64, b: f64, c: f64, d: f64, level: f64) -> f64 {
        generated::isoline_determinant(a, b, c, d, level)
    }
}

fn edge_point<H: IsolineMath>(
    axis: usize,
    start: Point,
    end: f64,
    a: f64,
    b: f64,
    level: f64,
) -> Point {
    let fraction = H::fraction(a, b, level);
    let mut result = start;
    result[axis] = match fraction {
        0.0 => start[axis],
        1.0 => end,
        _ => (start[axis] + fraction * (end - start[axis])).clamp(start[axis], end),
    };
    result
}

/// Extract independent isoline segments from a checked X-fastest grid.
/// Samples advance along +X, then +Y. No device state is accessed.
pub fn contours(spec: &ContourSpec, values: &[f32]) -> VizResult<Value> {
    contours_with::<Checked>(spec, values)
}

fn contours_with<H: IsolineMath>(spec: &ContourSpec, values: &[f32]) -> VizResult<Value> {
    let mut segments = Vec::new();
    let mut receipt = extract::<H>(spec, values, &mut segments)?;
    receipt["segments"] = json!(segments);
    Ok(receipt)
}

/// Write the same rows in the same order without a JSON number per coordinate.
/// The host copies these rows synchronously before another request.
#[cfg(target_arch = "wasm32")]
pub(crate) fn packed_contours(
    spec: &ContourSpec,
    values: &[f32],
    segments: &mut Vec<[f64; 4]>,
) -> VizResult<Value> {
    extract::<Checked>(spec, values, segments)
}

fn extract<H: IsolineMath>(
    spec: &ContourSpec,
    values: &[f32],
    segments: &mut Vec<[f64; 4]>,
) -> VizResult<Value> {
    segments.clear();
    let [xs, ys] = spec.centres()?;
    let units = spec.checked_units()?;
    let [nx, ny] = spec.dimensions.map(|n| n as usize);
    if values.len() != nx * ny {
        return Err(
            invalid("sample count does not match the contour dimensions")
                .details(json!({"expected":nx*ny,"actual":values.len()})),
        );
    }
    let mut digest = Sha256::new();
    let mut range = [f32::INFINITY, f32::NEG_INFINITY];
    for (index, &sample) in values.iter().enumerate() {
        if !sample.is_finite() || sample.abs() > SAMPLE_LIMIT {
            return Err(invalid("expected a finite Float32 sample within ±1e18")
                .details(json!({"sample":index})));
        }
        digest.update(sample.to_le_bytes());
        range[0] = range[0].min(sample);
        range[1] = range[1].max(sample);
    }
    let sample_sha256 = format!("{:x}", digest.finalize());
    let mut stats = Stats {
        samples: values.len(),
        cells: (nx - 1) * (ny - 1),
        range,
        ..Stats::default()
    };
    let level = spec.level;
    if f64::from(range[0]) < level && level <= f64::from(range[1]) {
        // A segment lies inside its closed cell. Two different cells can
        // share a nonzero segment only on a common edge. In scan order its
        // earlier owner must be directly above or to the left. Keep at most
        // two candidate rows per neighbour, even on a plateau or exact ridge.
        let mut previous = vec![0..0; nx - 1];
        #[cfg(all(test, debug_assertions))]
        let mut oracle = std::collections::BTreeSet::new();
        stats.scanned_cells = stats.cells;
        for (y, heights) in ys.windows(2).enumerate() {
            let [y0, y1] = [heights[0], heights[1]];
            let mut left_start = segments.len();
            for (x, widths) in xs.windows(2).enumerate() {
                let start = segments.len();
                let left = left_start..start;
                left_start = start;
                let above = std::mem::replace(&mut previous[x], start..start);
                let [x0, x1] = [widths[0], widths[1]];
                let i = y * nx + x;
                let [a, b, c, d] =
                    [values[i], values[i + 1], values[i + nx + 1], values[i + nx]].map(f64::from);
                let [ha, hb, hc, hd] = [a, b, c, d].map(|sample| sample >= level);
                if ha == hb && ha == hc && ha == hd {
                    continue;
                }
                let mut emit = |[a, b]: [Point; 2]| {
                    if a == b {
                        stats.zero_length_segments += 1;
                        return;
                    }
                    let forward = [a[0], a[1], b[0], b[1]];
                    let reverse = [b[0], b[1], a[0], a[1]];
                    let seen =
                        |rows: &[[f64; 4]]| rows.iter().any(|v| *v == forward || *v == reverse);
                    // Include this cell's own first segment, since f64
                    // interpolation can round two crossings to one corner.
                    let duplicate = seen(&segments[start..])
                        || (a[0] == x0 && b[0] == x0 && seen(&segments[left.clone()]))
                        || (a[1] == y0 && b[1] == y0 && seen(&segments[above.clone()]));
                    #[cfg(all(test, debug_assertions))]
                    {
                        let mut key = [a, b]
                            .map(|point| point.map(|v| if v == 0.0 { 0 } else { v.to_bits() }));
                        key.sort_unstable();
                        assert_eq!(duplicate, !oracle.insert(key));
                    }
                    if duplicate {
                        stats.duplicate_segments += 1;
                    } else {
                        segments.push(forward);
                    }
                };
                // Traverse the cell counterclockwise but evaluate every
                // crossing in the global increasing-coordinate direction.
                let edges = [
                    (ha != hb).then(|| edge_point::<H>(0, [x0, y0], x1, a, b, level)),
                    (hb != hc).then(|| edge_point::<H>(1, [x1, y0], y1, b, c, level)),
                    (hc != hd).then(|| edge_point::<H>(0, [x0, y1], x1, d, c, level)),
                    (hd != ha).then(|| edge_point::<H>(1, [x0, y0], y1, a, d, level)),
                ];
                if let [Some(bottom), Some(right), Some(top), Some(left)] = edges {
                    stats.ambiguous_cells += 1;
                    let q = H::determinant(a, b, c, d, level);
                    if q == 0.0 {
                        stats.saddle_ties += 1;
                    }
                    let pairs = if q >= 0.0 {
                        [[bottom, right], [top, left]]
                    } else {
                        [[left, bottom], [right, top]]
                    };
                    for pair in pairs {
                        emit(pair);
                    }
                } else {
                    // A nonuniform square has either two or four crossings.
                    let mut crossing = edges.into_iter().flatten();
                    if let (Some(a), Some(b)) = (crossing.next(), crossing.next()) {
                        emit([a, b]);
                    }
                }
                previous[x].end = segments.len();
            }
        }
    }
    stats.segments = segments.len();
    let helpers = [
        ("std::geometry::isoline_fraction", H::FRACTION_ID),
        ("std::geometry::isoline_determinant", H::DETERMINANT_ID),
    ];
    let identity = hash(&(
        FORMAT,
        CHECKER.as_str(),
        H::IMPLEMENTATION,
        spec,
        units,
        &sample_sha256,
        &helpers,
    ));
    Ok(json!({
        "format":FORMAT,"identity":identity,"checker":CHECKER.as_str(),"implementation":H::IMPLEMENTATION,
        "level":level,"dimensions":spec.dimensions,"origin":spec.origin,"spacing":spec.spacing,
        "spatial_units":spec.spatial_units,"value_units":units,"sample_sha256":sample_sha256,
        "sample_frame":"local-cartesian","sample_order":"x-fastest",
        "helpers":helpers.map(|(name,definition_id)|json!({"name":name,"definition_id":definition_id})),
        "stats":stats,"input_bytes":values.len()*4,
        "placement":H::PLACEMENT,"automatic_readback_bytes":0
    }))
}

#[cfg(test)]
mod paired;
