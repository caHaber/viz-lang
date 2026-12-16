use std::time::Instant;
use viz_gpu::{Runtime, SelectionBox};
use viz_lang_compiler::{DevicePlan, GpuKernel, gpu_kernel, link_layout, parse, verify};

fn linked(words: &[u32], expression: &str) -> (GpuKernel, DevicePlan) {
    let source = format!(
        "chart field(x:f64,y:f64,z:f64) {{
             missing reject;
             compute gpu;
             link {{ projection x, y; histogram z, 16; }}
             scatter3d(x,y,{expression});
         }}"
    );
    let program = parse(&source).unwrap();
    let checked = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &checked.facts, "field").unwrap();
    let plan = kernel.plan(&program["field"], words, 0, true).unwrap();
    (kernel, plan)
}

const VIEWPORT: [u32; 2] = [256, 192];
const ANGLES: [f32; 2] = [0.6, 0.4];
const FULL: SelectionBox = SelectionBox {
    min: [0.0; 3],
    max: [1.0; 3],
};
const HALF: SelectionBox = SelectionBox {
    min: [0.0; 3],
    max: [0.5, 1.0, 1.0],
};
const EMPTY: SelectionBox = SelectionBox {
    min: [2.0; 3],
    max: [3.0; 3],
};

#[test]
#[ignore = "requires a native wgpu adapter"]
fn checked_projection_to_compacted_indirect_linked_draw() {
    const REPEATS: usize = 8192;
    let points: [[f32; 3]; 8] = [
        [0.0, 0.0, 0.0],
        [0.25, 0.25, 0.75],
        [0.5, 0.5, 0.5],
        [0.5, 0.75, 0.25],
        [0.75, 0.0, 0.5],
        [1.0, 1.0, 1.0],
        [0.25, 1.0, 0.5],
        [0.0, 1.0, 1.0],
    ];
    let words: Vec<_> = points
        .iter()
        .cycle()
        .take(points.len() * REPEATS)
        .flat_map(|point| point.map(f32::to_bits))
        .collect();
    let (kernel, plan) = linked(&words, "z");
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();

    let mut mismatched = plan.clone();
    mismatched.kernel.push('x');
    assert!(
        runtime
            .dispatch_linked_projection(&kernel, &mismatched, &words)
            .is_err()
    );
    assert!(
        runtime
            .dispatch_linked_projection(&kernel, &plan, &words[..words.len() - 1])
            .is_err()
    );
    let projection = runtime
        .dispatch_linked_projection(&kernel, &plan, &words)
        .unwrap();
    runtime.wait().unwrap();
    assert_eq!(projection.resident().rows, points.len() * REPEATS);

    let another = pollster::block_on(Runtime::new()).unwrap();
    assert!(
        another
            .prepare_linked_compaction(&projection, VIEWPORT, ANGLES)
            .is_err()
    );
    assert!(
        runtime
            .prepare_linked_compaction(&projection, [100, 100], ANGLES)
            .is_err()
    );
    let mut graph = runtime
        .prepare_linked_compaction(&projection, VIEWPORT, ANGLES)
        .unwrap();
    let execution_plan = graph.plan();
    assert_eq!(execution_plan.compaction.capacity_rows, 65_536);
    assert_eq!(execution_plan.compaction.input_bytes, 1_048_576);
    assert_eq!(execution_plan.compaction.output_capacity_bytes, 1_048_576);
    assert_eq!(execution_plan.compaction.block_offset_bytes, 2048);
    assert_eq!(execution_plan.compaction.selection_upload_bytes, 32);
    assert_eq!(execution_plan.compaction.guard_bytes, 4);
    assert_eq!(execution_plan.indirect_arguments_bytes, 28);
    assert_eq!(execution_plan.histogram_bytes, 144);
    assert_eq!(execution_plan.automatic_readback_bytes, 0);
    assert_eq!(execution_plan.peak_resident_bytes, 2_296_344);
    assert!(graph.surface().is_none());
    assert!(runtime.inspect_linked_compaction(&graph).is_err());
    assert!(another.select_linked_compaction(&mut graph, FULL).is_err());
    assert!(
        runtime
            .select_linked_compaction(
                &mut graph,
                SelectionBox {
                    min: [f32::NAN; 3],
                    max: [0.0; 3],
                }
            )
            .is_err()
    );
    assert!(graph.surface().is_none());

    // No buffer mapping occurs until every measured filter/bounds/histogram/draw
    // submission has completed. Include an empty selection and reuse its buffers.
    let mut samples = Vec::new();
    let mut texture = None;
    for selection in [FULL, HALF, EMPTY, HALF] {
        let started = Instant::now();
        runtime
            .select_linked_compaction(&mut graph, selection)
            .unwrap();
        runtime.wait().unwrap();
        samples.push(started.elapsed().as_secs_f64() * 1000.0);
        let current = &graph.surface().unwrap().color;
        assert_eq!(current, texture.get_or_insert_with(|| current.clone()));
    }
    let inspected = runtime.inspect_linked_compaction(&graph).unwrap();
    assert_eq!(inspected.rows, (6 * REPEATS) as u32);
    assert_eq!(inspected.projection_errors, 0);
    let bounds = runtime
        .inspect_linked_compaction_bounds(&graph)
        .unwrap()
        .unwrap();
    assert_eq!(bounds.min, [0.0; 3]);
    assert_eq!(bounds.max, [0.5, 1.0, 1.0]);

    let mut all = [0u32; 16];
    let mut brushed = [0u32; 16];
    for [x, y, z] in points.into_iter().filter(|p| p[0] <= 0.5) {
        let bin = ((z * 16.0) as usize).min(15);
        all[bin] += REPEATS as u32;
        if x / 0.5 <= 0.5 && y >= 0.25 && z >= 0.25 {
            brushed[bin] += REPEATS as u32;
        }
    }
    let surface = graph.surface().unwrap();
    assert!(another.linked_histogram(surface).is_err());
    assert!(another.set_linked_camera(surface, ANGLES).is_err());
    assert!(runtime.set_linked_source_focus(surface, Some(0)).is_err());
    let before = runtime.linked_histogram(surface).unwrap();
    assert_eq!(&before[4..20], all.as_slice());
    assert_eq!(&before[20..], all.as_slice());
    let started = Instant::now();
    runtime
        .set_linked_selection(surface, [0.0, 0.25, 0.5, 1.0], [0.25, 1.0])
        .unwrap();
    runtime.wait().unwrap();
    let brush_ms = started.elapsed().as_secs_f64() * 1000.0;
    let histogram = runtime.linked_histogram(surface).unwrap();
    assert_eq!(histogram[0], inspected.rows);
    assert_eq!(histogram[1], brushed.iter().sum::<u32>());
    assert_eq!(&histogram[4..20], all.as_slice());
    assert_eq!(&histogram[20..], brushed.as_slice());
    let started = Instant::now();
    runtime.set_linked_camera(surface, [0.2, 0.45]).unwrap();
    runtime.wait().unwrap();
    let camera_ms = started.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(runtime.linked_histogram(surface).unwrap(), histogram);
    let drawn = runtime.read_linked_rgba(surface).unwrap();

    runtime.select_linked_compaction(&mut graph, EMPTY).unwrap();
    runtime.wait().unwrap();
    assert_eq!(runtime.inspect_linked_compaction(&graph).unwrap().rows, 0);
    assert!(
        runtime
            .inspect_linked_compaction_bounds(&graph)
            .unwrap()
            .is_none()
    );
    let surface = graph.surface().unwrap();
    assert!(
        runtime
            .linked_histogram(surface)
            .unwrap()
            .iter()
            .all(|&value| value == 0)
    );
    let empty = runtime.read_linked_rgba(surface).unwrap();
    let layout = link_layout(VIEWPORT[0] as f32, VIEWPORT[1] as f32).unwrap();
    for [left, top, width, height] in [layout.main, layout.projection] {
        let changed = (top as usize..(top + height) as usize).any(|y| {
            (left as usize..(left + width) as usize).any(|x| {
                let start = (y * VIEWPORT[0] as usize + x) * 4;
                empty[start..start + 4] != drawn[start..start + 4]
            })
        });
        assert!(
            changed,
            "indirect rendering did not paint a linked point panel"
        );
    }

    // Compaction propagates a failing projection guard instead of publishing
    // partial linked counts as though every input row had evaluated correctly.
    let unsafe_words = [0.0f32, 0.0, -1.0, 1.0, 1.0, 1.0].map(f32::to_bits);
    let (kernel, plan) = linked(&unsafe_words, "sqrt(z)");
    let faulty = runtime
        .dispatch_linked_projection(&kernel, &plan, &unsafe_words)
        .unwrap();
    let mut guarded = runtime
        .prepare_linked_compaction(&faulty, VIEWPORT, ANGLES)
        .unwrap();
    runtime
        .select_linked_compaction(&mut guarded, FULL)
        .unwrap();
    runtime.wait().unwrap();
    let inspection = runtime.inspect_linked_compaction(&guarded).unwrap();
    assert_eq!(inspection.rows, 1);
    assert_eq!(inspection.projection_errors, 1);
    assert_eq!(
        runtime.linked_stats(guarded.surface().unwrap()).unwrap(),
        [0, 0]
    );

    eprintln!(
        "{} {:?}: linked compaction select-to-draw queue completion {samples:.2?} ms; brush {brush_ms:.2} ms; camera {camera_ms:.2} ms; {execution_plan:?}",
        runtime.adapter.name, runtime.adapter.backend
    );
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn source_grid_tracks_input_order_through_equal_length_selections_and_brush_reuse() {
    use viz_lang_compiler::{LinkedDistribution, LinkedViewOptions};
    const PAPER: [u8; 4] = [247, 246, 241, 255];
    const NAVY: [u8; 4] = [32, 45, 133, 255];
    const ORANGE: [u8; 4] = [222, 69, 0, 255];

    // A partial final workgroup and an unaligned texture row expose off-by-one
    // errors in both the ordinal map and the explicit image copy.
    let rows = 37 * 7;
    let words = (0..rows)
        .flat_map(|i| [(i % 37) as f32, (i / 37) as f32, (i % 5) as f32].map(f32::to_bits))
        .collect::<Vec<_>>();
    let (kernel, plan) = linked(&words, "z");
    let mut rt = pollster::block_on(Runtime::new()).unwrap();
    let projection = rt
        .dispatch_linked_projection(&kernel, &plan, &words)
        .unwrap();
    let options = LinkedViewOptions {
        distribution: LinkedDistribution::Cumulative,
        equal_tail: true,
    };
    let plain = rt
        .prepare_linked_compaction_with_options(&projection, VIEWPORT, ANGLES, options)
        .unwrap();
    assert!(plain.plan().source_grid.is_none());
    let prepare = |columns| {
        rt.prepare_linked_compaction_with_source_grid(
            &projection,
            VIEWPORT,
            ANGLES,
            options,
            columns,
        )
    };
    for columns in [0, 5, 260, u32::MAX] {
        assert!(prepare(columns).is_err());
    }
    let mut graph = prepare(37).unwrap();
    let execution = graph.plan();
    assert_eq!(execution.source_grid.unwrap().size, [37, 7]);
    assert_eq!(
        execution.peak_resident_bytes - plain.plan().peak_resident_bytes,
        12 * rows as u64 + 16
    );
    assert_eq!(execution.automatic_readback_bytes, 0);
    assert!(rt.read_linked_source_grid_rgba(&graph).is_err());
    assert!(rt.inspect_linked_source_row(&graph, 0).is_err());
    let foreign = pollster::block_on(Runtime::new()).unwrap();
    let layout = link_layout(VIEWPORT[0] as f32, VIEWPORT[1] as f32).unwrap();
    let focus = 3 * 37 + 11;
    for start in [0, 18, 0] {
        let bounds = SelectionBox {
            min: [start as f32, 0., 0.],
            max: [(start + 18) as f32, 6., 4.],
        };
        rt.select_linked_compaction(&mut graph, bounds).unwrap();
        let surface = graph.surface().unwrap();
        let recipe = surface.source_grid_recipe().unwrap();
        assert_eq!(recipe.shader_hash, surface.histogram_recipe().shader_hash);
        assert_eq!(surface.source_grid_texture().unwrap().width(), 37);
        rt.set_linked_selection(surface, [0.5, 0., 1., 1.], [0.25, 0.75])
            .unwrap();
        rt.wait().unwrap();
        let image = rt.read_linked_source_grid_rgba(&graph).unwrap();
        assert_eq!(image.len(), rows * 4);
        let mut kept = 0;
        let mut brushed = 0;
        for (i, color) in image.as_chunks::<4>().0.iter().copied().enumerate() {
            let x = i % 37;
            let expected = if !(start..=start + 18).contains(&x) {
                PAPER
            } else {
                kept += 1;
                if x >= start + 9 && (1..=3).contains(&(i % 5)) {
                    brushed += 1;
                    ORANGE
                } else {
                    NAVY
                }
            };
            assert_eq!(color, expected, "input ordinal {i} at {start}");
        }
        assert_eq!(rt.linked_stats(surface).unwrap(), [kept, brushed]);
        assert_eq!(
            rt.inspect_linked_source_row(&graph, start).unwrap(),
            Some(0)
        );
        assert_eq!(
            rt.inspect_linked_source_row(&graph, 6 * 37 + start + 18)
                .unwrap(),
            Some(132)
        );
        assert_eq!(
            rt.inspect_linked_source_row(&graph, if start == 0 { 36 } else { 0 })
                .unwrap(),
            None
        );
        assert!(rt.inspect_linked_source_row(&graph, rows).is_err());
        assert!(foreign.inspect_linked_source_row(&graph, 0).is_err());
        assert!(foreign.read_linked_source_grid_rgba(&graph).is_err());
        assert!(
            foreign
                .set_linked_source_focus(surface, Some(focus))
                .is_err()
        );
        assert!(rt.set_linked_source_focus(surface, Some(rows)).is_err());
        rt.set_linked_source_focus(surface, None).unwrap();
        let normal = rt.read_linked_rgba(surface).unwrap();
        rt.set_linked_source_focus(surface, Some(focus)).unwrap();
        let marked = rt.read_linked_rgba(surface).unwrap();
        rt.set_linked_source_focus(surface, Some(focus)).unwrap();
        assert_eq!(rt.read_linked_rgba(surface).unwrap(), marked);
        for [x, y, w, h] in [layout.main, layout.projection, layout.histogram] {
            let changed = (y as usize..(y + h) as usize).any(|row| {
                (x as usize..(x + w) as usize).any(|col| {
                    let i = 4 * (row * VIEWPORT[0] as usize + col);
                    normal[i..i + 4] != marked[i..i + 4]
                })
            });
            assert_eq!(
                changed,
                start == 0,
                "panel at {x}, {y} for selection {start}"
            );
        }
        rt.set_linked_camera(surface, [0.2, 0.25]).unwrap();
        let rotated = rt.read_linked_rgba(surface).unwrap();
        rt.set_linked_source_focus(surface, None).unwrap();
        assert_eq!(rt.read_linked_rgba(surface).unwrap() != rotated, start == 0);
        rt.set_linked_source_focus(surface, Some(focus)).unwrap();
        assert_eq!(rt.linked_stats(surface).unwrap(), [kept, brushed]);
        assert_eq!(rt.read_linked_source_grid_rgba(&graph).unwrap(), image);
    }
    rt.select_linked_compaction(
        &mut graph,
        SelectionBox {
            min: [40.; 3],
            max: [50.; 3],
        },
    )
    .unwrap();
    assert!(
        rt.read_linked_source_grid_rgba(&graph)
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .all(|cell| cell == PAPER)
    );
    assert_eq!(rt.inspect_linked_source_row(&graph, 0).unwrap(), None);

    let unsafe_words = [0.0f32, 0.0, -1.0, 1.0, 1.0, 1.0].map(f32::to_bits);
    let (kernel, plan) = linked(&unsafe_words, "sqrt(z)");
    let faulty = rt
        .dispatch_linked_projection(&kernel, &plan, &unsafe_words)
        .unwrap();
    let mut guarded = rt
        .prepare_linked_compaction_with_source_grid(&faulty, VIEWPORT, ANGLES, options, 2)
        .unwrap();
    rt.select_linked_compaction(&mut guarded, FULL).unwrap();
    assert_eq!(
        rt.inspect_linked_compaction(&guarded)
            .unwrap()
            .projection_errors,
        1
    );
    let surface = guarded.surface().unwrap();
    let blank = rt.read_linked_rgba(surface).unwrap();
    rt.set_linked_source_focus(surface, Some(1)).unwrap();
    assert_eq!(rt.read_linked_rgba(surface).unwrap(), blank);
    assert_eq!(
        rt.read_linked_source_grid_rgba(&guarded).unwrap(),
        PAPER.repeat(2)
    );
}
