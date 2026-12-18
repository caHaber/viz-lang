use serde_json::{Value, json, to_value};
use viz_lang_compiler::{Program, parse};
use viz_runtime::time_alignment::{TimeAlignmentRequest, TimeAlignmentSide, align};

const SOURCE: &str = r#"
chart gauge_a(elapsed:f64, value:f64) {
    missing gap;
    axes "Elapsed","Water level";
    units "s","m";
    interact select;
    animate timeline by elapsed every 1000 ms;
    line(elapsed,value);
}
chart gauge_b(elapsed:f64, value:f64) {
    missing gap;
    axes "Time since launch","Water level";
    units "s","cm";
    interact select;
    animate timeline by elapsed every 1500 ms;
    scatter(elapsed,value);
}
"#;

fn source() -> Program {
    parse(SOURCE).unwrap()
}

fn side(chart: &str, rows: Vec<Value>, budget: usize) -> TimeAlignmentSide {
    TimeAlignmentSide {
        chart: chart.into(),
        rows,
        clock: "synthetic:shared-launch-origin".into(),
        budget,
    }
}

fn nonuniform() -> TimeAlignmentRequest {
    TimeAlignmentRequest {
        left: side(
            "gauge_a",
            vec![
                json!([0., 0.]),
                json!([1., 1.]),
                json!([2., null]),
                json!([4., 4.]),
                json!([5., 5.]),
                json!([7., 7.]),
                json!([8., null]),
                json!([11., 11.]),
            ],
            12,
        ),
        right: side(
            "gauge_b",
            vec![
                json!([0.5, 0.5]),
                json!([1.5, 1.5]),
                json!([3., 3.]),
                json!([4.5, 4.5]),
                json!([6., null]),
                json!([8., 8.]),
                json!([10., 10.]),
                json!([12., 12.]),
            ],
            12,
        ),
        interval: None,
    }
}

#[test]
fn nonuniform_alignment_keeps_original_endpoints_gaps_and_independent_budgets() {
    let program = source();
    let mut request = nonuniform();
    let full = align(&program, &request).unwrap();
    assert_eq!(full.format, "viz-time-alignment@1");
    assert_eq!((&*full.column, &*full.unit), ("elapsed", "s"));
    assert_eq!(full.interval, Some([0.5, 11.]));
    assert_eq!(full.shared_runs, [[0.5, 1.], [4., 4.5]]);
    assert_eq!(
        (full.shared_elapsed_duration, full.shared_observed_duration),
        (10.5, 1.)
    );
    assert_eq!(
        (full.left.observed_duration, full.right.observed_duration),
        (3.5, 7.)
    );
    assert_eq!(
        (&*full.left.value_unit, &*full.right.value_unit),
        ("m", "cm")
    );
    assert_eq!(full.left.supporting_edges, [[0, 1]]);
    assert_eq!(full.right.supporting_edges, [[6, 7]]);
    assert_eq!((full.left.observed_samples, full.left.gap_slots), (5, 2));
    assert_eq!((full.right.observed_samples, full.right.gap_slots), (6, 1));
    assert_eq!(
        (full.left.endpoints, full.right.endpoints),
        (Some([1, 7]), Some([0, 6]))
    );
    assert_eq!((full.left.period_ms, full.right.period_ms), (1000, 1500));

    request.left.budget = 6;
    request.right.budget = 5;
    let compressed = align(&program, &request).unwrap();
    assert_eq!(
        compressed.shared_observed_duration,
        full.shared_observed_duration
    );
    assert_eq!(
        compressed.left.observed_duration,
        full.left.observed_duration
    );
    assert_eq!(
        compressed.right.observed_duration,
        full.right.observed_duration
    );
    assert_eq!(compressed.left.supporting_edges, full.left.supporting_edges);
    assert_eq!(
        compressed.right.supporting_edges,
        full.right.supporting_edges
    );
    assert_eq!(compressed.left.endpoints, full.left.endpoints);
    assert_eq!(compressed.right.endpoints, full.right.endpoints);
    for (original, sampled, rows) in [
        (&full.left, &compressed.left, &request.left.rows),
        (&full.right, &compressed.right, &request.right.rows),
    ] {
        assert!(sampled.display.len() < original.display.len());
        assert!(sampled.display.len() <= sampled.display_budget);
        let mut previous = None;
        for slot in &sampled.display {
            assert_eq!(json!(slot.time), rows[slot.ordinal][0]);
            assert_eq!(json!(slot.value), rows[slot.ordinal][1]);
            if let Some((before, observed)) = previous
                && observed
                && slot.value.is_some()
            {
                assert!(
                    rows[before..=slot.ordinal]
                        .iter()
                        .all(|row| !row[1].is_null())
                );
            }
            previous = Some((slot.ordinal, slot.value.is_some()));
        }
        let [first, last] = sampled.endpoints.unwrap();
        assert_eq!(sampled.display[0].ordinal, first);
        assert_eq!(sampled.display.last().unwrap().ordinal, last);
    }
    request.left.budget = 1;
    assert_eq!(
        align(&program, &request).unwrap_err().code,
        "E_SAMPLE_BUDGET"
    );
}

