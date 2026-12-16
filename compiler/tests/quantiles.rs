use serde_json::{Value, json};
use viz_lang_compiler::{
    editor::{FieldEdit, edit, fields},
    gpu_kernel, parse, prepare_table, render, verify, visual_graph,
};

fn chart(reducers: &str) -> String {
    format!(
        r#"chart distribution(species:String, petal:f64) {{
        missing drop;
        data rows |> group_by(species) |> summarize({reducers});
        scatter(group_index, low);
    }}"#
    )
}

fn summary(source: &str, rows: &[Value]) -> viz_lang_compiler::Table {
    let program = parse(source).unwrap();
    verify(&program).unwrap();
    prepare_table(&program["distribution"], rows).unwrap()
}

#[test]
fn explicit_quantiles_share_type7_interpolation_and_legacy_presets() {
    let source = chart(
        "low=quantile(petal,0), p10=quantile(petal,0.10), p25=quantile(petal,0.25),          a=q1(petal), b=median(petal), p50=quantile(petal,0.50), c=q3(petal),          p75=quantile(petal,0.75), p90=quantile(petal,0.90), high=quantile(petal,1)",
    );
    let rows = [
        json!(["a", 10.0]),
        json!(["a", 2.0]),
        json!(["a", 4.0]),
        json!(["a", 1.0]),
        json!(["a", null]),
        json!(["b", 3.0]),
        json!(["c", 7.0]),
        json!(["c", 7.0]),
    ];
    let table = summary(&source, &rows);
    assert_eq!(table.categories, ["a", "b", "c"]);
    assert_eq!(table.counts, [4, 1, 2]);
    assert_eq!(table.dropped, 1);
    let a = &table.rows[0];
    for (index, expected) in [
        (1, 1.0),
        (2, 1.3),
        (3, 1.75),
        (4, 1.75),
        (5, 3.0),
        (6, 3.0),
        (7, 5.5),
        (8, 5.5),
        (9, 8.2),
        (10, 10.0),
    ] {
        assert!((a[index].as_f64().unwrap() - expected).abs() < 1e-12);
    }
    assert!(table.rows[1][1..].iter().all(|v| v.as_f64() == Some(3.0)));
    assert!(table.rows[2][1..].iter().all(|v| v.as_f64() == Some(7.0)));
    assert!(summary(&source, &[]).rows.is_empty());
}

#[test]
fn extreme_finite_interpolation_stays_finite_and_preserves_endpoints() {
    let source = chart("low=quantile(petal,0), mid=quantile(petal,0.5), high=quantile(petal,1)");
    let max = f64::MAX;
    let predecessor = f64::from_bits(max.to_bits() - 1);
    let table = summary(
        &source,
        &[
            json!(["opposite", -max]),
            json!(["opposite", max]),
            json!(["positive", predecessor]),
            json!(["positive", max]),
        ],
    );
    assert_eq!(
        table.rows[0][1..]
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect::<Vec<_>>(),
        [-max, 0.0, max]
    );
    let mid = table.rows[1][2].as_f64().unwrap();
    assert!((predecessor..=max).contains(&mid));
}

#[test]
fn probability_and_measure_are_checked_and_gpu_is_explicitly_unavailable() {
    for probability in ["-0.1", "1.00001", "1e999", "NaN", "petal", "0.5 + 0.1", ""] {
        let source = chart(&format!("low=quantile(petal,{probability})"));
        assert!(parse(&source).is_err(), "{probability}");
    }
    let source = chart("low=quantile(petal,0.2)");
    let typed = parse(&source.replace("petal:f64", "petal:i64")).unwrap();
    assert_eq!(verify(&typed).unwrap_err().code, "E_SUMMARY");
    let requested = parse(&source.replace("missing drop;", "missing drop; compute gpu;")).unwrap();
    assert_eq!(verify(&requested).unwrap_err().code, "E_SUMMARY");
    let plain = parse(&source).unwrap();
    let checked = verify(&plain).unwrap();
    assert!(gpu_kernel(&plain, &checked.facts, "distribution").is_err());
}

