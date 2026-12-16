use serde_json::json;
use viz_lang_arrow::{Batch, Column, Kind};
use viz_lang_compiler::{Precision, parse, verify};
use viz_runtime::{bind_table_with_sampling, dense, input::Frame};

const SOURCE: &str = r#"chart trace(x:f64,y:f64) {
    missing reject; sample minmax(32); line(x,y);
}"#;

fn sensor(index: usize) -> f64 {
    match index {
        10_000 => 500.0,
        40_000 => -500.0,
        _ => (index % 17) as f64,
    }
}

#[test]
fn oversized_json_arrow_and_dense_paths_share_retained_geometry_and_provenance() {
    let program = parse(SOURCE).unwrap();
    verify(&program).unwrap();
    let definition = &program["trace"];
    let count = 50_001;
    let json_rows: Vec<_> = (0..count)
        .map(|index| json!([index as f64, sensor(index)]))
        .collect();
    let x: Vec<_> = (0..count)
        .flat_map(|index| (index as f64).to_le_bytes())
        .collect();
    let y: Vec<_> = (0..count)
        .flat_map(|index| sensor(index).to_le_bytes())
        .collect();
    let column = |name: &str, values| Column {
        name: name.into(),
        kind: Kind::F64,
        values,
        validity: &[],
        offsets: &[],
        metadata: Default::default(),
    };
    let batch = Batch {
        rows: count,
        columns: vec![column("x", &x), column("y", &y)],
        metadata: Default::default(),
    };
    let words: Vec<_> = (0..count)
        .flat_map(|i| [(i as f32).to_bits(), (sensor(i) as f32).to_bits()])
        .collect();
    let json = Frame::json(definition, &json_rows)
        .unwrap()
        .reference(definition)
        .unwrap();
    let arrow = Frame::arrow_batch(definition, batch)
        .unwrap()
        .reference(definition)
        .unwrap();
    let dense = dense::reference(
        definition,
        &words,
        Precision::F32,
        &["x".into(), "y".into()],
    )
    .unwrap();

    let (chart, report) = bind_table_with_sampling(&program, "trace", &json, vec![]).unwrap();
    let report = report.unwrap();
    assert_eq!(report.input_rows, count);
    assert_eq!(report.projected_slots, count);
    assert_eq!(report.retained_slots, chart.series[0].points.len());
    assert!(report.retained_slots <= 32);
    assert_eq!(report.source_rows.first(), Some(&0));
    assert_eq!(report.source_rows.last(), Some(&(count - 1)));
    assert!(report.source_rows.contains(&10_000) && report.source_rows.contains(&40_000));
    for reference in [&arrow, &dense] {
        let (other, other_report) =
            bind_table_with_sampling(&program, "trace", reference, vec![]).unwrap();
        assert_eq!(chart.series[0].points, other.series[0].points);
        assert_eq!(report.source_rows, other_report.unwrap().source_rows);
    }
    assert!(chart.layout(960.0, 560.0).is_ok());
}

#[test]
fn source_rows_map_through_ingestion_drops_and_filtered_gap_slots() {
    let program = parse(
        r#"chart trace(x:f64,y:f64) {
        missing drop; sample minmax(6); line(x,y) when x != 3.0;
    }"#,
    )
    .unwrap();
    verify(&program).unwrap();
    let inputs = [
        json!([0, 1]),
        json!([1, null]),
        json!([2, 3]),
        json!([3, -1]),
        json!([4, -3]),
        json!([5, 8]),
        json!([6, -2]),
        json!([7, 0]),
    ];
    let table = Frame::json(&program["trace"], &inputs)
        .unwrap()
        .reference(&program["trace"])
        .unwrap();
    let (chart, report) = bind_table_with_sampling(&program, "trace", &table, vec![]).unwrap();
    let report = report.unwrap();
    assert_eq!(report.input_rows, 8);
    assert_eq!(report.projected_slots, 7);
    assert_eq!(report.gap_slots, 1);
    assert_eq!(report.projected_gaps, [[2, 3]]);
    assert_eq!(report.source_rows, [0, 2, 3, 4, 5, 7]);
    assert!(chart.series[0].points[2].is_none());
    assert_eq!(
        bind_table_with_sampling(&program, "trace", &table, vec!["category".into()])
            .unwrap_err()
            .code,
        "E_SAMPLE"
    );
}

#[test]
#[ignore = "measures a 100,000-row reference trace"]
fn synthetic_reference_trace_timings() {
    let program = parse(include_str!("../examples/envelope.viz")).unwrap();
    verify(&program).unwrap();
    let definition = &program["envelope"];
    let rows: Vec<_> = (0..100_000)
        .map(|index| {
            if index % 10_000 == 3300 {
                json!([index, null])
            } else {
                json!([index, sensor(index)])
            }
        })
        .collect();
    let start = std::time::Instant::now();
    let table = Frame::json(definition, &rows)
        .unwrap()
        .reference(definition)
        .unwrap();
    let ingest = start.elapsed();
    let start = std::time::Instant::now();
    let (chart, report) = bind_table_with_sampling(&program, "envelope", &table, vec![]).unwrap();
    let project_and_sample = start.elapsed();
    let start = std::time::Instant::now();
    chart.layout(960.0, 560.0).unwrap();
    let layout = start.elapsed();
    let report = report.unwrap();
    eprintln!(
        "input={} projected={} output={} gaps={} ingest={ingest:?} project_and_sample={project_and_sample:?} layout={layout:?}",
        report.input_rows, report.projected_slots, report.retained_slots, report.gap_slots
    );
    assert_eq!(report.gap_slots, 12);
    assert!(report.source_rows.contains(&10_000) && report.source_rows.contains(&40_000));
}

#[test]
fn gap_lengths_and_observation_endpoints_survive_display_budget_changes() {
    for budget in [10, 32, 96] {
        let source = format!(
            "chart trace(x:f64,y:f64) {{missing gap; sample minmax({budget}); line(x,y);}}"
        );
        let program = parse(&source).unwrap();
        verify(&program).unwrap();
        let def = &program["trace"];
        // Include gaps at both ends, an isolated observation, a one-row gap
        // and a full day without any observed marks.
        for gaps in [
            vec![],
            vec![[0, 8], [9, 15], [25, 26], [72, 96]],
            vec![[0, 96]],
            vec![[0, 1], [95, 96]],
            vec![[2, 94]],
        ] {
            let rows = (0..96)
                .map(|i| {
                    let missing = gaps.iter().any(|&[a, b]| (a..b).contains(&i));
                    json!([i, (!missing).then_some(i)])
                })
                .collect::<Vec<_>>();
            let table = Frame::json(def, &rows).unwrap().reference(def).unwrap();
            let (_, sample) = bind_table_with_sampling(&program, "trace", &table, vec![]).unwrap();
            let sample = sample.unwrap();
            assert_eq!(sample.projected_gaps, gaps);
            assert!(sample.projected_gaps.len() <= sample.gap_slots);
        }
    }
}
