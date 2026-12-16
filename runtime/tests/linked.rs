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
}