#[test]
fn graph_and_editor_expose_probability_and_canonical_source() {
    let source = include_str!("../../viz/examples/percentiles.viz");
    let program = parse(source).unwrap();
    let checked = verify(&program).unwrap();
    assert_eq!(parse(&render(&program)).unwrap(), program);
    let iris =
        serde_json::from_str::<Vec<Value>>(include_str!("../../viz/examples/iris.json")).unwrap();
    let table = prepare_table(&program["percentiles"], &iris).unwrap();
    assert_eq!(table.categories, ["setosa", "versicolor", "virginica"]);
    assert_eq!(table.counts, [50, 50, 50]);
    for group in &table.rows {
        assert!(group[1].as_f64() <= group[2].as_f64());
        assert!(group[2].as_f64() <= group[3].as_f64());
    }
    let graph = visual_graph(&program, &checked.facts, "percentiles").unwrap();
    let metadata = &graph.nodes["summary/reducers/p10"].metadata;
    assert_eq!(metadata["statistic"], "quantile");
    assert_eq!(metadata["probability"], json!(0.10));
    assert_eq!(metadata["placement"], "cpu");
    assert_eq!(
        graph.nodes["summary/sorted/petal"].input_nodes,
        ["columns/petal", "summary/partition"]
    );
    for alias in ["p10", "p50", "p90"] {
        assert_eq!(
            graph.nodes[&format!("summary/reducers/{alias}")].input_nodes,
            ["summary/sorted/petal"]
        );
    }

    let field = fields(&program, &checked.facts, "percentiles")
        .unwrap()
        .into_iter()
        .find(|field| field.id == "summary/reducers/p10/probability")
        .unwrap();
    assert_eq!(field.control, "number");
    assert_eq!(
        json!(field.numeric),
        json!({"min":0.0,"max":1.0,"step":null})
    );
    let mut change = FieldEdit {
        id: field.id,
        hash: field.hash,
        value: json!(0.20),
    };
    let revised = edit(&program, &checked.facts, "percentiles", &[change.clone()]).unwrap();
    assert!(render(&revised).contains("p10 = quantile(petal, 0.2)"));
    verify(&revised).unwrap();
    change.value = json!(1.1);
    assert_eq!(
        edit(&program, &checked.facts, "percentiles", &[change])
            .unwrap_err()
            .code,
        "E_SUMMARY"
    );
}

#[test]
fn checked_type7_matches_legacy_rounding_and_signed_zero_through_table() {
    let probabilities = [0.0, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0];
    let source = chart(
        &probabilities
            .iter()
            .enumerate()
            .map(|(i, p)| {
                format!(
                    "{}=quantile(petal,{p})",
                    if i == 0 {
                        "low".into()
                    } else {
                        format!("q{i}")
                    }
                )
            })
            .collect::<Vec<_>>()
            .join(","),
    );
    let max = f64::MAX;
    let almost_max = f64::from_bits(max.to_bits() - 1);
    let subnormal = f64::from_bits(1);
    let groups = [
        vec![-0.0],
        vec![-0.0, -0.0],
        vec![-0.0, 0.0],
        vec![0.0, 0.0],
        vec![-max, -0.0],
        vec![-max, 0.0],
        vec![-subnormal, -0.0, 0.0, subnormal],
        vec![-max, max],
        vec![almost_max, max],
        vec![-max, -almost_max],
        vec![1.0, 1.0, 1.0, max],
    ];
    let rows = groups
        .iter()
        .enumerate()
        .flat_map(|(i, values)| {
            values
                .iter()
                .rev()
                .map(move |val| json!([i.to_string(), val]))
        })
        .collect::<Vec<_>>();
    let table = summary(&source, &rows);
    for (group, (sorted, row)) in groups.iter().zip(&table.rows).enumerate() {
        for (&probability, value) in probabilities.iter().zip(&row[1..]) {
            let rank = (sorted.len() - 1) as f64 * probability;
            let low = sorted[rank.floor() as usize];
            let high = sorted[rank.ceil() as usize];
            let t = rank.fract();
            let expected = if t == 0.0 {
                low
            } else if low.is_sign_negative() != high.is_sign_negative() {
                (low * (1.0 - t) + high * t).clamp(low, high)
            } else {
                (low + (high - low) * t).clamp(low, high)
            };
            assert_eq!(
                value.as_f64().unwrap().to_bits(),
                expected.to_bits(),
                "group {group}, p={probability}"
            );
        }
    }
}

