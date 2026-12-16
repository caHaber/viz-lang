use serde_json::{Value, json};
use viz_lang_compiler::{Body, Expr, Table, parse, project_table_with_layers, verify};

fn bits(p: Option<[f64; 3]>) -> Option<[u64; 3]> {
    p.map(|point| point.map(f64::to_bits))
}

#[test]
fn direct_marks_preserve_exact_values_shifted_columns_and_independent_gaps() {
    let program = parse(
        r#"chart cloud(x:f64,y:f64,z:f64,visible:bool) {
            missing gap;
            scatter(z,x) as "reordered";
            scatter(y,y) as "repeated";
        }"#,
    )
    .unwrap();
    verify(&program).unwrap();
    let table = Table {
        rows: vec![
            vec![json!(-0.0), json!(u64::MAX), json!(3.5), json!(false)],
            vec![],
            vec![json!(1.25), Value::Null, json!(4), json!(true)],
            vec![Value::Null, json!(-2.0), json!(4), Value::Null],
        ],
        retained: vec![0, 5, 7, 9],
        ..Default::default()
    };
    let output = project_table_with_layers(&program, "cloud", &table).unwrap();
    let expected = [
        [Some([3.5, -0.0, 0.0]), None, Some([4.0, 1.25, 0.0]), None],
        [
            Some([u64::MAX as f64, u64::MAX as f64, 0.0]),
            None,
            None,
            Some([-2.0, -2.0, 0.0]),
        ],
    ];
    assert_eq!(
        output
            .series
            .iter()
            .map(|points| points.iter().copied().map(bits).collect::<Vec<_>>())
            .collect::<Vec<_>>(),
        expected.map(|points| points.map(bits).to_vec()).to_vec()
    );
    assert!(output.uncertainty.is_none());

    // Equivalent marks force the general evaluator without changing values
    // or the missing variable in an otherwise valid nonempty table row.
    let mut interpreted = program.clone();
    let Body::Chart(plot) = &mut interpreted.get_mut("cloud").unwrap().body else {
        panic!("expected chart");
    };
    for mark in &mut plot.marks {
        for coord in &mut mark.coordinates {
            *coord = Expr::If(
                Box::new(Expr::Bool(true)),
                Box::new(coord.clone()),
                Box::new(coord.clone()),
            );
        }
    }
    let output = project_table_with_layers(&interpreted, "cloud", &table).unwrap();
    assert_eq!(
        output
            .series
            .iter()
            .map(|points| points.iter().copied().map(bits).collect::<Vec<_>>())
            .collect::<Vec<_>>(),
        expected.map(|points| points.map(bits).to_vec()).to_vec()
    );
}

#[test]
fn bad_unused_cells_still_fail_in_source_row_and_column_order() {
    let program =
        parse("chart direct(x:f64,y:f64,unused:f64,flag:bool) {missing drop; scatter(x,y);} ")
            .unwrap();
    let mut table = Table {
        rows: vec![
            Vec::new(),
            vec![Value::Null, json!(1.0), json!("wrong"), json!(5)],
        ],
        retained: vec![2, 87],
        ..Default::default()
    };
    let error = project_table_with_layers(&program, "direct", &table)
        .err()
        .unwrap();
    assert_eq!(error.code, "E_ROW");
    assert_eq!(error.message, "row 87: column unused must be f64");
    assert_eq!(error.definition.as_deref(), Some("direct"));
    assert_eq!(error.details.unwrap().as_ref(), &json!({"row":87}));

    table.rows[1][2] = json!(3);
    let error = project_table_with_layers(&program, "direct", &table)
        .err()
        .unwrap();
    assert_eq!(error.message, "row 87: column flag must be bool");
    table.rows[1].pop();
    table.retained.clear();
    let error = project_table_with_layers(&program, "direct", &table)
        .err()
        .unwrap();
    assert_eq!(error.message, "row 1: wrong column count");
}

#[test]
fn unverified_coordinates_keep_general_interpreter_behavior() {
    let mut program = parse("chart cloud(x:f64,y:f64) {missing reject; scatter(x,y);}").unwrap();
    let table = Table {
        rows: vec![vec![json!(2.0), json!(3.0)], vec![json!(4.0), Value::Null]],
        ..Default::default()
    };
    let definition = program.get_mut("cloud").unwrap();
    definition.params[1].name = "x".into();
    let Body::Chart(plot) = &mut definition.body else {
        panic!("expected chart");
    };
    plot.marks[0].coordinates[1] = Expr::Var("x".into());
    assert_eq!(
        project_table_with_layers(&program, "cloud", &table)
            .unwrap()
            .series,
        [vec![Some([3.0, 3.0, 0.0]), Some([4.0, 4.0, 0.0])]]
    );
    let Body::Chart(plot) = &mut program.get_mut("cloud").unwrap().body else {
        panic!("expected chart");
    };
    plot.marks[0].coordinates[1] = Expr::Var("unbound".into());
    assert_eq!(
        project_table_with_layers(&program, "cloud", &table)
            .unwrap()
            .series,
        [vec![None, None]]
    );
}