#[test]
fn gap_only_interval_has_no_observation_and_partial_support_has_no_new_sample() {
    let program = source();
    let mut request = nonuniform();
    request.interval = Some([2., 2.5]);
    let report = align(&program, &request).unwrap();
    assert_eq!(report.shared_elapsed_duration, 0.5);
    assert_eq!(report.shared_observed_duration, 0.);
    assert_eq!(
        (
            report.left.observed_duration,
            report.right.observed_duration
        ),
        (0., 0.5)
    );
    assert_eq!(
        (report.left.observed_samples, report.right.observed_samples),
        (0, 0)
    );
    assert_eq!((report.left.gap_slots, report.right.gap_slots), (1, 0));
    assert_eq!(report.left.endpoints, Some([2, 2]));
    assert_eq!(report.right.endpoints, None);
    assert_eq!(
        to_value(&report.left.display[0]).unwrap(),
        json!({"ordinal":2,"time":2.,"value":null})
    );
    assert!(report.left.supporting_edges.is_empty());
    assert_eq!(report.right.supporting_edges, [[1, 2]]);
    assert!(report.right.display.is_empty());

    request.interval = Some([4.25, 4.375]);
    let shared = align(&program, &request).unwrap();
    assert_eq!(shared.shared_elapsed_duration, 0.125);
    assert_eq!(shared.shared_observed_duration, 0.125);
    assert_eq!(shared.shared_runs, [[4.25, 4.375]]);
    assert_eq!(
        (shared.left.observed_samples, shared.right.observed_samples),
        (0, 0)
    );
    assert_eq!(shared.left.supporting_edges, [[3, 4]]);
    assert_eq!(shared.right.supporting_edges, [[2, 3]]);
    assert!(shared.left.display.is_empty() && shared.right.display.is_empty());

    request.interval = Some([0.75, 6.25]);
    let two = align(&program, &request).unwrap();
    // The start and end clip different observed segments on the left.
    // The right's end falls in a gap, so it has only one supporting edge.
    assert_eq!(two.left.supporting_edges, [[0, 1], [4, 5]]);
    assert_eq!(two.right.supporting_edges, [[0, 1]]);

    request.interval = Some([0.5, 11.]);
    request
        .left
        .rows
        .iter_mut()
        .for_each(|row| row[1] = Value::Null);
    let absent = align(&program, &request).unwrap();
    assert_eq!(
        (absent.left.observed_samples, absent.left.observed_duration),
        (0, 0.)
    );
    assert_eq!(absent.shared_observed_duration, 0.);
    assert!(absent.shared_runs.is_empty());
    assert!(absent.left.display.iter().all(|slot| slot.value.is_none()));
}

#[test]
fn rejects_incompatible_or_invalid_timelines() {
    let mut request = nonuniform();
    let program = source();
    request.right.clock = "different-origin".into();
    assert_eq!(
        align(&program, &request).unwrap_err().code,
        "E_TIME_ALIGNMENT"
    );
    request.right.clock.clone_from(&request.left.clock);
    let units = parse(&SOURCE.replace("\"s\",\"cm\"", "\"ms\",\"cm\"")).unwrap();
    assert_eq!(
        align(&units, &request).unwrap_err().code,
        "E_TIME_ALIGNMENT"
    );
    let omitted = parse(&SOURCE.replace("    units \"s\",\"cm\";", "")).unwrap();
    assert_eq!(
        align(&omitted, &request).unwrap_err().code,
        "E_TIME_ALIGNMENT"
    );
    let columns = parse(
        &SOURCE
            .replace("gauge_b(elapsed", "gauge_b(local")
            .replace("by elapsed every 1500", "by local every 1500")
            .replace("scatter(elapsed", "scatter(local"),
    )
    .unwrap();
    assert_eq!(
        align(&columns, &request).unwrap_err().code,
        "E_TIME_ALIGNMENT"
    );
    for interval in [[0., 10.], [1., 12.], [10., 1.], [f64::NAN, 1.]] {
        request.interval = Some(interval);
        assert_eq!(
            align(&program, &request).unwrap_err().code,
            "E_TIME_ALIGNMENT"
        );
    }
    request.interval = None;
    request.right.rows[1][0] = json!(0.5);
    assert_eq!(align(&program, &request).unwrap_err().code, "E_INTERACTION");
    request.right.rows[1][0] = Value::Null;
    assert_eq!(align(&program, &request).unwrap_err().code, "E_INTERACTION");
}

