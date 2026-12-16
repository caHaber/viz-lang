use serde_json::{Value, json};
use std::cell::Cell;
use viz_lang_arrow::{Batch, Column, Kind};
use viz_lang_compiler::{Body, Table, decode_table, parse, prepare_table, stdlib, verify};

const SOURCE: &str = r#"
chart c(g:String,x:f64) {
    missing drop;
    data rows |> group_by(g) |> summarize(
        low=quantile(x,0), q1=q1(x), median=median(x), q3=q3(x),
        p10=quantile(x,0.1), p90=quantile(x,0.9), high=quantile(x,1), smallest=min(x)
    );
    scatter(group_index,median);
}"#;

fn bits(table: &Table) -> Vec<Vec<u64>> {
    table
        .rows
        .iter()
        .map(|row| row.iter().map(|n| n.as_f64().unwrap().to_bits()).collect())
        .collect()
}

#[test]
fn generated_reference_matches_interpreter_through_summary_and_scene() {
    let program = parse(SOURCE).unwrap();
    verify(&program).unwrap();
    let def = &program["c"];
    let max = f64::MAX;
    let prev = f64::from_bits(max.to_bits() - 1);
    let tiny = f64::from_bits(1);
    let groups = [
        vec![-0.0],
        vec![-0.0, -0.0],
        vec![-0.0, 0.0],
        vec![0.0, 0.0],
        vec![-max, -0.0],
        vec![-max, 0.0],
        vec![-tiny, -0.0, 0.0, tiny],
        vec![-max, max],
        vec![prev, max],
        vec![-max, -prev],
        vec![1.0, 1.0, 1.0, max],
        vec![7.0, 3.0, -17.0, 10.0, 3.0, -2.0],
    ];
    let rows = groups
        .iter()
        .enumerate()
        .flat_map(|(index, values)| {
            values
                .iter()
                .rev()
                .map(move |n| json!([index.to_string(), n]))
        })
        .chain([json!(["drop", null])])
        .collect::<Vec<_>>();
    let reference = prepare_table(def, &rows).unwrap();
    let generated = viz_runtime::prepare_table(def, &rows).unwrap();
    assert_eq!(bits(&reference), bits(&generated));
    assert_eq!(reference.categories, generated.categories);
    assert_eq!(reference.counts, generated.counts);
    assert_eq!(reference.retained, generated.retained);
    assert_eq!(reference.dropped, 1);
    assert_eq!(reference.dropped, generated.dropped);
    assert!(
        viz_runtime::prepare_table(def, &[])
            .unwrap()
            .rows
            .is_empty()
    );
    let frame = viz_runtime::input::Frame::json(def, &rows)
        .unwrap()
        .reference(def)
        .unwrap();
    assert_eq!(bits(&reference), bits(&frame));

    let mut strings = Vec::new();
    let mut offsets = 0_i32.to_le_bytes().to_vec();
    let mut measures = Vec::new();
    for row in &rows {
        strings.extend(row[0].as_str().unwrap().as_bytes());
        offsets.extend((strings.len() as i32).to_le_bytes());
        measures.extend(row[1].as_f64().unwrap_or_default().to_le_bytes());
    }
    let mut validity = vec![u8::MAX; rows.len().div_ceil(8)];
    validity[(rows.len() - 1) / 8] &= !(1 << ((rows.len() - 1) % 8));
    let batch = Batch {
        rows: rows.len(),
        columns: vec![
            Column {
                name: "g".into(),
                kind: Kind::Utf8,
                values: &strings,
                validity: &[],
                offsets: &offsets,
                metadata: Default::default(),
            },
            Column {
                name: "x".into(),
                kind: Kind::F64,
                values: &measures,
                validity: &validity,
                offsets: &[],
                metadata: Default::default(),
            },
        ],
        metadata: Default::default(),
    };
    let arrow = viz_runtime::input::Frame::arrow_batch(def, batch)
        .unwrap()
        .reference(def)
        .unwrap();
    assert_eq!(bits(&reference), bits(&arrow));
    assert_eq!(reference.counts, arrow.counts);
    assert_eq!(reference.retained, arrow.retained);

    let bound = viz_runtime::bind_checked(&program, "c", &rows, vec![]).unwrap();
    let expected = viz_runtime::bind_table(&program, "c", &reference, vec![]).unwrap();
    assert_eq!(
        serde_json::to_value(bound).unwrap(),
        serde_json::to_value(expected).unwrap()
    );
}

#[test]
fn typed_summary_rejects_mismatched_id_invalid_input_and_invalid_output() {
    let program = parse(SOURCE).unwrap();
    let def = &program["c"];
    let Body::Chart(plot) = &def.body else {
        unreachable!()
    };
    let helpers = stdlib::reference_data_helpers(plot).unwrap();
    let id = &helpers["std::stats::type7_interpolate"];
    let rows = [json!(["a", 1.0]), json!(["a", 3.0])];
    let raw = decode_table(def, &rows).unwrap();
    let called = Cell::new(false);
    let interpolate = |_, _, _, _| {
        called.set(true);
        2.0
    };

    let mut table = raw.clone();
    assert_eq!(
        table
            .summarize_with_type7(def, "stale", interpolate)
            .unwrap_err()
            .code,
        "E_SUMMARY"
    );
    assert!(!called.get());
    assert_eq!(table.rows, raw.rows);

    for row in [
        vec![],
        vec![json!("a")],
        vec![json!("a"), Value::String("bad".into())],
    ] {
        let mut table = raw.clone();
        table.rows[0] = row;
        assert_eq!(
            table
                .summarize_with_type7(def, id, interpolate)
                .unwrap_err()
                .code,
            "E_SUMMARY"
        );
        assert!(!called.get());
    }

    for value in [f64::NAN, f64::INFINITY, 0.0, 4.0] {
        let mut table = raw.clone();
        assert_eq!(
            table
                .summarize_with_type7(def, id, |_, _, _, _| value)
                .unwrap_err()
                .code,
            "E_SUMMARY"
        );
        assert_eq!(table.rows, raw.rows);
    }
}
