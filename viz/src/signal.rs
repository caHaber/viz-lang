//! Bounded Pearson lag study with checked curves and exact source indices.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::OnceLock;
use viz_lang_compiler::{CHECKER, Diagnostic, Program, VizResult, hash, parse, verify};

mod checked {
    include!(concat!(env!("OUT_DIR"), "/signal_reference.rs"));
}

pub const SIGNAL_SOURCE: &str = include_str!("../examples/signal/study.viz");
pub const SIGNAL_EXAMPLE: &str = include_str!("../examples/signal/delayed.json");
pub const SIGNAL_EXAMPLE_REQUEST: &str = include_str!("../examples/signal/request.json");
const INPUT: &str = "viz-lang:signal-input@1";
const FORMAT: &str = "viz-lang:signal-lag@1";
const CURVE: &str = "signal_lag_curve";
const TRACE: &str = "signal_aligned_trace";
const TIE: f64 = 1e-12;
const MAX_ROWS: usize = 4096;
const MAX_LAG: i32 = 128;

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SignalInput {
    pub format: String,
    pub title: String,
    pub provenance: String,
    pub step_ms: u32,
    pub unit: String,
    pub rows: Vec<[Option<f64>; 2]>,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SignalRequest {
    pub max_lag: i32,
    pub min_pairs: usize,
    pub lag: Option<i32>,
    pub pair: Option<usize>,
    pub expected_input: Option<String>,
    pub expected_identity: Option<String>,
}

#[derive(Serialize)]
struct Correlation {
    lag: i32,
    n: usize,
    r: Option<f64>,
    reason: Option<&'static str>,
}

fn invalid(message: &str) -> Diagnostic {
    Diagnostic::new("E_SIGNAL", message)
}

fn pin(expected: Option<&str>, actual: &str, subject: &str) -> VizResult<()> {
    if let Some(expected) = expected
        && expected != actual
    {
        return Err(
            Diagnostic::new("E_STALE", format!("the signal {subject} changed"))
                .details(json!({"expected":expected,"actual":actual})),
        );
    }
    Ok(())
}

fn pairs(
    rows: &[[Option<f64>; 2]],
    lag: i32,
) -> impl Iterator<Item = (usize, usize, f64, f64)> + '_ {
    rows.iter().enumerate().filter_map(move |(a, row)| {
        let b = a.checked_add_signed(lag as isize)?;
        Some((a, b, row[0]?, rows.get(b)?[1]?))
    })
}

fn sum(values: impl Iterator<Item = f64>) -> f64 {
    let mut total = 0.0;
    let mut correction = 0.0;
    for x in values {
        let y = x - correction;
        let next = total + y;
        correction = (next - total) - y;
        total = next;
    }
    total
}

fn correlate(rows: &[[Option<f64>; 2]], lag: i32, min_pairs: usize) -> Correlation {
    let n = pairs(rows, lag).count();
    if n < min_pairs {
        return Correlation {
            lag,
            n,
            r: None,
            reason: Some("insufficient_overlap"),
        };
    }
    let (_, _, reference, recorded) = pairs(rows, lag).next().unwrap();
    // Anchor first, then scale the differences. This preserves adjacent
    // representable values even when the observations have a large offset.
    let shifted = || pairs(rows, lag).map(|(_, _, a, b)| (a - reference, b - recorded));
    let (sa, sb) = shifted().fold((0.0_f64, 0.0_f64), |(sa, sb), (a, b)| {
        (sa.max(a.abs()), sb.max(b.abs()))
    });
    if sa == 0.0 || sb == 0.0 {
        return Correlation {
            lag,
            n,
            r: None,
            reason: Some("constant_channel"),
        };
    }
    let count = n as f64;
    let ma = sum(shifted().map(|(a, _)| a / sa)) / count;
    let mb = sum(shifted().map(|(_, b)| b / sb)) / count;
    let centered = || shifted().map(|(a, b)| (a / sa - ma, b / sb - mb));
    let aa = sum(centered().map(|(a, _)| a * a));
    let bb = sum(centered().map(|(_, b)| b * b));
    let ab = sum(centered().map(|(a, b)| a * b));
    Correlation {
        lag,
        n,
        r: Some(checked::pearson_from_centered(ab, aa, bb)),
        reason: None,
    }
}