#[test]
fn touching_and_disjoint_clocks_do_not_invent_duration() {
    let mut request = TimeAlignmentRequest {
        left: side("gauge_a", vec![json!([0., 1.]), json!([1., 2.])], 2),
        right: side("gauge_b", vec![json!([1., 3.]), json!([2., 4.])], 2),
        interval: None,
    };
    let program = source();
    let report = align(&program, &request).unwrap();
    assert_eq!(report.interval, Some([1., 1.]));
    assert_eq!(
        (
            report.shared_elapsed_duration,
            report.shared_observed_duration
        ),
        (0., 0.)
    );
    assert_eq!(
        (report.left.observed_samples, report.right.observed_samples),
        (1, 1)
    );
    request.left.rows[0][0] = json!(-0.0);
    request.right.rows[0][0] = json!(0.0);
    request.interval = Some([0.0, -0.0]);
    let same_zero = align(&program, &request).unwrap();
    assert_eq!(same_zero.shared_elapsed_duration.to_bits(), 0);
    assert_eq!(same_zero.shared_observed_duration.to_bits(), 0);
    assert!(same_zero.left.supporting_edges.is_empty());
    assert!(same_zero.right.supporting_edges.is_empty());
    request.interval = None;
    request.right.rows[0][0] = json!(1.5);
    let report = align(&program, &request).unwrap();
    assert_eq!(report.interval, None);
    assert!(report.left.display.is_empty() && report.right.display.is_empty());
}

#[test]
fn alignment_uses_exact_wide_and_subnormal_support_without_epsilon_matching() {
    let program = source();
    let rows = |times: &[f64]| {
        times
            .iter()
            .map(|time| json!([time, 7.]))
            .collect::<Vec<_>>()
    };
    let least = f64::from_bits(1);
    let left = rows(&[0., least, 4. * least]);
    let right = rows(&[least, 2. * least, 4. * least]);
    let mut request = TimeAlignmentRequest {
        left: side("gauge_a", left, 5),
        right: side("gauge_b", right, 5),
        interval: None,
    };
    let narrow = align(&program, &request).unwrap();
    assert_eq!(narrow.shared_elapsed_duration.to_bits(), 3);
    assert_eq!(narrow.shared_observed_duration.to_bits(), 3);
    assert_eq!(narrow.left.display[0].time.to_bits(), 1);

    request.left.rows = rows(&[-f64::MAX, -1., f64::from_bits(0)]);
    request.right.rows = rows(&[-f64::MAX, -f64::MAX / 2., -0.]);
    let wide = align(&program, &request).unwrap();
    assert_eq!(wide.shared_elapsed_duration, f64::MAX);
    assert_eq!(wide.shared_observed_duration, f64::MAX);
    assert_eq!(
        wide.right.display.last().unwrap().time.to_bits(),
        (-0.0f64).to_bits()
    );
}

// Review finding: `f64::max` and `f64::min` may return either zero on a tie, so
// a shared boundary at -0.0 and +0.0 could differ between native and Wasm builds.
#[test]
fn tied_signed_zero_timestamps_report_the_same_boundaries_in_either_order() {
    let program = source();
    let rows = |start: f64| vec![json!([start, 1.]), json!([2., 2.])];
    for (left, right) in [(-0.0, 0.0), (0.0, -0.0)] {
        let request = TimeAlignmentRequest {
            left: side("gauge_a", rows(left), 12),
            right: side("gauge_b", rows(right), 12),
            interval: None,
        };
        let aligned = align(&program, &request).unwrap();
        let [low, high] = aligned.interval.unwrap();
        assert_eq!((low.to_bits(), high), (0.0f64.to_bits(), 2.));
        assert_eq!(aligned.shared_runs.len(), 1);
        let [run_low, run_high] = aligned.shared_runs[0];
        assert_eq!((run_low.to_bits(), run_high), (0.0f64.to_bits(), 2.));
    }
}
