use serde_json::{Value, json};
use viz_lang_compiler::{
    Body, CompiledSummary, Def, Program, Table, decode_table, parse, parse_expression,
    prepare_table, stdlib, verify, visual_graph,
};

const SD: &str = "std::stats::sample_sd_from_norm";
const SE: &str = "std::stats::sample_se_from_norm";

fn chart(reducers: &str, gpu: bool) -> Program {
    let target = if gpu { "compute gpu;" } else { "" };
    let program = parse(&format!(
        "chart deviation(g:i64,x:f64) {{
           missing reject; {target}
           data rows |> group_by(g) |> summarize({reducers});
           line(group_index,spread);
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
    assert_eq!(generated.counts, reference.counts);
    assert_eq!(generated.retained, reference.retained);
    generated
}

fn pair(values: &[f64]) -> Vec<Value> {
    values.iter().map(|v| json!([0, v])).collect()
}

#[test]
fn representable_sample_error_survives_an_unrepresentable_deviation_or_norm() {
    let max = f64::MAX;
    let se = chart("spread=se(x)", false);
    let sd = chart("spread=sd(x)", false);
    assert_eq!(both(&se["deviation"], &pair(&[-max, max])).rows[0][1], max);
    for summarize in [prepare_table, viz_runtime::prepare_table] {
        let error = summarize(&sd["deviation"], &pair(&[-max, max])).unwrap_err();
        assert_eq!(error.code, "E_SUMMARY");
        assert_eq!(error.details.unwrap()["statistic"], "spread");
    }
    let both_reducers = chart("spread=sd(x),error=se(x)", false);
    let wide = 1.2e308;
    let answer = both(
        &both_reducers["deviation"],
        &pair(&[-wide, wide, -wide, wide]),
    );
    let actual = answer.rows[0][1].as_f64().unwrap();
    let expected = 2.0 * (wide / 3.0_f64.sqrt());
    assert!((actual / expected - 1.0).abs() < 3e-16);
    assert!((answer.rows[0][2].as_f64().unwrap() / (expected / 2.0) - 1.0).abs() < 3e-16);

    let prev = f64::from_bits(max.to_bits() - 1);
    let near = both(&both_reducers["deviation"], &pair(&[max, prev]));
    let half = (max - prev) / 2.0;
    assert_eq!(near.rows[0][2].as_f64().unwrap(), half);
    assert_eq!(near.rows[0][1].as_f64().unwrap(), half * 2.0_f64.sqrt());

    let offset = 10_000_000_000_000_000.0;
    let near = both(&both_reducers["deviation"], &pair(&[offset, offset + 2.0]));
    assert_eq!(near.rows[0][1], 2.0_f64.sqrt());
    assert_eq!(near.rows[0][2], 1.0);
    for value in [max, -max, 0.1, -0.0, f64::from_bits(1), -f64::from_bits(1)] {
        let one = both(&both_reducers["deviation"], &pair(&[value; 7]));
        assert_eq!(one.rows[0][1].as_f64().unwrap().to_bits(), 0);
        assert_eq!(one.rows[0][2].as_f64().unwrap().to_bits(), 0);
    }
}

/// Room for exact comparison of the small signed integer numerators. The
/// threshold 4V = (2k+1)^2D is the tie between k and k+1 ticks.
fn rounded_ticks(values: &[i64], se: bool) -> u64 {
    let n = values.len() as i64;
    let sum = values.iter().sum::<i64>();
    let squares = values.iter().map(|v| v * v).sum::<i64>();
    let numerator = n * squares - sum * sum;
    let denominator = n * (n - 1) * if se { n } else { 1 };
    let floor = (0..)
        .take_while(|k| k * k * denominator <= numerator)
        .last()
        .unwrap();
    let midpoint = (2 * floor + 1).pow(2) * denominator;
    let rounded = floor
        + i64::from(4 * numerator > midpoint || (4 * numerator == midpoint && floor % 2 != 0));
    rounded as u64
}

#[test]
fn small_subnormal_variances_match_an_exact_integer_oracle() {
    let program = chart("spread=sd(x),error=se(x)", false);
    let mut rows = Vec::new();
    let mut expected = Vec::new();
    for n in 2..=4 {
        for mut code in 0..9_i64.pow(n) {
            let samples = (0..n)
                .map(|_| {
                    let tick = code % 9 - 4;
                    code /= 9;
                    tick
                })
                .collect::<Vec<_>>();
            let group = expected.len() as i64;
            expected.push([
                rounded_ticks(&samples, false),
                rounded_ticks(&samples, true),
            ]);
            rows.extend(samples.into_iter().map(|ticks| {
                let value = f64::from_bits(ticks.unsigned_abs()).copysign(ticks as f64);
                json!([group, value])
            }));
        }
    }
    let result = both(&program["deviation"], &rows);
    for (i, (actual, expected)) in result.rows.iter().zip(expected).enumerate() {
        assert_eq!(
            [
                actual[1].as_f64().unwrap().to_bits(),
                actual[2].as_f64().unwrap().to_bits()
            ],
            expected,
            "group {i}"
        );
    }
}

#[test]
fn ordinary_group_results_keep_the_previous_hypot_order() {
    let program = chart("spread=sd(x),error=se(x)", false);
    for values in [
        vec![1.0, 3.0],
        vec![7.0, 3.0, -17.0, 10.0, 3.0, -2.0],
        vec![0.1, 0.2, 0.8, -0.5],
    ] {
        let n = values.len() as f64;
        let mut total: f64 = 0.0;
        let mut correction = 0.0;
        for &value in &values {
            let next = total + value;
            correction += if total.abs() >= value.abs() {
                (total - next) + value
            } else {
                (value - next) + total
            };
            total = next;
        }
        let mean = (total + correction) / n;
        let norm = values.iter().fold(0_f64, |a, v| a.hypot(v - mean));
        let sd = norm / (n - 1.0).sqrt();
        let expected = [sd, (sd / n.sqrt())].map(f64::to_bits);
        let table = both(&program["deviation"], &pair(&values));
        assert_eq!(
            [
                table.rows[0][1].as_f64().unwrap().to_bits(),
                table.rows[0][2].as_f64().unwrap().to_bits()
            ],
            expected
        );
    }
}

#[test]
fn reference_graph_binds_only_the_selected_deviation_definitions() {
    for (reducers, deps) in [
        ("spread=mean(x)", vec![]),
        ("spread=sd(x)", vec![SD]),
        ("spread=se(x)", vec![SE]),
        ("spread=sd(x),error=se(x)", vec![SD, SE]),
    ] {
        let p = chart(reducers, true);
        let graph = visual_graph(&p, &verify(&p).unwrap().facts, "deviation").unwrap();
        let groups = graph.dependency_groups.unwrap();
        let helpers = groups
            .data
            .definitions
            .keys()
            .map(String::as_str)
            .collect::<Vec<_>>();
        assert_eq!(helpers, deps);
        for name in deps {
            let id = format!("summary/{}", name.rsplit("::").next().unwrap());
            assert_eq!(graph.nodes[&id].metadata["placement"], "cpu");
            assert_eq!(
                graph.nodes[&id].metadata["implementation"],
                "viz-lang:reference-deviation@1"
            );
            assert_eq!(
                graph.nodes[&id].metadata["definition_id"],
                groups.data.definitions[name]
            );
            assert!(
                !groups
                    .eligible_device
                    .dependencies
                    .definitions
                    .contains_key(name)
            );
            assert!(
                !groups
                    .eligible_device
                    .dependencies
                    .upstream_nodes
                    .contains(&id)
            );
            assert!(
                graph
                    .nodes
                    .values()
                    .any(|node| node.id.starts_with("summary/reducers/")
                        && node.dependencies.contains(&id))
            );
        }
    }
    let mut se = stdlib::linked("stats", "sample_se_from_norm").unwrap();
    let original = verify(&se).unwrap().facts;
    se.get_mut("standard_error").unwrap().body =
        Body::Kernel(parse_expression("0.5 * spread / sqrt(n)").unwrap());
    let changed = verify(&se).unwrap().facts;
    assert_ne!(
        changed["sample_se_from_norm"].id,
        original["sample_se_from_norm"].id
    );
    assert_eq!(
        changed["sample_sd_from_norm"].id,
        original["sample_sd_from_norm"].id
    );
}

#[test]
fn generated_helper_guards_stale_ids_and_unusable_outputs_before_table_mutation() {
    let p = chart("spread=sd(x)", false);
    let def = &p["deviation"];
    let Body::Chart(plot) = &def.body else {
        panic!("chart")
    };
    let ids = stdlib::reference_data_helpers(plot).unwrap();
    let raw = decode_table(def, &pair(&[1.0, 3.0])).unwrap();
    let compiled = CompiledSummary {
        type7: ("unrequested", |_, _, _, _| panic!("unexpected quantile")),
        sample_sd: ("stale", |_, _, _| panic!("unexpected stale SD invocation")),
        sample_se: ("unrequested", |_, _, _| panic!("unexpected SE invocation")),
    };
    let mut table = raw.clone();
    assert_eq!(
        table
            .summarize_with_compiled(def, &compiled)
            .unwrap_err()
            .code,
        "E_SUMMARY"
    );
    assert_eq!(table.rows, raw.rows);
    let compiled = CompiledSummary {
        sample_sd: (&ids[SD], |_, _, _| -1.0),
        ..compiled
    };
    assert_eq!(
        table
            .summarize_with_compiled(def, &compiled)
            .unwrap_err()
            .code,
        "E_SUMMARY"
    );
    assert_eq!(table.rows, raw.rows);
    let compiled = CompiledSummary {
        sample_sd: (&ids[SD], |norm, n, _| norm / (n - 1.0).sqrt()),
        ..compiled
    };
    table.summarize_with_compiled(def, &compiled).unwrap();
    assert_eq!(table.rows[0][1], 2.0_f64.sqrt());
    let singleton = viz_runtime::prepare_table(def, &pair(&[1.0])).unwrap_err();
    assert_eq!(singleton.code, "E_SUMMARY");
    assert!(singleton.message.contains("two or more"));
}
