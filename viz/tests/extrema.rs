use serde_json::{Value, json};
use viz_lang_compiler::{
    Def, Program, Table, gpu_lowering_policy_id, parse, prepare_table, reduction_word, verify,
    visual_graph,
};

const POLICY: &str = "std::compiler::gpu_lowering";
const MIN_PAIR: &str = "std::stats::minimum_pair";
const MAX_PAIR: &str = "std::stats::maximum_pair";
const TYPE7: &str = "std::stats::type7_interpolate";

fn chart(reducers: &str, gpu: bool, missing: &str) -> Program {
    let target = if gpu { "compute gpu;" } else { "" };
    let program = parse(&format!(
        "chart extrema(g:String,x:f64) {{
           missing {missing}; {target}
           data rows |> group_by(g) |> summarize({reducers});
           scatter(group_index,bound);
         }}"
    ))
    .unwrap();
    verify(&program).unwrap();
    program
}

fn both(def: &Def, rows: &[Value]) -> Table {
    let reference = prepare_table(def, rows).unwrap();
    let generated = viz_runtime::prepare_table(def, rows).unwrap();
    assert_eq!(generated.rows, reference.rows);
    assert_eq!(generated.categories, reference.categories);
    assert_eq!(generated.counts, reference.counts);
    assert_eq!(generated.retained, reference.retained);
    assert_eq!(generated.dropped, reference.dropped);
    generated
}

#[test]
fn signed_zero_ties_preserve_deterministic_zero_sign_across_input_orders() {
    let program = chart("bound=min(x),high=max(x)", false, "reject");
    let def = &program["extrema"];

    for first in [0.0_f64, -0.0] {
        for second in [0.0_f64, -0.0] {
            for summarize in [prepare_table, viz_runtime::prepare_table] {
                let table =
                    summarize(def, &[json!(["group", first]), json!(["group", second])]).unwrap();
                for endpoint in &table.rows[0][1..] {
                    assert_eq!(endpoint.as_f64().unwrap().to_bits(), first.to_bits());
                }
            }
        }
    }
}

#[test]
fn finite_input_bounds_and_device_reduction_word_limits() {
    let program = chart("bound=min(x),high=max(x)", false, "reject");
    let def = &program["extrema"];
    let tiny = f64::from_bits(1);
    let rows = vec![
        json!(["extremes", f64::MAX]),
        json!(["extremes", -f64::MAX]),
        json!(["extremes", 0.0]),
        json!(["subnormals", -tiny]),
        json!(["subnormals", tiny]),
        json!(["subnormals", 0.0]),
    ];
    let table = both(def, &rows);
    assert_eq!(table.categories, vec!["extremes", "subnormals"]);
    assert_eq!(table.rows[0][1].as_f64().unwrap(), -f64::MAX);
    assert_eq!(table.rows[0][2].as_f64().unwrap(), f64::MAX);
    assert_eq!(
        table.rows[1][1].as_f64().unwrap().to_bits(),
        (-tiny).to_bits()
    );
    assert_eq!(table.rows[1][2].as_f64().unwrap().to_bits(), tiny.to_bits());

    // Device reduction packing bounds in compiler/src/reduce.rs::reduction_word.
    let min_gpu = f64::from(2.0_f32.powi(-40));
    let max_gpu = f64::from(2.0_f32.powi(40));
    assert!(reduction_word(0.0).is_some());
    assert!(reduction_word(-0.0).is_some());
    assert!(reduction_word(min_gpu).is_some());
    assert!(reduction_word(-max_gpu).is_some());
    assert!(reduction_word(max_gpu).is_some());
    assert!(reduction_word(f64::MAX).is_none());
    assert!(reduction_word(-f64::MAX).is_none());
    assert!(reduction_word(tiny).is_none());
    assert!(reduction_word(f64::NAN).is_none());
    assert!(reduction_word(f64::INFINITY).is_none());
}

