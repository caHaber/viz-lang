use std::time::Instant;
use viz_gpu::{Runtime, SelectionBox};
use viz_lang_compiler::{
    Body, GpuKernel, LinkedDistribution, LinkedEqualTail, LinkedRankBins, LinkedViewOptions,
    Program, gpu_kernel, link_layout, parse, parse_expression, verify,
};

const SURFACE: [u32; 2] = [256, 192];
const CAMERA: [f32; 2] = [0.6, 0.4];
const FULL: SelectionBox = SelectionBox {
    min: [0.0; 3],
    max: [1.0; 3],
};
const EMPTY: SelectionBox = SelectionBox {
    min: [2.0; 3],
    max: [3.0; 3],
};
const OPT: LinkedViewOptions = LinkedViewOptions {
    equal_tail: true,
    distribution: LinkedDistribution::Histogram,
};
const BAND: [f32; 4] = [0.25, 0.0, 0.75, 1.0];
const SLICE: [f32; 2] = [0.0, 0.5];

fn chart(bins: usize, z: &str) -> Program {
    parse(&format!(
        "chart cloud(x:f64,y:f64,z:f64) {{
             compute gpu; missing reject;
             link {{ projection z,y; histogram x, {bins}; }}
             scatter3d(x,y,{z});
         }}"
    ))
    .unwrap()
}
fn kernel(program: &Program) -> GpuKernel {
    gpu_kernel(program, &verify(program).unwrap().facts, "cloud").unwrap()
}

fn fixture(rows: usize) -> Vec<u32> {
    (0..rows)
        .flat_map(|row| {
            let x = (row % 129) as f32 / 128.0;
            [x, 0.5, 1.0 - x].map(f32::to_bits)
        })
        .collect()
}

// Independent order statistic: sort per-row bin indices and index the
// nearest rank directly. This never uses the GPU histogram or prefix.
fn oracle(rows: usize, bins: usize, indices: std::ops::RangeInclusive<usize>) -> LinkedRankBins {
    let mut values = (0..rows)
        .map(|row| row % 129)
        .filter(|x| indices.contains(x))
        .map(|x| (x * bins / 128).min(bins - 1) as u32)
        .collect::<Vec<_>>();
    values.sort_unstable();
    let rank = |n: usize| {
        let rank = (values.len() * n).div_ceil(10);
        rank.checked_sub(1).map(|i| values[i])
    };
    LinkedRankBins {
        count: values.len() as u32,
        p10: rank(1),
        p50: rank(5),
        p90: rank(9),
    }
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn equal_tail_has_exact_order_ranks_and_optional_gpu_markers() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let foreign = pollster::block_on(Runtime::new()).unwrap();
    let rows = 515;
    let words = fixture(rows);
    let none = oracle(0, 4, 0..=128);
    let singleton = chart(5, "z");
    let singleton_kernel = kernel(&singleton);
    let one = [0.5f32; 3].map(f32::to_bits);
    let one_plan = singleton_kernel
        .plan(&singleton["cloud"], &one, 0, true)
        .unwrap();
    let one_projection = runtime
        .dispatch_linked_projection(&singleton_kernel, &one_plan, &one)
        .unwrap();
    let one_surface = runtime
        .render_linked_plan_with_options(one_projection.resident(), &one_plan, SURFACE, CAMERA, OPT)
        .unwrap();
    let tied = LinkedRankBins {
        count: 1,
        p10: Some(2),
        p50: Some(2),
        p90: Some(2),
    };
    assert_eq!(
        runtime.inspect_linked_equal_tail(&one_surface).unwrap(),
        LinkedEqualTail {
            all: tied,
            selected: tied
        }
    );
    for bins in [5, 128] {
        let program = chart(bins, "z");
        let kernel = kernel(&program);
        let plan = kernel.plan(&program["cloud"], &words, 0, true).unwrap();
        let projection = runtime
            .dispatch_linked_projection(&kernel, &plan, &words)
            .unwrap();
        let plain = runtime
            .render_linked_plan(projection.resident(), &plan, SURFACE, CAMERA)
            .unwrap();
        let marked = runtime
            .render_linked_plan_with_options(projection.resident(), &plan, SURFACE, CAMERA, OPT)
            .unwrap();
        assert!(plain.equal_tail_recipe().is_none());
        assert!(runtime.inspect_linked_equal_tail(&plain).is_err());
        assert!(foreign.inspect_linked_equal_tail(&marked).is_err());
        assert_eq!(marked.equal_tail_recipe().unwrap().summary_bytes, 32);
        for surface in [&plain, &marked] {
            runtime.set_linked_selection(surface, BAND, SLICE).unwrap();
        }
        let expected = LinkedEqualTail {
            all: oracle(rows, bins, 0..=128),
            selected: oracle(rows, bins, 32..=64),
        };
        assert_eq!(
            runtime.inspect_linked_equal_tail(&marked).unwrap(),
            expected
        );
        assert_eq!(
            runtime.linked_histogram(&marked).unwrap(),
            runtime.linked_histogram(&plain).unwrap()
        );
        let unmarked = runtime.read_linked_rgba(&plain).unwrap();
        let image = runtime.read_linked_rgba(&marked).unwrap();
        let [x, y, w, h] = link_layout(SURFACE[0] as f32, SURFACE[1] as f32)
            .unwrap()
            .histogram;
        assert!((y as usize..(y + h) as usize).any(|row| {
            let at = row * SURFACE[0] as usize * 4;
            let pixels = at + x as usize * 4..at + (x + w) as usize * 4;
            unmarked[pixels.clone()] != image[pixels]
        }));
        runtime.set_linked_camera(&marked, [1.1, 0.45]).unwrap();
        assert_eq!(
            runtime.inspect_linked_equal_tail(&marked).unwrap(),
            expected
        );
        runtime
            .set_linked_brush(&marked, [0.0, 0.0, 1.0, 0.25])
            .unwrap();
        assert_eq!(
            runtime.inspect_linked_equal_tail(&marked).unwrap(),
            LinkedEqualTail {
                all: expected.all,
                selected: none
            }
        );

        let direct = runtime
            .prepare_linked_compaction(&projection, SURFACE, CAMERA)
            .unwrap();
        let mut compaction = runtime
            .prepare_linked_compaction_with_options(&projection, SURFACE, CAMERA, OPT)
            .unwrap();
        let p = compaction.plan();
        assert_eq!(p.equal_tail_bytes, 32);
        assert_eq!(
            p.peak_resident_bytes,
            direct.plan().peak_resident_bytes + 32
        );
        assert_eq!(p.automatic_readback_bytes, 0);
        assert!(
            p.stages()
                .any(|stage| stage == "reduce linked equal-tail rank bins")
        );
        for cut in [FULL, EMPTY, FULL] {
            runtime
                .select_linked_compaction(&mut compaction, cut)
                .unwrap();
            let surface = compaction.surface().unwrap();
            runtime.set_linked_selection(surface, BAND, SLICE).unwrap();
            let expected = if cut.min == FULL.min {
                expected
            } else {
                LinkedEqualTail {
                    all: none,
                    selected: none,
                }
            };
            assert_eq!(
                runtime.inspect_linked_equal_tail(surface).unwrap(),
                expected
            );
        }
        let mut edited = program.clone();
        edited.get_mut("linked_bin").unwrap().body = Body::Kernel(
            parse_expression("fmin(floor((1.0 - value) * bins), bins - 1.0)").unwrap(),
        );
        let changed = self::kernel(&edited);
        let edit_plan = changed.plan(&edited["cloud"], &words, 0, true).unwrap();
        let edit_projection = runtime
            .dispatch_linked_projection(&changed, &edit_plan, &words)
            .unwrap();
        assert!(
            runtime
                .render_linked_plan_with_options(
                    edit_projection.resident(),
                    &edit_plan,
                    SURFACE,
                    CAMERA,
                    OPT
                )
                .is_err()
        );
        assert!(
            runtime
                .prepare_linked_compaction_with_options(&edit_projection, SURFACE, CAMERA, OPT)
                .is_err()
        );
        assert!(
            runtime
                .render_linked_plan(edit_projection.resident(), &edit_plan, SURFACE, CAMERA)
                .is_ok()
        );
    }
    let program = chart(128, "sqrt(z)");
    let kernel = kernel(&program);
    let words = [0.0f32, 0.0, -1.0, 1.0, 1.0, 1.0].map(f32::to_bits);
    let plan = kernel.plan(&program["cloud"], &words, 0, true).unwrap();
    let projection = runtime
        .dispatch_linked_projection(&kernel, &plan, &words)
        .unwrap();
    let mut graph = runtime
        .prepare_linked_compaction_with_options(&projection, SURFACE, CAMERA, OPT)
        .unwrap();
    runtime.select_linked_compaction(&mut graph, FULL).unwrap();
    assert_eq!(
        runtime
            .inspect_linked_compaction(&graph)
            .unwrap()
            .projection_errors,
        1
    );
    assert_eq!(
        runtime
            .inspect_linked_equal_tail(graph.surface().unwrap())
            .unwrap(),
        LinkedEqualTail {
            all: none,
            selected: none
        }
    );
}

