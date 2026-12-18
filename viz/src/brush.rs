//! A checked x-region brush and portable proposals in original data coordinates.
use crate::Chart;
use serde::{Deserialize, Serialize};
use viz_lang_compiler::{Diagnostic, GuideAxis, VizResult, brush_inward_gap, validate_brush_range};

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
    /// Existing sibling x regions. The checked chart requires distinct
    /// guide positions, so a proposal cannot duplicate one of these pairs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_ranges: Vec<[f64; 2]>,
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
        other_ranges: interaction
            .guides
            .iter()
            .enumerate()
            .filter_map(|(index, guide)| {
                (index != guide_index && guide.axis == GuideAxis::X)
                    .then_some([guide.start.get(), guide.end?.get()])
            })
            .collect(),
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
    excluded: [Option<f64>; 3],
}

impl Ticks {
    fn new(
        anchor: f64,
        step: f64,
        [low, high]: [f64; 2],
        endpoint: BrushEndpoint,
        excluded: [Option<f64>; 3],
    ) -> Option<Self> {
        if low > high {
            return None;
        }
        let mut ticks = Self {
            anchor,
            step,
            first: -MAX_OFFSET,
            last: MAX_OFFSET,
            excluded,
        };
        let too_fine =
            |value| brush_inward_gap(value, matches!(endpoint, BrushEndpoint::Start)) > step;
        // Inward spacings increase monotonically away from zero on each
        // side separately. Find the domain/precision window before skipping
        // the at most three individual positions occupied by sibling guides.
        let first = ticks.partition(|value| value < low || value < 0.0 && too_fine(value));
        let last = ticks.partition(|value| value <= high && !(value >= 0.0 && too_fine(value))) - 1;
        if first > last {
            return None;
        }
        ticks.first = first;
        ticks.last = last;
        ticks.first = ticks.allowed(first, true)?;
        ticks.last = ticks.allowed(last, false)?;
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

    fn allowed(self, mut index: i64, ascending: bool) -> Option<i64> {
        while (self.first..=self.last).contains(&index) {
            let value = self.at(index);
            if !self.excluded.contains(&Some(value)) {
                return Some(index);
            }
            // Two indices can round to the same f64. Skip the whole
            // plateau, so each iteration eliminates a different exclusion.
            index = if ascending {
                self.partition(|tick| tick <= value)
            } else {
                self.partition(|tick| tick < value) - 1
            };
        }
        None
    }

    /// Move from the current endpoint by whole ticks in the direction of
    /// `steps`. A target occupied by a sibling guide moves on in that same
    /// direction, so the endpoint passes the sibling instead of snapping back.
    /// `None` means no admissible tick lies beyond the endpoint in that
    /// direction, for example when moving a clipped endpoint further outward.
    fn step(self, value: f64, steps: i64) -> Option<f64> {
        let ascending = steps > 0;
        // The first tick strictly beyond the endpoint. It differs from the
        // anchor's neighbour when the endpoint lies outside the plot domain or
        // when adjacent indices round to the same coordinate.
        let next = if ascending {
            self.partition(|tick| tick <= value)
        } else {
            self.partition(|tick| tick < value) - 1
        };
        if !(self.first..=self.last).contains(&next) {
            return None;
        }
        let target = if ascending {
            next.max(steps)
        } else {
            next.min(steps)
        };
        self.allowed(target.clamp(self.first, self.last), ascending)
            .map(|index| self.at(index))
    }

    fn nearest(self, value: f64) -> f64 {
        let above = self.partition(|tick| tick < value);
        let left = self.allowed(above - 1, false).map(|i| self.at(i));
        let right = self.allowed(above, true).map(|i| self.at(i));
        match (left, right) {
            (Some(l), Some(r)) if value - l <= r - value => l,
            (_, Some(r)) => r,
            (Some(l), None) => l,
            (None, None) => unreachable!("admitted brush lattice has a reachable endpoint"),
        }
    }
}

impl BrushPlacement {
    fn ticks(&self) -> VizResult<[Option<Ticks>; 2]> {
        let [lo, hi] = self.domain;
        let [start, end] = self.range;
        let [left, top, right, bottom] = self.bounds;
        validate_brush_range(self.range, self.step)?;
        if !lo.is_finite()
            || !hi.is_finite()
            || lo >= hi
            || self.other_ranges.len() > 3
            || self.other_ranges.iter().enumerate().any(|(i, bounds)| {
                let [a, b] = *bounds;
                !a.is_finite()
                    || !b.is_finite()
                    || a >= b
                    || *bounds == self.range
                    || self.other_ranges[..i].contains(bounds)
            })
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
        let exclusions = |moving_start| {
            std::array::from_fn(|i| {
                let [a, b] = *self.other_ranges.get(i)?;
                if moving_start && b == end {
                    Some(a)
                } else if !moving_start && a == start {
                    Some(b)
                } else {
                    None
                }
            })
        };
        Ok([
            Ticks::new(
                start,
                self.step,
                [lo, hi.min(end.next_down())],
                BrushEndpoint::Start,
                exclusions(true),
            ),
            Ticks::new(
                end,
                self.step,
                [lo.max(start.next_up()), hi],
                BrushEndpoint::End,
                exclusions(false),
            ),
        ])
    }
}

impl BrushEndpoint {
    fn index(self) -> usize {
        match self {
            BrushEndpoint::Start => 0,
            BrushEndpoint::End => 1,
        }
    }
}

/// Rebuild the tick lattice and require the receipt's limits to match it bit
/// for bit, so a forged or stale receipt cannot widen the reachable range.
fn receipt_ticks(brush: &BrushPlacement) -> VizResult<[Option<Ticks>; 2]> {
    let ticks = brush.ticks()?;
    let derived = ticks.map(|ticks| ticks.map(Ticks::limits));
    let same_limits = derived.into_iter().zip(brush.limits).all(|(a, b)| {
        a.map(|range| range.map(f64::to_bits)) == b.map(|range| range.map(f64::to_bits))
    });
    if !same_limits {
        return Err(invalid("brush endpoint limits disagree with the receipt"));
    }
    Ok(ticks)
}

fn proposal(brush: &BrushPlacement, index: usize, value: f64) -> VizResult<BrushProposal> {
    let mut range = brush.range;
    range[index] = value;
    validate_brush_range(range, brush.step)?;
    Ok(BrushProposal {
        changed: range[index].to_bits() != brush.range[index].to_bits(),
        range,
    })
}

/// Snap a finite in-domain candidate to the nearest admissible data-space
/// tick. Equal binary64 distances choose the lower coordinate. An unchanged authored
/// zero keeps its original sign. Callers establish provenance by retaining
/// the receipt from their checked scene. This function validates its structure.
pub fn brush_endpoint(
    brush: &BrushPlacement,
    endpoint: BrushEndpoint,
    value: f64,
) -> VizResult<BrushProposal> {
    let ticks = receipt_ticks(brush)?;
    if !value.is_finite() || value < brush.domain[0] || value > brush.domain[1] {
        return Err(invalid(
            "brush candidate must be finite and inside the plot domain",
        ));
    }
    let index = endpoint.index();
    let tick = ticks[index].ok_or_else(|| invalid("no in-domain brush tick for this endpoint"))?;
    proposal(brush, index, tick.nearest(value))
}

/// Move an endpoint by a nonzero number of whole steps, as arrow and page
/// keys do. Unlike [`brush_endpoint`], a position held by a sibling guide is
/// passed in the direction of travel rather than resolved toward the lower
/// neighbour, which could be the endpoint itself. The move stops at the
/// endpoint's limits and leaves an endpoint with no tick beyond it unchanged.
pub fn brush_step(
    brush: &BrushPlacement,
    endpoint: BrushEndpoint,
    steps: i32,
) -> VizResult<BrushProposal> {
    let ticks = receipt_ticks(brush)?;
    if steps == 0 {
        return Err(invalid("a brush keyboard step must move at least one tick"));
    }
    let index = endpoint.index();
    let tick = ticks[index].ok_or_else(|| invalid("no in-domain brush tick for this endpoint"))?;
    let current = brush.range[index];
    proposal(
        brush,
        index,
        tick.step(current, steps.into()).unwrap_or(current),
    )
}
