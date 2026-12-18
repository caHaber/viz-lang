//! Compare observed time support from two independently sampled checked charts.
//! A timeline's wall-clock playback period has no bearing on measurement time.
use crate::{Chart, MAX_POINTS, bind_checked, session::ProgramEntry};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use viz_lang_compiler::{Body, Diagnostic, Program, VizResult, minmax_sample_indices, verify};

/// Limit shared by the standalone file command and the WebAssembly request.
pub const MAX_REQUEST_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TimeAlignmentSide {
    pub chart: String,
    pub rows: Vec<Value>,
    /// Caller-declared frame and origin identity. Equality expresses a
    /// shared clock convention; this library cannot verify synchronization.
    pub clock: String,
    /// Display-only slot cap. Sampling keeps run endpoints, extrema and gaps.
    pub budget: usize,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct TimeAlignmentRequest {
    pub left: TimeAlignmentSide,
    pub right: TimeAlignmentSide,
    /// Inclusive bounds in the original units, inside both source schedules.
    /// Omitting this uses the entire common scheduled window.
    pub interval: Option<[f64; 2]>,
}

#[derive(Debug, Serialize)]
pub struct TimeAlignment {
    pub format: &'static str,
    pub clock: String,
    pub column: String,
    pub unit: String,
    pub interval: Option<[f64; 2]>,
    pub shared_elapsed_duration: f64,
    pub shared_observed_duration: f64,
    /// Maximal positive-length intervals where both schedules have support.
    /// Clipped endpoints represent coverage, never synthesized observations.
    pub shared_runs: Vec<[f64; 2]>,
    pub left: TimeCoverage,
    pub right: TimeCoverage,
}

#[derive(Debug, Serialize)]
pub struct TimeCoverage {
    pub chart: String,
    pub definition_id: String,
    pub extent: [f64; 2],
    /// Exact checked unit of the projected y values on this side.
    pub value_unit: String,
    pub period_ms: u32,
    /// First and last original slots inside the reported interval.
    pub endpoints: Option<[usize; 2]>,
    pub observed_samples: usize,
    pub gap_slots: usize,
    /// Sum of adjacent observed support inside the reported interval.
    pub observed_duration: f64,
    /// Original adjacent observed ordinals whose support is strictly clipped
    /// by either boundary. Up to two distinct pairs, in ordinal order.
    /// This can be nonempty when no sample falls inside the interval.
    pub supporting_edges: Vec<[usize; 2]>,
    pub display_budget: usize,
    pub display: Vec<TimeDisplaySlot>,
}

#[derive(Debug, Serialize)]
pub struct TimeDisplaySlot {
    pub ordinal: usize,
    pub time: f64,
    pub value: Option<f64>,
}

fn invalid(message: &str) -> Diagnostic {
    Diagnostic::new("E_TIME_ALIGNMENT", message)
}

struct Source<'a> {
    input: &'a TimeAlignmentSide,
    definition_id: &'a str,
    column: &'a str,
    unit: &'a str,
    value_unit: &'a str,
    model: Chart,
    period_ms: u32,
}

struct SupportEdge {
    interval: [f64; 2],
    ordinals: [usize; 2],
    clipped: bool,
}

impl<'a> Source<'a> {
    fn open(
        program: &'a Program,
        report: &'a viz_lang_compiler::Report,
        input: &'a TimeAlignmentSide,
    ) -> VizResult<Self> {
        if !(1..=MAX_POINTS).contains(&input.budget) {
            return Err(invalid("display budget must be 1 through 50,000 slots").at(&input.chart));
        }
        let def = program
            .get(&input.chart)
            .ok_or_else(|| invalid("unknown timeline chart").at(&input.chart))?;
        let Body::Chart(plot) = &def.body else {
            return Err(invalid("expected a checked timeline chart").at(&input.chart));
        };
        let timeline = plot
            .interaction
            .as_ref()
            .and_then(|spec| spec.timeline.as_ref())
            .ok_or_else(|| invalid("declare a checked timeline column").at(&input.chart))?;
        let units = plot
            .units
            .as_ref()
            .ok_or_else(|| invalid("declare explicit x time and y value units").at(&input.chart))?;
        let unit = units[0].as_str();
        if !matches!(
            unit,
            "ns" | "us" | "µs" | "μs" | "ms" | "s" | "min" | "h" | "d"
        ) {
            return Err(invalid("declare a supported x time unit").at(&input.chart));
        }
        let model = bind_checked(program, &input.chart, &input.rows, vec![])?;
        let summary = model.timeline_summary()?.ok_or_else(|| {
            invalid("expected one materialized timeline with original slots").at(&input.chart)
        })?;
        Ok(Self {
            input,
            definition_id: &report.facts[&input.chart].id,
            column: &timeline.column,
            unit,
            value_unit: &units[1],
            model,
            period_ms: summary.period_ms,
        })
    }