fn peak(curve: &[Correlation]) -> (Option<i32>, Vec<i32>) {
    let Some(best) = curve.iter().filter_map(|p| p.r).reduce(f64::max) else {
        return (None, Vec::new());
    };
    let ties: Vec<_> = curve
        .iter()
        .filter_map(|p| p.r.filter(|r| best - r <= TIE).map(|_| p.lag))
        .collect();
    (
        ties.iter().copied().min_by_key(|lag| (lag.abs(), *lag)),
        ties,
    )
}

struct Study {
    program: Program,
    definitions: [String; 2],
}

fn study() -> VizResult<&'static Study> {
    static CHECKED: OnceLock<VizResult<Study>> = OnceLock::new();
    CHECKED
        .get_or_init(|| {
            let program = parse(SIGNAL_SOURCE)?;
            let facts = verify(&program)?.facts;
            let definitions = [CURVE, TRACE].map(|name| facts[name].id.clone());
            Ok(Study {
                program,
                definitions,
            })
        })
        .as_ref()
        .map_err(Clone::clone)
}

/// Compare a regular common sample grid. Positive lag pairs A[i] with B[i+k].
pub fn signal_lag(input: SignalInput, request: SignalRequest) -> VizResult<Value> {
    let n = input.rows.len();
    if input.format != INPUT
        || input.unit != "mV"
        || !(1..=3_600_000).contains(&input.step_ms)
        || !(3..=MAX_ROWS).contains(&n)
        || input.title.trim().is_empty()
        || input.title.len() > 120
        || input.provenance.trim().is_empty()
        || input.provenance.len() > 512
        || input
            .rows
            .iter()
            .flatten()
            .flatten()
            .any(|v| !v.is_finite() || v.abs() > 1e100)
    {
        return Err(invalid(
            "expected 3–4096 regular two-channel mV samples with finite values or null",
        ));
    }
    let max = request.max_lag;
    if !(0..=MAX_LAG).contains(&max) || max as usize >= n || !(3..=n).contains(&request.min_pairs) {
        return Err(invalid(
            "max_lag must fit the data and be at most 128; min_pairs must be 3 through the sample count",
        ));
    }
    if request.lag.is_some_and(|lag| !(-max..=max).contains(&lag)) {
        return Err(invalid("the requested lag is outside the curve"));
    }
    let input_id = hash(&input);
    pin(request.expected_input.as_deref(), &input_id, "input")?;
    let curve: Vec<_> = (-max..=max)
        .map(|k| correlate(&input.rows, k, request.min_pairs))
        .collect();
    let (best, ties) = peak(&curve);
    let lag = request.lag.or(best).unwrap_or(0);
    let offset = lag as isize;
    let start = 0.min(-offset);
    let stop = n as isize + 0.max(-offset);
    let time_s = |i: isize| (i as i64 * i64::from(input.step_ms)) as f64 / 1000.0;
    let overlap: Vec<_> = pairs(&input.rows, lag)
        .map(|(a, b, x, y)| {
            json!({
                "reference":{"ordinal":a,"time_s":time_s(a as isize),"value":x},
                "recorded":{"ordinal":b,"time_s":time_s(b as isize),"value":y},
                "trace_index":a as isize-start
            })
        })
        .collect();
    let chosen = match request.pair {
        Some(a) => Some(
            overlap
                .iter()
                .position(|p| p["reference"]["ordinal"].as_u64() == Some(a as u64))
                .ok_or_else(|| {
                    invalid("that reference ordinal has no recorded pair at this lag")
                })?,
        ),
        None if !overlap.is_empty() => Some(overlap.len() / 2),
        None => None,
    };
    let selected = chosen.map(|i| &overlap[i]);
    let curve_rows: Vec<_> = curve
        .iter()
        .map(|p| json!([time_s(p.lag as isize), p.r]))
        .collect();
    let trace_rows: Vec<_> = (start..stop)
        .map(|i| {
            let a = usize::try_from(i)
                .ok()
                .and_then(|j| input.rows.get(j))
                .and_then(|row| row[0]);
            let b = usize::try_from(i + offset)
                .ok()
                .and_then(|j| input.rows.get(j))
                .and_then(|row| row[1]);
            let (pa, pb) = if a.is_some() && b.is_some() {
                (a, b)
            } else {
                (None, None)
            };
            json!([time_s(i), a, b, pa, pb])
        })
        .collect();
    let study = study()?;
    let curve_model = crate::bind_checked(&study.program, CURVE, &curve_rows, vec![])?;
    let trace_model = crate::bind_checked(&study.program, TRACE, &trace_rows, vec![])?;
    let pair = selected.and_then(|p| p["reference"]["ordinal"].as_u64());
    let definition = checked::PEARSON_ID;
    let identity = hash(&(
        FORMAT,
        CHECKER.as_str(),
        env!("VIZ_SIGNAL_IMPLEMENTATION"),
        &input_id,
        definition,
        &study.definitions,
        max,
        request.min_pairs,
        lag,
        pair,
        &curve,
    ));
    pin(request.expected_identity.as_deref(), &identity, "receipt")?;
    let value_range = input
        .rows
        .iter()
        .flatten()
        .flatten()
        .fold([0.0_f64; 2], |[lo, hi], &x| [lo.min(x), hi.max(x)]);
    Ok(json!({
        "format":FORMAT, "checker":CHECKER.as_str(), "input":input_id, "identity":identity,
        "title":input.title,"provenance":input.provenance,"samples":n,"step_ms":input.step_ms,"unit":input.unit,
        "pearson_definition":definition,"source":SIGNAL_SOURCE,"tie_tolerance":TIE,
        "correlations":curve,"best_lag":best,"tied_lags":ties,
        "lag":lag,"delay_s":time_s(offset),"correlation":curve[(lag+max) as usize],
        "selected":selected,"overlap":overlap,"pair_index":chosen,
        "curve":{"name":CURVE,"definition":study.definitions[0],"rows":curve_rows,"model":curve_model},
        "trace":{"name":TRACE,"definition":study.definitions[1],"rows":trace_rows,"model":trace_model,
            "time_range":[time_s(-(max as isize)),time_s(n as isize-1+max as isize)],"value_range":value_range},
        "request":{"max_lag":max,"min_pairs":request.min_pairs,"lag":lag,"pair":pair,
            "expected_input":input_id,"expected_identity":identity}
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn observed(rows: &[[f64; 2]]) -> Vec<[Option<f64>; 2]> {
        rows.iter().map(|row| row.map(Some)).collect()
    }

    #[test]
    fn known_coefficients_and_ties_are_stable() {
        let tiny = f64::from_bits(1);
        assert_eq!(checked::pearson_from_centered(f64::MAX, tiny, tiny), 1.0);
        assert_eq!(checked::pearson_from_centered(-f64::MAX, tiny, tiny), -1.0);
        let closure = viz_lang_compiler::stdlib::linked("stats", "pearson_from_centered").unwrap();
        let bounded = viz_lang_compiler::run(
            &closure,
            "pearson_from_centered",
            vec![json!(f64::MAX), json!(tiny), json!(tiny)],
        )
        .unwrap();
        assert_eq!(bounded, json!(1.0));
        for (input, expected) in [
            ([[1., 2.], [2., 4.], [3., 6.]], 1.0),
            ([[1., 6.], [2., 4.], [3., 2.]], -1.0),
            ([[-1., 1.], [0., -2.], [1., 1.]], 0.0),
            ([[1e-300, 1.], [2e-300, 2.], [3e-300, 3.]], 1.0),
        ] {
            let coefficient = correlate(&observed(&input), 0, 3).r.unwrap();
            assert!((coefficient - expected).abs() < 1e-14, "{coefficient}");
        }
        let constant = observed(&[[1., 1.], [1., 4.], [1., 9.]]);
        assert_eq!(correlate(&constant, 0, 3).reason, Some("constant_channel"));
        assert_eq!(
            correlate(&constant, 1, 3).reason,
            Some("insufficient_overlap")
        );
        let linear = observed(&[[0., 0.], [1., 1.], [2., 2.], [3., 3.], [4., 4.]]);
        let candidates: Vec<_> = (-2..=2).map(|lag| correlate(&linear, lag, 3)).collect();
        assert_eq!(peak(&candidates), (Some(0), vec![-2, -1, 0, 1, 2]));
    }

    #[test]
    fn fixture_replays_known_delay_and_preserves_exact_pair_coordinates() {
        let run = |request| {
            signal_lag(
                serde_json::from_str(SIGNAL_EXAMPLE).unwrap(),
                serde_json::from_value(request).unwrap(),
            )
        };
        let receipt = run(serde_json::from_str(SIGNAL_EXAMPLE_REQUEST).unwrap()).unwrap();
        assert_eq!(receipt["best_lag"], 8);
        assert_eq!(receipt["lag"], 8);
        assert_eq!(receipt["delay_s"], 0.8);
        assert_eq!(receipt["tied_lags"], json!([8]));
        let pairs = receipt["overlap"].as_array().unwrap();
        assert_eq!(
            receipt["correlation"]["n"].as_u64(),
            Some(pairs.len() as u64)
        );
        let trace = &receipt["trace"];
        for pair in pairs {
            let a = pair["reference"]["ordinal"].as_u64().unwrap() as usize;
            let b = pair["recorded"]["ordinal"].as_u64().unwrap() as usize;
            let index = pair["trace_index"].as_u64().unwrap() as usize;
            assert_eq!(b, a + 8);
            assert!(!(91..=100).contains(&a) && !(142..=153).contains(&b));
            assert_eq!(trace["rows"][index][0], pair["reference"]["time_s"]);
            assert_eq!(trace["rows"][index][3], pair["reference"]["value"]);
            assert_eq!(trace["rows"][index][4], pair["recorded"]["value"]);
            assert_eq!(
                trace["model"]["series"][2]["points"][index][1],
                pair["reference"]["value"]
            );
            assert_eq!(
                trace["model"]["series"][3]["points"][index][1],
                pair["recorded"]["value"]
            );
        }
        assert!(trace["rows"][108][3].is_null());
        assert!(trace["model"]["series"][2]["points"][108].is_null());
        assert_eq!(run(receipt["request"].clone()).unwrap(), receipt);
        let mut request = receipt["request"].clone();
        request["lag"] = json!(0);
        request["pair"] = Value::Null;
        assert_eq!(run(request).unwrap_err().code, "E_STALE");
        assert_eq!(
            run(json!({"max_lag":25,"min_pairs":64,"lag":8,"pair":91}))
                .unwrap_err()
                .code,
            "E_SIGNAL"
        );
    }

    #[test]
    fn fixed_line_axes_keep_gaps_and_reject_clipped_series() {
        let model = crate::bind(
            r#"pub chart held(t: f64, x: f64, y: f64) {
                missing gap;
                line(t, x);
                line(t, y);
            }"#,
            "held",
            &[json!([0, 1, 5]), json!([1, null, 7]), json!([2, 2, null])],
            vec![],
        )
        .unwrap();
        let limits = [[-1., 3.], [0., 8.]];
        let scene = model.layout_with_domains(480., 320., Some(limits)).unwrap();
        assert_eq!(scene.ranges[..2], limits);
        let indices: Vec<_> = scene
            .hits
            .iter()
            .map(|hit| (hit.series, hit.index))
            .collect();
        assert_eq!(indices, [(0, 0), (0, 2), (1, 0), (1, 1)]);
        for bad in [
            [[0., 2.], [0., 6.]],
            [[2., 0.], [0., 8.]],
            [[0., 2.], [0., f64::INFINITY]],
        ] {
            assert_eq!(
                model
                    .layout_with_domains(480., 320., Some(bad))
                    .unwrap_err()
                    .code,
                "E_LAYOUT"
            );
        }
    }
}