#[test]
fn grouped_extrema_preserve_first_occurrence_order_and_drop_missing_rows() {
    let program = chart("bound=min(x),high=max(x)", false, "drop");
    let def = &program["extrema"];
    let rows = vec![
        json!(["zeta", 4.0]),
        json!(["dropped_only", Value::Null]),
        json!(["alpha", -3.0]),
        json!(["zeta", -1.5]),
        json!(["middle", 2.0]),
        json!(["alpha", 9.0]),
        json!(["zeta", 7.0]),
        json!(["middle", Value::Null]),
    ];
    let table = both(def, &rows);
    assert_eq!(table.categories, vec!["zeta", "alpha", "middle"]);
    assert_eq!(table.counts, vec![3, 2, 1]);
    assert_eq!(table.dropped, 2);
    assert_eq!(table.rows[0], vec![json!(0.0), json!(-1.5), json!(7.0)]);
    assert_eq!(table.rows[1], vec![json!(1.0), json!(-3.0), json!(9.0)]);
    assert_eq!(table.rows[2], vec![json!(2.0), json!(2.0), json!(2.0)]);
}

#[test]
fn only_required_extrema_helpers_appear_in_data_and_eligible_device_groups() {
    let policy = gpu_lowering_policy_id().unwrap();
    for (reducers, expected_data, expected_device, eligible, diagnostic) in [
        ("bound=mean(x)", vec![], vec![], true, None),
        ("bound=min(x)", vec![MIN_PAIR], vec![MIN_PAIR], true, None),
        ("bound=max(x)", vec![MAX_PAIR], vec![MAX_PAIR], true, None),
        (
            "bound=min(x),high=max(x)",
            vec![MAX_PAIR, MIN_PAIR],
            vec![MAX_PAIR, MIN_PAIR],
            true,
            None,
        ),
        (
            "bound=min(x),mid=median(x)",
            vec![MIN_PAIR, TYPE7],
            vec![],
            false,
            Some("E_GPU_SUBSET"),
        ),
    ] {
        let p = chart(reducers, true, "reject");
        let graph = visual_graph(&p, &verify(&p).unwrap().facts, "extrema").unwrap();
        let groups = graph.dependency_groups.unwrap();

        let data_defs: Vec<&str> = groups.data.definitions.keys().map(String::as_str).collect();
        let device_defs: Vec<&str> = groups
            .eligible_device
            .dependencies
            .definitions
            .keys()
            .map(String::as_str)
            .collect();

        assert_eq!(data_defs, expected_data, "data definitions for {reducers}");
        // Every chart's device group names the bundled GPU routing policy, even
        // when the device path is ineligible (docs/graph-dependencies.md), so
        // only the extrema helpers beside it depend on the reducers.
        let mut expected_definitions = expected_device.clone();
        expected_definitions.push(POLICY);
        expected_definitions.sort_unstable();
        assert_eq!(
            device_defs, expected_definitions,
            "eligible_device definitions for {reducers}"
        );
        assert_eq!(
            groups.eligible_device.dependencies.definitions[POLICY], policy,
            "routing policy definition id for {reducers}"
        );
        assert_eq!(
            groups.eligible_device.eligible, eligible,
            "device eligibility for {reducers}"
        );
        assert_eq!(
            groups.eligible_device.diagnostic_code.as_deref(),
            diagnostic,
            "diagnostic code for {reducers}"
        );

        for name in &expected_device {
            let symbol = name.rsplit("::").next().unwrap();
            let node = format!("summary/{symbol}");
            assert_eq!(graph.nodes[&node].metadata["symbol"], *name);
            assert_eq!(
                graph.nodes[&node].metadata["definition_id"],
                groups.data.definitions[*name]
            );
            assert!(
                groups
                    .eligible_device
                    .dependencies
                    .upstream_nodes
                    .contains(&node)
            );
            assert_eq!(
                groups.eligible_device.dependencies.definitions[*name],
                groups.data.definitions[*name],
                "matching definition id for {name}"
            );
        }
    }
}