#[test]
fn reference_data_identity_reaches_only_ordered_statistics() {
    use viz_lang_compiler::{Body, stdlib};
    let src = chart("low=quantile(petal,0.25), a=q1(petal), b=median(petal), c=q3(petal)");
    let checked = |source: &str| {
        let program = parse(source).unwrap();
        let report = verify(&program).unwrap();
        visual_graph(&program, &report.facts, "distribution").unwrap()
    };
    let graph = checked(&src);
    let data = &graph.dependency_groups.as_ref().unwrap().data;
    let symbol = "std::stats::type7_interpolate";
    let interpolation = &graph.nodes["summary/type7_interpolate"];
    let helper = stdlib::linked("stats", "type7_interpolate").unwrap();
    let helper_id = &verify(&helper).unwrap().facts["type7_interpolate"].id;
    assert_eq!(&data.definitions[symbol], helper_id);
    assert_eq!(&interpolation.metadata["definition_id"], helper_id);
    assert_eq!(
        interpolation.metadata["implementations"],
        json!(["checked_interpreter", "generated_rust"])
    );
    for alias in ["low", "a", "b", "c"] {
        let node = &graph.nodes[&format!("summary/reducers/{alias}")];
        assert!(node.dependencies.contains(&interpolation.id));
        assert_eq!(node.input_nodes, ["summary/sorted/petal"]);
    }
    assert!(
        checked(&chart("low=mean(petal)"))
            .dependency_groups
            .unwrap()
            .data
            .definitions
            .is_empty()
    );

    let shadow = checked(&format!(
        "fn type7_interpolate(a:f64,b:f64,t:f64,s:bool)->f64 {{ a }} {src}",
    ));
    assert_eq!(&shadow.dependency_groups.unwrap().data, data);
    let mut changed = helper;
    changed.get_mut("type7_interpolate").unwrap().body =
        Body::Fn(viz_lang_compiler::parse_expression("lower").unwrap());
    assert_ne!(
        verify(&changed).unwrap().facts["type7_interpolate"].id,
        *helper_id
    );
}

#[test]
fn interpolation_scalar_matches_wasm_and_rejects_invalid_arguments() {
    use std::process::Command;
    use viz_lang_compiler::{emit_scalar_wasm, run, stdlib};
    let helper = stdlib::linked("stats", "type7_interpolate").unwrap();
    let name = "type7_interpolate";
    let cases = [
        ([-f64::MAX, f64::MAX, 0.5], true, Some(0.0_f64)),
        ([-0.0, 0.0, 0.0], true, Some(-0.0)),
        ([-0.0, 0.0, 1.0], true, Some(0.0)),
        ([-0.0, -0.0, 0.5], false, Some(0.0)),
        ([-4.0, -0.0, 0.75], false, Some(-1.0)),
        ([-4.0, 0.0, 0.75], true, Some(-1.0)),
        ([2.0, 4.0, 0.75], false, Some(3.5)),
        ([-4.0, 4.0, 0.5], false, None),
        ([-4.0, -1.0, 0.5], true, None),
        ([4.0, 2.0, 0.5], false, None),
        ([2.0, 4.0, -0.1], false, None),
        ([2.0, 4.0, 1.1], false, None),
        ([2.0, f64::INFINITY, 0.5], false, None),
        ([2.0, 4.0, f64::NAN], false, None),
    ];
    let bits = |n: f64| format!("{:016x}", n.to_bits());
    let mut wasm_cases = Vec::new();
    for ([lower, upper, t], opposite, expected) in cases {
        let result = run(
            &helper,
            name,
            vec![json!(lower), json!(upper), json!(t), json!(opposite)],
        );
        if let Some(expected) = expected {
            assert_eq!(bits(result.unwrap().as_f64().unwrap()), bits(expected));
        } else {
            assert_eq!(
                result.unwrap_err().code,
                if [lower, upper, t].iter().all(|v| v.is_finite()) {
                    "E_REQUIRES"
                } else {
                    "E_ARG"
                }
            );
        }
        wasm_cases.push(([lower, upper, t].map(bits), opposite, expected.map(bits)));
    }
    let module = emit_scalar_wasm(&helper, &[name.into()]).unwrap();
    let module_hex = module
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let status = Command::new("node")
        .args(["-e", r#"
const bytes = Buffer.from(process.argv[1], "hex")
const {type7_interpolate: interpolate} = new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports
const view = new DataView(new ArrayBuffer(8))
const input = hex => { view.setBigUint64(0, BigInt("0x" + hex)); return view.getFloat64(0) }
for (const [args, sign, expected] of JSON.parse(process.argv[2])) {
  let result = null
  try {
    view.setFloat64(0, interpolate(...args.map(input), Number(sign)))
    result = view.getBigUint64(0).toString(16).padStart(16, "0")
  } catch (error) {
    if (!(error instanceof WebAssembly.RuntimeError)) throw error
  }
  if (result !== expected) throw Error(`type7(${args},${sign}): ${result} != ${expected}`)
}
"#, &module_hex, &serde_json::to_string(&wasm_cases).unwrap()])
        .status().unwrap();
    assert!(status.success());
}
