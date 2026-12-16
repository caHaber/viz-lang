use serde_json::{Value, json};
use viz_lang_compiler::{parse, prepare_table, verify};

fn table(source: &str, rows: Vec<Value>) -> viz_lang_compiler::Table {
    let p = parse(source).unwrap();
    verify(&p).unwrap();
    prepare_table(&p["stats"], &rows).unwrap()
}

#[test]
fn grouped_sample_statistics_type7_quantiles_and_stable_sort() {
    let t = table(
        r#"pub chart stats(group:String, x:f64) {
        missing reject; data rows |> group_by(group) |> summarize(
          avg=mean(x), spread=sd(x), med=median(x), q1=q1(x), q3=q3(x), n=count()
        ) |> arrange(avg); interval(group_index,avg,spread) as "Stats";
    }"#,
        vec![
            json!(["b", 1]),
            json!(["a", 1]),
            json!(["a", 3]),
            json!(["b", 5]),
        ],
    );
    assert_eq!(t.categories, vec!["a", "b"]);
    assert_eq!(t.counts, vec![2, 2]);
    assert_eq!(t.rows[0][1], json!(2.0));
    assert_eq!(t.rows[0][2], json!(2.0_f64.sqrt())); // sample sd of [1,3]
    assert_eq!(t.rows[0][3], json!(2.0));
    assert_eq!(t.rows[0][4], json!(1.5));
    assert_eq!(t.rows[0][5], json!(2.5));
    assert_eq!(t.retained, vec![0, 1, 2, 3]);
}

#[test]
fn missing_drop_preserves_source_indices_and_gap_preserves_rows() {
    let src = r#"pub chart stats(x:f64) { missing drop; line(x,x) as "x"; }"#;
    let p = parse(src).unwrap();
    verify(&p).unwrap();
    let t = prepare_table(&p["stats"], &[json!([1.]), json!([null]), json!([3.])]).unwrap();
    assert_eq!(t.dropped, 1);
    assert_eq!(t.retained, vec![0, 2]);
    let p = parse(r#"pub chart stats(x:f64) { missing gap; line(x,x) as "x"; }"#).unwrap();
    verify(&p).unwrap();
    let t = prepare_table(&p["stats"], &[json!([1.]), json!([null]), json!([3.])]).unwrap();
    assert_eq!(t.retained, vec![0, 1, 2]);
    assert_eq!(t.rows[1], vec![Value::Null]);
}

#[test]
fn sorting_is_stable_for_equal_summary_values() {
    let t = table(
        r#"pub chart stats(group:String, x:f64) {
      missing reject; data rows |> group_by(group) |> summarize(avg=mean(x)) |> arrange(avg);
      line(group_index,avg) as "avg";
    }"#,
        vec![json!(["z", 2.]), json!(["a", 2.]), json!(["m", 1.])],
    );
    assert_eq!(t.categories, vec!["m", "z", "a"]);
}

#[test]
fn rejects_schema_errors_nulls_and_singleton_sd() {
    let p = parse(r#"pub chart stats(x:f64,y:i64) { missing drop; line(x,x) as "x"; }"#).unwrap();
    verify(&p).unwrap();
    assert_eq!(
        prepare_table(&p["stats"], &[json!({"x":null,"y":"bad"})])
            .unwrap_err()
            .code,
        "E_ROW"
    );
    let p=parse(r#"pub chart stats(g:String,x:f64) { missing reject; data rows |> group_by(g) |> summarize(s=sd(x)); line(group_index,s) as "s"; }"#).unwrap();
    verify(&p).unwrap();
    let e = prepare_table(&p["stats"], &[json!(["one", 3.])]).unwrap_err();
    assert_eq!(e.code, "E_SUMMARY");
    assert!(e.message.contains("two or more"));
}
