use std::time::Instant;
use viz_gpu::{Runtime, SelectionBox};
use viz_lang_compiler::{Program, gpu_kernel, parse, verify};

const SOURCE: &str = "chart cloud(x:f64,y:f64,z:f64) {
    compute gpu; missing reject;
    link { projection x,y; histogram z,128; }
    scatter3d(x,y,z);
}";
const SIZE: [u32; 2] = [256, 192];
const ANGLES: [f32; 2] = [0.6, 0.4];

fn fixture(rows: usize) -> Vec<u32> {
    (0..rows)
        .flat_map(|row| {
            let x = (row % 129) as f32 / 128.0;
            [x, 0.5, 1.0 - x].map(f32::to_bits)
        })
        .collect()
}

fn chart() -> Program {
    parse(SOURCE).unwrap()
}

#[test]
#[ignore = "requires an idle native WebGPU adapter for paired timing"]
fn measure_linked_brush_workloads() {
    const SAMPLES: usize = 8;
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let program = chart();
    let checked = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &checked.facts, "cloud").unwrap();
    for rows in [66_048, 1_048_576] {
        let words = fixture(rows);
        let plan = kernel.plan(&program["cloud"], &words, 0, true).unwrap();
        let projection = runtime
            .dispatch_linked_projection(&kernel, &plan, &words)
            .unwrap();
        let mut graph = runtime
            .prepare_linked_compaction(&projection, SIZE, ANGLES)
            .unwrap();
        runtime
            .select_linked_compaction(
                &mut graph,
                SelectionBox {
                    min: [0.0; 3],
                    max: [1.0; 3],
                },
            )
            .unwrap();
        runtime.wait().unwrap();
        let surface = graph.surface().unwrap();
        let modes = [
            ("narrow", [0.125, 0.0, 0.25, 1.0], [0.25, 0.0, 0.375, 1.0]),
            ("broad", [0.125, 0.0, 0.875, 1.0], [0.25, 0.0, 1.0, 1.0]),
            ("all", [0.0, 0.0, 1.0, 1.0], [0.0, 0.5, 1.0, 0.5]),
            ("none", [0.0, 0.0, 1.0, 0.25], [0.0, 0.75, 1.0, 1.0]),
        ];
        let mut elapsed: [Vec<f64>; 4] = Default::default();
        for step in 0..SAMPLES + 2 {
            for order in 0..modes.len() {
                let mode = (order + step) % modes.len();
                let (_, a, b) = modes[mode];
                let brush = if step % 2 == 0 { a } else { b };
                let began = Instant::now();
                runtime.set_linked_brush(surface, brush).unwrap();
                runtime.wait().unwrap();
                if step >= 2 {
                    elapsed[mode].push(began.elapsed().as_secs_f64() * 1_000.0);
                }
            }
        }
        // Check the cleared and rebuilt selected populations after timing.
        for (name, _, brush) in modes {
            runtime.set_linked_brush(surface, brush).unwrap();
            let expected = (0..rows)
                .filter(|row| {
                    let x = (row % 129) as f32 / 128.0;
                    (brush[0]..=brush[2]).contains(&x) && (brush[1]..=brush[3]).contains(&0.5)
                })
                .count();
            assert_eq!(
                runtime.linked_stats(surface).unwrap(),
                [rows as u32, expected as u32],
                "{name}"
            );
        }
        for ((name, _, _), values) in modes.into_iter().zip(&mut elapsed) {
            values.sort_by(f64::total_cmp);
            let p50 = (values[SAMPLES / 2 - 1] + values[SAMPLES / 2]) / 2.0;
            eprintln!(
                "{:?}, {rows} rows, {name}: {SAMPLES} samples median {p50:.3} ms, max {:.3} ms",
                runtime.adapter.name,
                values[SAMPLES - 1],
            );
        }
    }
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn brush_preserves_full_revision_across_same_count_compaction_and_empty_output() {
    use viz_lang_compiler::{LinkedDistribution, LinkedViewOptions};

    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let program = chart();
    let kernel = gpu_kernel(&program, &verify(&program).unwrap().facts, "cloud").unwrap();
    let points: [[f32; 3]; 6] = [
        [0.0, 0.5, 0.0],
        [0.125, 0.5, 0.125],
        [0.25, 0.5, 0.5],
        [0.75, 0.5, 0.5],
        [0.875, 0.5, 0.875],
        [1.0, 0.5, 1.0],
    ];
    let words = points
        .into_iter()
        .flatten()
        .map(f32::to_bits)
        .collect::<Vec<_>>();
    let plan = kernel.plan(&program["cloud"], &words, 0, true).unwrap();
    let projection = runtime
        .dispatch_linked_projection(&kernel, &plan, &words)
        .unwrap();
    let options = LinkedViewOptions {
        distribution: LinkedDistribution::Cumulative,
        equal_tail: true,
    };
    let mut graph = runtime
        .prepare_linked_compaction_with_options(&projection, SIZE, ANGLES, options)
        .unwrap();
    assert_ne!(
        graph.histogram_recipe().shader_hash,
        plan.linked_histogram.as_ref().unwrap().shader_hash
    );
    assert_eq!(graph.plan().automatic_readback_bytes, 0);
    assert!(
        graph
            .plan()
            .brush_stages()
            .any(|stage| stage == "dispatch linked selected histogram indirectly")
    );
    let cuts = [
        (
            SelectionBox {
                min: [0.0; 3],
                max: [0.25, 1.0, 1.0],
            },
            Some(32),
        ),
        (
            SelectionBox {
                min: [0.75, 0.0, 0.0],
                max: [1.0; 3],
            },
            Some(96),
        ),
        (
            SelectionBox {
                min: [2.0; 3],
                max: [3.0; 3],
            },
            None,
        ),
    ];
    for (cut, median) in cuts {
        runtime.select_linked_compaction(&mut graph, cut).unwrap();
        let surface = graph.surface().unwrap();
        let full = runtime.linked_histogram(surface).unwrap();
        assert_eq!(full[0], if median.is_some() { 3 } else { 0 });
        assert_eq!(
            runtime.inspect_linked_equal_tail(surface).unwrap().all.p50,
            median
        );
        for (brush, expected) in [
            ([0.0, 0.0, 1.0, 1.0], full[0]),
            ([0.0, 0.0, 0.25, 1.0], u32::from(median.is_some())),
            ([0.0, 0.0, 1.0, 0.25], 0),
            ([0.0, 0.0, 1.0, 1.0], full[0]),
        ] {
            runtime.set_linked_brush(surface, brush).unwrap();
            runtime.set_linked_camera(surface, [1.1, 0.5]).unwrap();
            let counts = runtime.linked_histogram(surface).unwrap();
            assert_eq!(counts[0], full[0]);
            assert_eq!(counts[1], expected);
            assert_eq!(
                counts[2..132],
                full[2..132],
                "full header and bins are immutable for this revision"
            );
            assert_eq!(counts[132..].iter().sum::<u32>(), expected);
            let prefix = runtime.linked_cumulative(surface).unwrap();
            assert_eq!(prefix[131], full[0]);
            assert_eq!(prefix[259], expected);
            let ranks = runtime.inspect_linked_equal_tail(surface).unwrap();
            assert_eq!(ranks.all.p50, median);
            assert_eq!(ranks.selected.count, expected);
        }
    }
    let foreign = pollster::block_on(Runtime::new()).unwrap();
    let surface = graph.surface().unwrap();
    assert!(
        foreign
            .set_linked_brush(surface, [0.0, 0.0, 1.0, 1.0])
            .is_err()
    );
    assert!(foreign.linked_histogram(surface).is_err());
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn shared_surface_updates_and_inspections_observe_whole_frames() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let program = chart();
    let kernel = gpu_kernel(&program, &verify(&program).unwrap().facts, "cloud").unwrap();
    let words = fixture(129);
    let plan = kernel.plan(&program["cloud"], &words, 0, true).unwrap();
    let resident = runtime.dispatch(&kernel, &words, None).unwrap();
    let surface = runtime
        .render_linked_plan(&resident, &plan, SIZE, ANGLES)
        .unwrap();
    let baseline = runtime.linked_histogram(&surface).unwrap();
    let low = [0.0, 0.0, 0.25, 1.0];
    let high = [0.875, 0.0, 1.0, 1.0];
    runtime.set_linked_brush(&surface, low).unwrap();
    let low_frame = runtime.linked_histogram(&surface).unwrap();
    runtime.set_linked_brush(&surface, high).unwrap();
    let high_frame = runtime.linked_histogram(&surface).unwrap();
    assert_ne!(low_frame, high_frame);
    let from = std::sync::Barrier::new(3);
    let runtime = &runtime;
    let surface = &surface;
    std::thread::scope(|s| {
        for side in [low, high] {
            let from = &from;
            s.spawn(move || {
                from.wait();
                for i in 0..14 {
                    runtime.set_linked_brush(surface, side).unwrap();
                    runtime
                        .set_linked_camera(surface, [i as f32 * 0.1, 0.4])
                        .unwrap();
                }
            });
        }
        from.wait();
        for _ in 0..12 {
            let frame = runtime.linked_histogram(surface).unwrap();
            assert!(frame == low_frame || frame == high_frame);
            assert_eq!(frame[2..132], baseline[2..132]);
        }
    });
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn brush_rebuilds_both_populations_for_writable_raw_projections() {
    let runtime = pollster::block_on(Runtime::new()).unwrap();
    let program = chart();
    let kernel = gpu_kernel(&program, &verify(&program).unwrap().facts, "cloud").unwrap();
    let words = [
        0.0_f32, 0.0, 0.0, 1.0, 0.5, 0.5, 0.25, 1.0, 1.0, 1.0, 1.0, 1.0,
    ]
    .map(f32::to_bits);
    let upload = runtime.upload(&words, 4).unwrap();
    let resident = runtime.projection_from_upload(upload).unwrap();
    let plan = kernel.plan(&program["cloud"], &[0; 9], 0, true).unwrap();
    let surface = runtime
        .render_linked_plan(&resident, &plan, SIZE, ANGLES)
        .unwrap();
    assert!(surface.histogram_recipe().brush_clear.is_none());
    let old = runtime.linked_histogram(&surface).unwrap();
    assert_eq!(old[4 + 32], 1);
    let replacement = [0.5_f32, 0.5, 0.75, 1.0].map(f32::to_bits);
    runtime
        .queue
        .write_buffer(&resident.buffer, 16, bytemuck::cast_slice(&replacement));
    runtime
        .set_linked_brush(&surface, [0.0, 0.0, 1.0, 1.0])
        .unwrap();
    let new = runtime.linked_histogram(&surface).unwrap();
    assert_eq!([new[4 + 32], new[4 + 96]], [0, 1]);
    assert_eq!([new[132 + 32], new[132 + 96]], [0, 1]);
    assert_eq!(new[0..2], [3, 3]);
}
