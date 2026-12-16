use std::collections::BTreeMap;
use viz_lang_compiler::{
    Body, CHECKER, Precision, Stage, gpu_kernel, gpu_lowering_policy_id, hash, lower_gpu,
    lower_integer_gpu, parse, run, stdlib, verify, visual_graph,
};

#[test]
fn checked_route_preserves_shader_stage_guards_and_precision() {
    let program = parse(
        r#"
        kernel integers(x:i64) -> i64 { x }
        kernel floats(x:f64) -> f64 { x }
        chart exact(x:i64,y:i64) { missing reject; scatter(to_float(x),to_float(y)); }
        chart approx(x:f64,y:f64) { compute gpu; missing reject; scatter(x,y); }
        chart reference(x:f64,y:f64) { missing reject; line(x,y); }
        chart interaction(x:i64,y:i64) {
            missing reject; interact select; scatter(to_float(x),to_float(y));
        }
        chart reduced(g:String,x:f64) {
            compute gpu; missing reject;
            data rows |> group_by(g) |> summarize(a=min(x)); scatter(group_index,a);
        }
        fn plain(x:f64) -> f64 { x }
        "#,
    )
    .unwrap();
    let report = verify(&program).unwrap();

    for (name, stage, precision, obligations) in [
        ("integers", Stage::Map, Precision::I32, vec!["integers"]),
        ("floats", Stage::Map, Precision::F32, vec![]),
        ("exact", Stage::Project, Precision::I32, vec![]),
        ("approx", Stage::Project, Precision::F32, vec![]),
    ] {
        let gpu = gpu_kernel(&program, &report.facts, name).unwrap();
        assert_eq!(gpu.stage, stage);
        assert_eq!(gpu.precision, precision);
        let direct = match precision {
            Precision::I32 => lower_integer_gpu(&program, name),
            Precision::F32 => lower_gpu(&program, name),
        };
        assert_eq!(gpu.wgsl, direct.unwrap());
        assert_eq!(
            gpu.obligations
                .iter()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            obligations
        );
        assert_eq!(gpu.chart_id, report.facts[name].id);
    }
    let reduced = gpu_kernel(&program, &report.facts, "reduced").unwrap();
    let Body::Chart(plot) = &program["reduced"].body else {
        unreachable!()
    };
    assert_eq!(reduced.stage, Stage::Reduce);
    assert_eq!(reduced.precision, Precision::F32);
    assert_eq!(reduced.wgsl, plot.summary.as_ref().unwrap().wgsl().unwrap());
    assert!(reduced.obligations.is_empty());
    for (name, error, detail) in [
        (
            "reference",
            "E_GPU_PRECISION",
            "unless the chart requests compute gpu",
        ),
        (
            "interaction",
            "E_GPU_PRECISION",
            "materialized reference path",
        ),
        ("plain", "E_CHART", "expected a chart or kernel"),
    ] {
        let diagnostic = gpu_kernel(&program, &report.facts, name).unwrap_err();
        assert_eq!(diagnostic.code, error);
        assert!(diagnostic.message.contains(detail));
    }
}

#[test]
fn policy_identity_is_visible_on_the_device_lane_only() {
    let name = "gpu_lowering";
    let policy = stdlib::linked("compiler", name).unwrap();
    let id = gpu_lowering_policy_id().unwrap();
    assert_eq!(verify(&policy).unwrap().facts[name].id, id);
    for class in [i64::MIN, -1, 3, i64::MAX] {
        let args = vec![
            class.into(),
            false.into(),
            false.into(),
            false.into(),
            false.into(),
        ];
        assert_eq!(run(&policy, name, args).unwrap_err().code, "E_REQUIRES");
    }
    let program = parse(
        "kernel mapped(x:f64)->f64{x}
         chart cpu(x:f64,y:f64){missing reject; line(x,y);}
         fn untouched(x:f64)->f64{x}",
    )
    .unwrap();
    let report = verify(&program).unwrap();
    assert_eq!(
        report.portability["gpu:mapped"],
        hash(&(
            "gpu-portability",
            &*CHECKER,
            cfg!(target_arch = "wasm32"),
            "mapped",
            &report.facts["mapped"].id,
            id,
            BTreeMap::<String, String>::new(),
        ))
    );
    for definition in ["mapped", "cpu", "untouched"] {
        let graph = visual_graph(&program, &report.facts, definition).unwrap();
        assert_eq!(graph.root, report.facts[definition].id);
        let groups = graph.dependency_groups.unwrap();
        let key = "std::compiler::gpu_lowering";
        for group in [groups.data, groups.layout, groups.presentation] {
            assert!(!group.definitions.contains_key(key));
        }
        match definition {
            "mapped" => {
                assert_eq!(
                    graph.nodes["backend/kernel"].metadata["lowering_policy_id"],
                    id
                );
                assert_eq!(groups.eligible_device.dependencies.definitions[key], id);
                assert!(groups.eligible_device.eligible);
            }
            "cpu" => {
                assert_eq!(groups.eligible_device.dependencies.definitions[key], id);
                assert!(!groups.eligible_device.eligible);
            }
            _ => assert!(
                !groups
                    .eligible_device
                    .dependencies
                    .definitions
                    .contains_key(key)
            ),
        }
    }
}

#[test]
#[ignore = "requires a local z3 executable"]
fn policy_range_proof_and_counterexample() {
    use viz_lang_compiler::prove::prove;
    let name = "gpu_lowering";
    let program = parse("use std::compiler::gpu_lowering;").unwrap();
    let proof = prove(&program, name).unwrap();
    assert_eq!(proof["status"], "proved");
    assert_eq!(proof["id"], gpu_lowering_policy_id().unwrap());
    assert_eq!(proof["postconditions"], 1);

    let broken = parse(&include_str!("../std/compiler.viz").replace("{ 7 }", "{ 8 }")).unwrap();
    let error = prove(&broken, name).unwrap_err();
    assert_eq!(error.code, "E_COUNTEREXAMPLE");
    let args = error.details.unwrap()["arguments"].clone();
    assert_eq!(args[0], 2);
    assert_eq!(args[1], false);
    assert_eq!(args[2], true);
    assert_eq!(args[3], true);
}