#[test]
fn rejects_ineligible_probability_and_stale_generated_step() {
    use viz_lang_compiler::{CompiledExtrema, CompiledSummary, decode_table};
    let source = "chart limits(g:String,x:f64) {missing reject; compute gpu; data rows |> group_by(g) |> summarize(a=min(x), b=quantile(x,0.9)); scatter(group_index,a);}";
    assert_eq!(
        verify(&parse(source).unwrap()).unwrap_err().code,
        "E_SUMMARY"
    );
    let p = chart("bound=min(x)", false, "reject");
    let def = &p["extrema"];
    let mut table = decode_table(def, &[json!(["a", 2.0]), json!(["a", 3.0])]).unwrap();
    let finalizers = CompiledSummary {
        type7: ("unused", |_, _, _, _| unreachable!()),
        sample_sd: ("unused", |_, _, _| unreachable!()),
        sample_se: ("unused", |_, _, _| unreachable!()),
    };
    let graph = visual_graph(&p, &verify(&p).unwrap().facts, "extrema").unwrap();
    let bound = graph.nodes["summary/minimum_pair"].metadata["definition_id"]
        .as_str()
        .unwrap();
    let run = |table: &mut Table, id: &str, step: fn(f64, f64) -> f64| {
        table.summarize_with_reducers(
            def,
            &finalizers,
            Some(&CompiledExtrema {
                minimum: (id, step),
                maximum: ("unused", |_, _| unreachable!()),
            }),
        )
    };
    let before = table.rows.clone();
    assert_eq!(
        run(&mut table, "stale", |_, _| unreachable!())
            .unwrap_err()
            .code,
        "E_SUMMARY"
    );
    assert_eq!(
        run(&mut table, bound, |_, _| f64::NAN).unwrap_err().code,
        "E_SUMMARY"
    );
    assert_eq!(table.rows, before);
    run(&mut table, bound, |x, y| if x <= y { x } else { y }).unwrap();
    assert_eq!(table.rows, [vec![json!(0.0), json!(2.0)]]);
}

#[test]
fn handles_empty_groups_reversed_endpoints_and_multiple_measures() {
    let source = "chart bounds(g:String,x:f64,y:f64) {missing drop; data rows |> group_by(g) |> summarize(upper=max(y), a=min(x), b=max(x), c=min(y), d=min(x)); scatter(group_index,a);}";
    let p = parse(source).unwrap();
    verify(&p).unwrap();
    let def = &p["bounds"];
    for rows in [vec![], vec![json!(["z", 3.0, null])]] {
        assert!(both(def, &rows).rows.is_empty());
    }
    let table = both(
        def,
        &[
            json!(["z", 4., 10.]),
            json!(["a", -9., 10.]),
            json!(["z", -1., 7.]),
            json!(["z", 3., null]),
        ],
    );
    assert_eq!(table.counts, [2, 1]);
    assert_eq!(
        table.rows[0],
        json!([0.0, 10.0, -1.0, 4.0, 7.0, -1.0])
            .as_array()
            .unwrap()
            .as_slice()
    );
    assert_eq!(
        table.rows[1],
        json!([1.0, 10.0, -9.0, -9.0, 10.0, -9.0])
            .as_array()
            .unwrap()
            .as_slice()
    );
}

#[test]
fn narrowing_can_turn_a_distinct_reference_interval_into_a_tie() {
    let p = chart("bound=min(x),high=max(x)", true, "reject");
    let (a, b) = (1.0, 1.0 + 1e-12);
    let reference = both(&p["extrema"], &[json!(["a", b]), json!(["a", a])]);
    assert_eq!(reference.rows[0][1], a);
    assert_eq!(reference.rows[0][2], b);
    assert_eq!(reduction_word(a), Some(1.0_f32.to_bits()));
    assert_eq!(reduction_word(a), reduction_word(b));
}

#[test]
fn device_shader_only_merges_the_endpoints_needed_by_the_chart() {
    use viz_lang_compiler::Body;
    for (reducers, low, high) in [
        ("bound=min(x)", true, false),
        ("bound=max(x)", false, true),
        ("bound=mean(x)", false, false),
        ("bound=max(x),low=min(x)", true, true),
    ] {
        let p = chart(reducers, true, "reject");
        let Body::Chart(plot) = &p["extrema"].body else {
            panic!()
        };
        let shader = plot.summary.as_ref().unwrap().wgsl().unwrap();
        for (symbol, expression, expected) in [
            ("minimum_pair", "min(a.low, b.low)", low),
            ("maximum_pair", "max(a.high, b.high)", high),
        ] {
            assert_eq!(shader.contains(symbol), expected);
            assert_eq!(shader.contains(expression), expected);
        }
        assert!(!shader.contains("_PAIR__"));
    }
}
