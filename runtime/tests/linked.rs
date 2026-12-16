use viz_gpu::Runtime;
use viz_lang_compiler::{gpu_kernel, parse, verify};

#[test]
#[ignore = "requires a working wgpu adapter; run with --include-ignored"]
fn resident_linked_brush_updates_gpu_selection_and_pixels() {
    let source = "use std::charts::braid;";
    let program = parse(source).unwrap();
    let report = verify(&program).unwrap();
    let def = &program["braid"];
    let kernel = gpu_kernel(&program, &report.facts, "braid").unwrap();
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let (nt, ns) = (72usize, 24usize);
    let mut words = Vec::with_capacity(nt * ns * 3);
    for strand in 0..ns {
        for t in 0..nt {
            words.extend([
                t as f32 / (nt - 1) as f32,
                strand as f32 / (ns - 1) as f32,
                0.25,
            ]);
        }
    }
    let bits = words.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    let plan = kernel.plan(def, &bits, 0, true).unwrap();
    let resident = runtime.dispatch(&kernel, &bits, None).unwrap();
    assert!(
        runtime
            .render_plan(&resident, &plan, [960, 640], [0.7, 0.5])
            .is_err()
    );
    let surface = runtime
        .render_linked_plan(&resident, &plan, [960, 640], [0.7, 0.5])
        .unwrap();
    assert!(!surface.pipeline_reused);
    let second = runtime
        .render_linked_plan(&resident, &plan, [320, 240], [0., 0.])
        .unwrap();
    assert!(second.pipeline_reused);
    let whole = runtime.linked_stats(&surface).unwrap();
    assert_eq!(whole[0], nt as u32 * ns as u32);
    assert_eq!(whole[1], whole[0]);
    let before = runtime.read_linked_rgba(&surface).unwrap();
    runtime
        .set_linked_brush(&surface, [0.0, 0.0, 0.45, 0.45])
        .unwrap();
    let selected = runtime.linked_stats(&surface).unwrap();
    assert!(selected[1] > 0 && selected[1] < whole[0]);
    let after = runtime.read_linked_rgba(&surface).unwrap();
    assert_ne!(before, after);
    assert_eq!(runtime.linked_stats(&second).unwrap(), whole);
    let bins = runtime.linked_histogram(&surface).unwrap();
    assert!(
        runtime
            .set_linked_camera(&surface, [f32::NAN, 0.0])
            .is_err()
    );
    runtime.set_linked_camera(&surface, [1.25, 0.08]).unwrap();
    assert_eq!(runtime.linked_histogram(&surface).unwrap(), bins);
    assert_ne!(runtime.read_linked_rgba(&surface).unwrap(), after);
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn resident_bin_and_joint_selection_match_the_checked_program() {
    use serde_json::json;
    use viz_lang_compiler::{render, run};
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    eprintln!("linked fixture adapter: {:?}", runtime.adapter);
    for bins in [4, 5, 128] {
        let src = format!(
            "chart cloud(a:f64,b:f64,c:f64) {{
            compute gpu; missing reject;
            link {{ projection z,y; histogram x, {bins}; }}
            rows |> filter(a <= 1.0) |> scatter3d(a,b,c);
        }}"
        );
        let p = parse(&src).unwrap();
        let explicit = render(&p);
        for custom in [false, true] {
            let mut program = parse(&explicit).unwrap();
            if custom {
                use viz_lang_compiler::{Body, parse_expression};
                program.get_mut("linked_bin").unwrap().body = Body::Kernel(
                    parse_expression("fmin(floor(value * bins) + 1.0, bins - 1.0)").unwrap(),
                );
                program.get_mut("linked_selected").unwrap().body=Body::Fn(parse_expression("x >= left && y >= bottom && x <= right && y <= top && z >= low && z < high").unwrap());
            }
            let report = verify(&program).unwrap();
            let kernel = gpu_kernel(&program, &report.facts, "cloud").unwrap();
            // A constant y normalizes to 0.5. Include every binary histogram
            // boundary, repeat across workgroups, then add a masked outlier.
            let values: Vec<_> = (0..=128).map(|i| i as f32 / 128.).collect();
            let words: Vec<_> = values
                .iter()
                .flat_map(|&x| [x, 7., 1. - x])
                .chain([2., 100., 101.])
                .map(f32::to_bits)
                .collect();
            let plan = kernel.plan(&program["cloud"], &words, 0, true).unwrap();
            assert_eq!((plan.transfers.readback, plan.transfers.metadata), (0, 0));
            let resident = runtime.dispatch(&kernel, &words, None).unwrap();
            let surface = runtime
                .render_linked_plan(&resident, &plan, [320, 240], [0., 0.])
                .unwrap();
            // Alternating helper bodies must invalidate the device's last program.
            assert!(!surface.pipeline_reused);
            for (brush, slice) in [
                ([0., 0., 1., 1.], [0., 1.]),
                ([0.25, 0.5, 0.75, 0.5], [0.25, 0.5]),
                ([0., 0., 0.25, 0.25], [0., 1.]),
                ([0., 0., 1., 1.], [0.5, 0.5]),
            ] {
                runtime
                    .set_linked_selection(&surface, brush, slice)
                    .unwrap();
                runtime.wait().unwrap();
                let mut expected = vec![0_u32; 4 + 2 * bins];
                for &x in &values {
                    let bin = run(&program, "linked_bin", vec![json!(x), json!(bins)])
                        .unwrap()
                        .as_f64()
                        .unwrap() as usize;
                    let args = [1. - x, 0.5, x]
                        .into_iter()
                        .chain(brush)
                        .chain(slice)
                        .map(|v| json!(v))
                        .collect();
                    let selected = run(&program, "linked_selected", args)
                        .unwrap()
                        .as_bool()
                        .unwrap();
                    expected[0] += 1;
                    expected[4 + bin] += 1;
                    expected[2] = expected[2].max(expected[4 + bin]);
                    if selected {
                        expected[1] += 1;
                        expected[4 + bins + bin] += 1;
                    }
                }
                assert_eq!(
                    runtime.linked_histogram(&surface).unwrap(),
                    expected,
                    "{bins} bins, custom {custom}, {brush:?}, {slice:?}"
                );
                assert_eq!(runtime.linked_stats(&surface).unwrap(), expected[..2]);
            }
            for slice in [[f32::NAN, 1.], [0., f32::INFINITY], [0.8, 0.2], [-1., 0.]] {
                assert!(
                    runtime
                        .set_linked_selection(&surface, [0., 0., 1., 1.], slice)
                        .is_err()
                );
            }
        }
    }
}