    fn times(&self) -> &[f64] {
        self.model.frame_times.as_deref().expect("checked timeline")
    }

    fn points(&self) -> &[Option<[f64; 3]>] {
        &self.model.series[0].points
    }

    fn extent(&self) -> [f64; 2] {
        let times = self.times();
        [times[0], times[times.len() - 1]]
    }

    fn edges(&self, interval: [f64; 2]) -> impl Iterator<Item = SupportEdge> {
        self.times()
            .windows(2)
            .zip(self.points().windows(2))
            .enumerate()
            .filter_map(move |(index, (times, points))| {
                if points[0].is_none() || points[1].is_none() {
                    return None;
                }
                let low = later(times[0], interval[0]);
                let high = earlier(times[1], interval[1]);
                (low < high).then_some(SupportEdge {
                    interval: [low, high],
                    ordinals: [index, index + 1],
                    clipped: low > times[0] || high < times[1],
                })
            })
    }

    fn coverage(&self, interval: Option<[f64; 2]>) -> VizResult<TimeCoverage> {
        let times = self.times();
        let (start, end) = interval.map_or((0, 0), |[low, high]| {
            (
                times.partition_point(|&time| time < low),
                times.partition_point(|&time| time <= high),
            )
        });
        let slots = &self.points()[start..end];
        let observed_samples = slots.iter().flatten().count();
        let display = minmax_sample_indices(slots, self.input.budget)
            .map_err(|error| error.at(&self.input.chart))?
            .into_iter()
            .map(|index| {
                let ordinal = start + index;
                TimeDisplaySlot {
                    ordinal,
                    time: times[ordinal],
                    value: slots[index].map(|point| point[1]),
                }
            })
            .collect();
        let mut supporting_edges = Vec::new();
        let observed_duration = interval.map_or(0.0, |interval| {
            let edges = self.edges(interval).map(|edge| {
                if edge.clipped {
                    supporting_edges.push(edge.ordinals);
                }
                edge.interval
            });
            duration(edges, elapsed(interval))
        });
        Ok(TimeCoverage {
            chart: self.input.chart.clone(),
            definition_id: self.definition_id.into(),
            extent: self.extent(),
            value_unit: self.value_unit.into(),
            period_ms: self.period_ms,
            endpoints: end
                .checked_sub(1)
                .filter(|&last| start <= last)
                .map(|last| [start, last]),
            observed_samples,
            gap_slots: slots.len() - observed_samples,
            observed_duration,
            supporting_edges,
            display_budget: self.input.budget,
            display,
        })
    }
}

fn shared_edges<'a>(
    left: &'a Source<'_>,
    right: &'a Source<'_>,
    interval: [f64; 2],
) -> impl Iterator<Item = [f64; 2]> + 'a {
    let mut left = left.edges(interval).map(|edge| edge.interval).peekable();
    let mut right = right.edges(interval).map(|edge| edge.interval).peekable();
    std::iter::from_fn(move || {
        while let (Some(&[a, b]), Some(&[c, d])) = (left.peek(), right.peek()) {
            if b <= d {
                left.next();
            }
            if d <= b {
                right.next();
            }
            let low = later(a, c);
            let high = earlier(b, d);
            if low < high {
                return Some([low, high]);
            }
        }
        None
    })
}

fn elapsed([low, high]: [f64; 2]) -> f64 {
    if low == high { 0.0 } else { high - low }
}

