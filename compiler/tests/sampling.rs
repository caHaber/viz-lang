use serde_json::json;
use viz_lang_compiler::{
    Body, MAX_SAMPLING_INPUT,
    editor::{FieldEdit, edit, fields},
    minmax_sample_indices, parse, reference_pair_limit, render, verify, visual_graph,
};

const LINE: &str = r#"chart trace(x:f64,y:f64) {
    missing gap; line(x,y) as "Trace";
}"#;

fn visible(x: usize, y: f64) -> Option<[f64; 3]> {
    Some([x as f64, y, 0.0])
}

#[test]
fn mandatory_slots_keep_each_segment_and_a_gap_separator() {
    let input = [
        None,
        None,
        visible(2, 3.0),
        visible(3, -6.0),
        visible(4, 11.0),
        visible(5, 3.0),
        None,
        None,
        visible(8, 5.0),
        visible(9, 8.0),
        visible(10, -2.0),
        visible(11, 5.0),
        None,
        None,
    ];
    assert_eq!(
        minmax_sample_indices(&input, 11).unwrap(),
        [0, 2, 3, 4, 5, 6, 8, 9, 10, 11, 13]
    );
    let error = minmax_sample_indices(&input, 10).unwrap_err();
    assert_eq!(error.code, "E_SAMPLE_BUDGET");
    assert_eq!(error.details.unwrap()["minimum_slots"], 11);
    assert_eq!(minmax_sample_indices(&[None; 100], 2).unwrap(), [0, 99]);
    assert!(minmax_sample_indices(&[], 1).unwrap().is_empty());
    assert_eq!(minmax_sample_indices(&[visible(0, 3.0)], 1).unwrap(), [0]);
}

#[test]
fn shared_bucket_extrema_retain_short_spikes_and_break_ties_by_original_order() {
    let mut points: Vec<_> = (0..1000).map(|x| visible(x, 0.0)).collect();
    for (slot, value) in [
        (1, -100.0),
        (2, 100.0),
        (400, 10.0),
        (410, -9.0),
        (411, -9.0),
        (700, 8.0),
        (710, -7.0),
    ] {
        points[slot] = visible(slot, value);
    }
    let slots = minmax_sample_indices(&points, 8).unwrap();
    assert_eq!(slots, [0, 1, 2, 400, 410, 700, 710, 999]);

    points[500] = visible(499, 1.0);
    minmax_sample_indices(&points, 8).unwrap();
    points[500] = visible(491, 1.0);
    assert_eq!(
        minmax_sample_indices(&points, 8).unwrap_err().code,
        "E_SAMPLE"
    );
    assert_eq!(
        minmax_sample_indices(&[visible(0, f64::NAN)], 1)
            .unwrap_err()
            .code,
        "E_SAMPLE"
    );
}

#[test]
fn sampling_is_checked_as_reference_only_and_round_trips() {
    let source = LINE.replace("missing gap;", "missing gap; sample minmax(12);");
    let program = parse(&source).unwrap();
    let checked = verify(&program).unwrap();
    assert_eq!(parse(&render(&program)).unwrap(), program);
    assert_eq!(reference_pair_limit(&program["trace"]), MAX_SAMPLING_INPUT);
    let graph = visual_graph(&program, &checked.facts, "trace").unwrap();
    assert_eq!(graph.nodes["sampling"].metadata["budget"], 12);
    assert_eq!(graph.nodes["sampling"].metadata["placement"], "cpu");
    assert_eq!(graph.nodes["marks/0/geometry"].input_nodes, ["sampling"]);

    for invalid in [
        source.replace("missing gap;", "missing gap; compute gpu;"),
        source.replace("line(x,y)", "scatter(x,y)"),
        source
            .replace("x:f64,y:f64", "x:i64,y:i64")
            .replace("line(x,y)", "line(to_float(x),to_float(y))"),
        source.replace("line(x,y)", "line(y,x) as \"Other\"; line(x,y)"),
    ] {
        let program = parse(&invalid).unwrap();
        assert_eq!(verify(&program).unwrap_err().code, "E_SAMPLE", "{invalid}");
    }
    assert!(parse(&source.replace("minmax(12)", "minmax(50001)")).is_err());
}

#[test]
fn editor_budget_can_enable_disable_and_validate_sampling() {
    let program = parse(LINE).unwrap();
    let checked = verify(&program).unwrap();
    let field = fields(&program, &checked.facts, "trace")
        .unwrap()
        .into_iter()
        .find(|field| field.id == "sampling/budget")
        .unwrap();
    assert_eq!(field.value, 0);
    let mut change = FieldEdit {
        id: field.id,
        hash: field.hash,
        value: json!(8),
    };
    let sampled = edit(&program, &checked.facts, "trace", &[change.clone()]).unwrap();
    let Body::Chart(plot) = &sampled["trace"].body else {
        panic!()
    };
    assert_eq!(plot.sampling.unwrap().budget, 8);
    assert!(
        edit(
            &sampled,
            &verify(&sampled).unwrap().facts,
            "trace",
            &[change.clone()]
        )
        .is_err()
    );
    let sampled_checked = verify(&sampled).unwrap();
    change.hash = fields(&sampled, &sampled_checked.facts, "trace")
        .unwrap()
        .into_iter()
        .find(|field| field.id == change.id)
        .unwrap()
        .hash;
    change.value = json!(0);
    assert_eq!(
        edit(&sampled, &sampled_checked.facts, "trace", &[change]).unwrap(),
        program
    );
}
