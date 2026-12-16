//! A checked x-region brush and portable proposals in original data coordinates.
use crate::Chart;
use serde::{Deserialize, Serialize};
use viz_lang_compiler::{Diagnostic, GuideAxis, VizResult};

/// Geometry for an authored region. Bounds describe the full Cartesian plot
/// in CSS pixels. Range preserves original data endpoints, even when clipped.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BrushPlacement {
    pub label: String,
    pub step: f64,
    pub domain: [f64; 2],
    pub range: [f64; 2],
    pub bounds: [f32; 4],
    pub guide_index: usize,
    /// Reachable extrema for start and end, respectively. A clipped endpoint
    /// may have no legal tick while the opposite endpoint stays in place.
    pub limits: [Option<[f64; 2]>; 2],
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrushEndpoint {
    Start,
    End,
}

#[derive(Debug, Serialize)]
pub struct BrushProposal {
    pub range: [f64; 2],
    pub changed: bool,
}

fn invalid(message: &str) -> Diagnostic {
    Diagnostic::new("E_INTERACTION", message)
}

pub(crate) fn place(
    chart: &Chart,
    domain: [f64; 2],
    bounds: [f32; 4],
) -> VizResult<Option<BrushPlacement>> {
    let Some(interaction) = &chart.interaction else {
        return Ok(None);
    };
    let Some(brush) = &interaction.brush else {
        return Ok(None);
    };
    let (guide_index, guide) = interaction
        .guides
        .iter()
        .enumerate()
        .find(|(_, guide)| guide.label == brush.label)
        .ok_or_else(|| invalid("brush requires its named x region"))?;
    let end = guide
        .end
        .filter(|_| guide.axis == GuideAxis::X)
        .ok_or_else(|| invalid("brush requires its named x region"))?;
    let mut placement = BrushPlacement {
        label: brush.label.clone(),
        step: brush.step.get(),
        domain,
        range: [guide.start.get(), end.get()],
        bounds,
        guide_index,
        limits: [None; 2],
    };
    placement.limits = placement.ticks()?.map(|ticks| ticks.map(Ticks::limits));
    Ok(Some(placement))
}

// Each offset below this limit has an exact f64 representation. Binary
// search over integers avoids dividing a wide span by a tiny step and avoids
// losing a near endpoint to overflow or cancellation of a large displacement.
const MAX_OFFSET: i64 = (1 << 53) - 1;

#[derive(Clone, Copy)]
struct Ticks {
    anchor: f64,
    step: f64,
    first: i64,
    last: i64,
}

impl Ticks {
    fn new(anchor: f64, step: f64, low: f64, high: f64) -> Option<Self> {
        if low > high {
            return None;
        }
        let mut ticks = Self {
            anchor,
            step,
            first: -MAX_OFFSET,
            last: MAX_OFFSET,
        };
        let first = ticks.partition(|value| value < low);
        let last = ticks.partition(|value| value <= high) - 1;
        if first > last {
            return None;
        }
        ticks.first = first;
        ticks.last = last;
        Some(ticks)
    }

    fn at(self, index: i64) -> f64 {
        let value = self.step.mul_add(index as f64, self.anchor);
        if value == self.anchor {
            self.anchor
        } else {
            value
        }
    }

    fn partition(self, before: impl Fn(f64) -> bool) -> i64 {
        let (mut lo, mut hi) = (self.first, self.last + 1);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if before(self.at(mid)) {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo
    }

    fn limits(self) -> [f64; 2] {
        [self.at(self.first), self.at(self.last)]
    }

    fn nearest(self, value: f64) -> f64 {
        let above = self.partition(|tick| tick < value);
        if above == self.first {
            return self.at(self.first);
        }
        if above > self.last {
            return self.at(self.last);
        }
        let (left, right) = (self.at(above - 1), self.at(above));
        if value - left <= right - value {
            left
        } else {
            right
        }
    }
}

impl BrushPlacement {
    fn ticks(&self) -> VizResult<[Option<Ticks>; 2]> {
        let [lo, hi] = self.domain;
        let [start, end] = self.range;
        let [left, top, right, bottom] = self.bounds;
        if ![lo, hi, start, end, self.step]
            .into_iter()
            .all(f64::is_finite)
            || lo >= hi
            || start >= end
            || self.step <= 0.
            || self.step > end - start
            || start + self.step <= start
            || end - self.step >= end
            || ![left, top, right, bottom]
                .into_iter()
                .all(|edge| (0. ..=16384.).contains(&edge))
            || left >= right
            || top >= bottom
            || self.guide_index >= 4
            || !(1..=96).contains(&self.label.chars().take(97).count())
            || self.label.trim().is_empty()
            || self.label.chars().any(char::is_control)
        {
            return Err(invalid(
                "invalid brush region, step, domain or CSS plot bounds",
            ));
        }
        Ok([
            Ticks::new(start, self.step, lo, hi.min(end.next_down())),
            Ticks::new(end, self.step, lo.max(start.next_up()), hi),
        ])
    }
}

/// Snap a finite in-domain candidate to the nearest admissible data-space
/// tick. Exact ties choose the lower coordinate and an unchanged authored
/// zero keeps its original sign. Callers establish provenance by retaining
/// the receipt from their checked scene. This function validates its structure.
pub fn brush_endpoint(
    brush: &BrushPlacement,
    endpoint: BrushEndpoint,
    value: f64,
) -> VizResult<BrushProposal> {
    let ticks = brush.ticks()?;
    let derived = ticks.map(|ticks| ticks.map(Ticks::limits));
    let same_limits = derived.into_iter().zip(brush.limits).all(|(a, b)| {
        a.map(|range| range.map(f64::to_bits)) == b.map(|range| range.map(f64::to_bits))
    });
    if !same_limits {
        return Err(invalid("brush endpoint limits disagree with the receipt"));
    }
    if !value.is_finite() || value < brush.domain[0] || value > brush.domain[1] {
        return Err(invalid(
            "brush candidate must be finite and inside the plot domain",
        ));
    }
    let index = match endpoint {
        BrushEndpoint::Start => 0,
        BrushEndpoint::End => 1,
    };
    let tick = ticks[index].ok_or_else(|| invalid("no in-domain brush tick for this endpoint"))?;
    let mut range = brush.range;
    range[index] = tick.nearest(value);
    Ok(BrushProposal {
        changed: range[index].to_bits() != brush.range[index].to_bits(),
        range,
    })
}
