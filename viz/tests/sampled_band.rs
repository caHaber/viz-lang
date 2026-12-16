use serde_json::{Value, json};
use viz_lang_compiler::{Precision, parse, verify};
use viz_runtime::{bind_table_with_sampling, dense, input::Frame};

const SOURCE: &str = r#"
chart trace(x:f64,y:f64,lo:f64,hi:f64) {
    missing gap;
    axes "Time", "Voltage";
    units "s", "mV";
    sample minmax(21);
    uncertainty(lo,hi);
    line(x,y);
}"#;

fn inputs() -> Vec<Value> {
    (0..27)
        .map(|i| {
            if i == 13 {
                return json!([i, 0.0, null, 1.0]);
            }
            let [center, low, high] = match i % 14 {
                1 => [-50.0, -51.0, 1.0],
                2 => [50.0, -1.0, 51.0],
                3 => [0.0, -120.0, 1.0],
                4 => [0.0, -1.0, 120.0],
                6 => [-10.0, -11.0, 1.0],
                7 => [10.0, -1.0, 11.0],
                8 => [0.0, -35.0, 1.0],
                9 => [0.0, -1.0, 35.0],
                _ => [-0.0, -1.0, 1.0],
            };
            json!([i, center, low, high])
        })
        .collect()
}

#[test]
fn native_scene_keeps_original_center_and_band_and_does_not_bridge_gaps() {
    let program = parse(SOURCE).unwrap();
    verify(&program).unwrap();
    let def = &program["trace"];
    let input = inputs();
    let table = Frame::json(def, &input).unwrap().reference(def).unwrap();
    let (chart, sample) = bind_table_with_sampling(&program, "trace", &table, vec![]).unwrap();
    let sample = sample.unwrap();
    assert_eq!(
        sample.source_rows,
        [
            0, 1, 2, 3, 4, 6, 7, 8, 9, 12, 13, 14, 15, 16, 17, 18, 20, 21, 22, 23, 26
        ]
    );
    assert_eq!(sample.input_rows, 27);
    assert_eq!(sample.gap_slots, 1);
    assert_eq!(sample.projected_gaps, [[13, 14]]);
    assert!(sample.preserves_uncertainty);
    assert_eq!(chart.axes, ["Time (s)", "Voltage (mV)", ""]);
    let band = chart.uncertainty.as_ref().unwrap();
    for (i, row) in sample.source_rows.iter().enumerate() {
        if *row == 13 {
            assert_eq!(chart.series[0].points[i], None);
            assert_eq!(band[i], None);
        } else {
            let point = chart.series[0].points[i].unwrap();
            assert_eq!(point[0], *row as f64);
            assert_eq!(
                point[1].to_bits(),
                input[*row][1].as_f64().unwrap().to_bits()
            );
            assert_eq!(
                band[i].unwrap().map(f64::to_bits),
                [2, 3].map(|index| input[*row][index].as_f64().unwrap().to_bits())
            );
        }
    }
    let scene = chart.layout(640.0, 480.0).unwrap();
    assert!(scene.ranges[1][0] <= -120.0);
    assert!(scene.ranges[1][1] >= 120.0);
    let band_triangles = scene
        .triangles
        .as_chunks::<12>()
        .0
        .iter()
        .filter(|vertices| vertices[3] == 1.0)
        .count();
    assert_eq!(band_triangles, 2 * (20 - 2));
    assert_eq!(
        scene
            .hits
            .iter()
            .map(|hit| sample.source_rows[hit.index])
            .collect::<Vec<_>>(),
        sample
            .source_rows
            .iter()
            .copied()
            .filter(|&row| row != 13)
            .collect::<Vec<_>>()
    );
}

#[test]
fn dense_reference_and_json_share_filtered_gaps_and_dropped_row_provenance() {
    let source = SOURCE.replace("line(x,y);", "line(x,y) when x != 13.0;");
    let program = parse(&source).unwrap();
    verify(&program).unwrap();
    let def = &program["trace"];
    let mut input = inputs();
    input[13][2] = json!(-1.0);
    let words = input
        .iter()
        .flat_map(|row| row.as_array().unwrap().iter())
        .map(|v| (v.as_f64().unwrap() as f32).to_bits())
        .collect::<Vec<_>>();
    let typed = dense::reference(
        def,
        &words,
        Precision::F32,
        &["x".into(), "y".into(), "lo".into(), "hi".into()],
    )
    .unwrap();
    let json_table = Frame::json(def, &input).unwrap().reference(def).unwrap();
    let bind = |table| {
        let (chart, sample) = bind_table_with_sampling(&program, "trace", table, vec![]).unwrap();
        (
            serde_json::to_value(chart).unwrap(),
            serde_json::to_value(sample).unwrap(),
        )
    };
    assert_eq!(bind(&typed), bind(&json_table));

    let drop_program = parse(&source.replace("missing gap;", "missing drop;")).unwrap();
    verify(&drop_program).unwrap();
    input.insert(5, json!([4.5, null, -1.0, 1.0]));
    let table = Frame::json(&drop_program["trace"], &input)
        .unwrap()
        .reference(&drop_program["trace"])
        .unwrap();
    let (chart, sample) = bind_table_with_sampling(&drop_program, "trace", &table, vec![]).unwrap();
    let sample = sample.unwrap();
    assert_eq!(sample.input_rows, 28);
    assert_eq!(sample.projected_slots, 27);
    assert_eq!(sample.source_rows.last(), Some(&27));
    assert!(!sample.source_rows.contains(&5));
    assert_eq!(
        chart.uncertainty.as_ref().unwrap().len(),
        sample.retained_slots
    );
}

#[test]
fn invalid_or_nonfinite_bounds_fail_before_a_discarded_slot_could_be_hidden() {
    let mut rows = inputs();
    rows[5][2] = json!(4.0);
    let error = viz_runtime::bind(SOURCE, "trace", &rows, vec![]).unwrap_err();
    assert_eq!(error.code, "E_UNCERTAINTY");
    assert_eq!(error.details.unwrap()["row"], 5);

    let overflow = SOURCE.replace(
        "uncertainty(lo,hi);",
        "uncertainty(lo,hi * 1.7976931348623157e308);",
    );
    let err = viz_runtime::bind(&overflow, "trace", &inputs(), vec![]).unwrap_err();
    assert_eq!(err.code, "E_TRAP");

    let reject = SOURCE.replace("missing gap;", "missing reject;");
    assert_eq!(
        viz_runtime::bind(&reject, "trace", &inputs(), vec![])
            .unwrap_err()
            .code,
        "E_ROW"
    );
    let tiny = SOURCE.replace("minmax(21)", "minmax(12)");
    let error = viz_runtime::bind(&tiny, "trace", &inputs(), vec![]).unwrap_err();
    assert_eq!(error.code, "E_SAMPLE_BUDGET");
    assert_eq!(error.details.unwrap()["minimum_slots"], 13);
}