// `f64::max` and `f64::min` may return either zero when -0.0 and +0.0 tie, and
// targets differ. Timestamps are finite, so ordering by `total_cmp` (-0.0 < +0.0)
// keeps every reported boundary identical on native and Wasm builds.
fn later(a: f64, b: f64) -> f64 {
    if a.total_cmp(&b).is_ge() { a } else { b }
}

fn earlier(a: f64, b: f64) -> f64 {
    if a.total_cmp(&b).is_le() { a } else { b }
}

fn duration(edges: impl Iterator<Item = [f64; 2]>, span: f64) -> f64 {
    // Kahan summation retains small observed intervals alongside larger ones.
    // These disjoint positive lengths are mathematically bounded by span.
    // Saturate any rounding overflow/overshoot at that finite bound.
    let (mut sum, mut error) = (0.0, 0.0);
    for [low, high] in edges {
        let adjusted = (high - low) - error;
        let next = sum + adjusted;
        if next.is_finite() {
            error = (next - sum) - adjusted;
            sum = next;
        } else {
            // Keep consuming the iterator, including edge evidence.
            sum = span;
            error = 0.0;
        }
    }
    sum.min(span)
}

/// Align original timestamps in a shared declared clock. Only adjacent pairs
/// of observed slots provide continuous support. Gaps break support regardless
/// of both display budgets.
/// Exact observations are counted only at original timestamps in the window.
pub fn align(program: &Program, request: &TimeAlignmentRequest) -> VizResult<TimeAlignment> {
    let report = verify(program)?;
    align_resolved(program, &report, request)
}

/// Align against an immutable checked session entry without rechecking source.
pub fn align_checked(
    entry: &ProgramEntry,
    request: &TimeAlignmentRequest,
) -> VizResult<TimeAlignment> {
    align_resolved(&entry.program, &entry.report, request)
}

fn align_resolved(
    program: &Program,
    report: &viz_lang_compiler::Report,
    request: &TimeAlignmentRequest,
) -> VizResult<TimeAlignment> {
    let clock = &request.left.clock;
    if clock.is_empty()
        || clock.len() > 128
        || clock.trim() != clock
        || clock.chars().any(char::is_control)
        || clock != &request.right.clock
    {
        return Err(invalid(
            "both timelines require the same explicit clock including origin",
        ));
    }
    let left = Source::open(program, report, &request.left)?;
    let right = Source::open(program, report, &request.right)?;
    if left.column != right.column || left.unit != right.unit {
        return Err(invalid(
            "timeline time columns and unit tokens must agree exactly",
        ));
    }
    let [a, b] = left.extent();
    let [c, d] = right.extent();
    let common = [later(a, c), earlier(b, d)];
    let interval = if let Some([low, high]) = request.interval {
        if !low.is_finite()
            || !high.is_finite()
            || low > high
            || low < common[0]
            || high > common[1]
        {
            return Err(invalid(
                "interval must be finite, ordered and inside both source schedules",
            ));
        }
        Some([low, high])
    } else {
        (common[0] <= common[1]).then_some(common)
    };
    let shared_elapsed_duration = interval.map_or(0.0, elapsed);
    // The common interval is contained in both already validated finite spans.
    let mut shared_runs: Vec<[f64; 2]> = Vec::new();
    if let Some(interval) = interval {
        for [low, high] in shared_edges(&left, &right, interval) {
            // A sample on either side can split a continuous run. Join only
            // on exact contact, so even the smallest representable gap stays.
            match shared_runs.last_mut() {
                Some(run) if run[1] == low => run[1] = high,
                _ => shared_runs.push([low, high]),
            }
        }
    }
    let shared_observed_duration = duration(shared_runs.iter().copied(), shared_elapsed_duration);
    let left_coverage = left.coverage(interval)?;
    let right_coverage = right.coverage(interval)?;
    // The joint mask can partition the same support differently for the
    // two sides. Bound the rounded joint total by both rounded side totals.
    let shared_observed_duration = shared_observed_duration
        .min(left_coverage.observed_duration)
        .min(right_coverage.observed_duration);
    Ok(TimeAlignment {
        format: "viz-time-alignment@1",
        clock: clock.clone(),
        column: left.column.into(),
        unit: left.unit.into(),
        interval,
        shared_elapsed_duration,
        shared_observed_duration,
        shared_runs,
        left: left_coverage,
        right: right_coverage,
    })
}