#[test]
#[ignore = "requires an idle native WebGPU adapter for paired timing"]
fn measure_equal_tail_brush_updates() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let program = chart(128, "z");
    let kernel = kernel(&program);
    for rows in [66_048, 1_048_576] {
        let words = fixture(rows);
        let plan = kernel.plan(&program["cloud"], &words, 0, true).unwrap();
        let projection = runtime
            .dispatch_linked_projection(&kernel, &plan, &words)
            .unwrap();
        let mut history = runtime
            .prepare_linked_compaction(&projection, SURFACE, CAMERA)
            .unwrap();
        let mut summary = runtime
            .prepare_linked_compaction_with_options(&projection, SURFACE, CAMERA, OPT)
            .unwrap();
        for graph in [&mut history, &mut summary] {
            runtime.select_linked_compaction(graph, FULL).unwrap();
        }
        runtime.wait().unwrap();
        let surfaces = [history.surface().unwrap(), summary.surface().unwrap()];
        let mut timing = [Vec::new(), Vec::new()];
        for trial in 0..10 {
            let last = if trial % 2 == 0 { [0.0, 0.25] } else { SLICE };
            for order in 0..2 {
                let i = (trial + order) % 2;
                let began = Instant::now();
                runtime
                    .set_linked_selection(surfaces[i], BAND, last)
                    .unwrap();
                runtime.wait().unwrap();
                if trial >= 2 {
                    timing[i].push(began.elapsed().as_secs_f64() * 1000.0);
                }
            }
        }
        let exact = runtime.inspect_linked_equal_tail(surfaces[1]).unwrap();
        assert_eq!(
            exact,
            LinkedEqualTail {
                all: oracle(rows, 128, 0..=128),
                selected: oracle(rows, 128, 32..=64)
            }
        );
        for (label, samples) in ["histogram", "equal-tail overlay"]
            .into_iter()
            .zip(&mut timing)
        {
            samples.sort_by(f64::total_cmp);
            let p50 = (samples[3] + samples[4]) / 2.0;
            eprintln!(
                "{:?}, {rows} rows, {label}: 8 samples median {p50:.3} ms, max {:.3} ms",
                runtime.adapter.name, samples[7]
            );
        }
    }
}
