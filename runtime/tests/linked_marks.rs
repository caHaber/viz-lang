use viz_gpu::{LinkedSurface, Runtime, SelectionBox};
use viz_lang_compiler::{LinkedProgram, gpu_kernel, link_layout, parse, verify};

const SIZE: [u32; 2] = [320, 256];
const ANGLES: [f32; 2] = [0.72, 0.53];
const SOURCE: &str = "
pub chart cloud(x:f64, y:f64, z:f64) {
    compute gpu;
    missing reject;
    link { projection x,y; histogram z, 8; }
    scatter3d(x,y,z);
}";

fn highlighted_pixels(bytes: &[u8], layout: [f32; 4]) -> impl Iterator<Item = (f32, f32)> {
    let [left, top, width, height] = layout;
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter_map(move |(i, rgba)| {
            let x = (i as u32 % SIZE[0]) as f32 + 0.5;
            let y = (i as u32 / SIZE[0]) as f32 + 0.5;
            (x >= left
                && x < left + width
                && y >= top
                && y < top + height
                && (rgba[0] > 44 || rgba[1] > 70 || rgba[2] > 115))
                .then_some((x, y))
        })
}

fn assert_single_visible(runtime: &Runtime, surface: &LinkedSurface) {
    let pixels = runtime.read_linked_rgba(surface).unwrap();
    let layout = link_layout(SIZE[0] as f32, SIZE[1] as f32).unwrap();
    for rect in [layout.main, layout.projection] {
        let [x, y, w, h] = rect;
        let active: Vec<_> = highlighted_pixels(&pixels, rect).collect();
        assert!(
            active.len() >= 4,
            "sparse mark failed to cover a neighborhood in {rect:?}: {active:?}"
        );
        assert!(
            active
                .iter()
                .all(|(px, py)| (px - x - w / 2.0).abs() < 3.0 && (py - y - h / 2.0).abs() < 3.0)
        );
    }
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn sparse_marks_cover_both_panels_with_a_compacted_count_and_fit_orbit() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let program = parse(SOURCE).unwrap();
    let checked = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &checked.facts, "cloud").unwrap();
    let plan = |rows| kernel.plan_linked_rows(&program["cloud"], rows).unwrap();

    let single = [0.0_f32; 3].map(f32::to_bits);
    let one = runtime.dispatch(&kernel, &single, None).unwrap();
    let ordinary = runtime
        .render_linked_plan(&one, &plan(1), SIZE, ANGLES)
        .unwrap();
    runtime.wait().unwrap();
    assert_eq!(ordinary.linked_marks(), LinkedProgram::SPARSE_MARKS);
    assert_eq!(runtime.linked_stats(&ordinary).unwrap(), [1, 1]);
    assert_single_visible(&runtime, &ordinary);

    let corners: Vec<_> = [0.0_f32, 1.0]
        .into_iter()
        .flat_map(|x| {
            [0.0_f32, 1.0].into_iter().flat_map(move |y| {
                [0.0_f32, 1.0]
                    .into_iter()
                    .flat_map(move |z| [x, y, z].map(f32::to_bits))
            })
        })
        .collect();
    let projection = runtime
        .dispatch_linked_projection(&kernel, &plan(8), &corners)
        .unwrap();
    let mut graph = runtime
        .prepare_linked_compaction(&projection, SIZE, ANGLES)
        .unwrap();
    assert_eq!(graph.plan().linked_marks, LinkedProgram::SPARSE_MARKS);
    assert_eq!(graph.plan().automatic_readback_bytes, 0);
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
    let full = graph.surface().unwrap();
    assert_eq!(full.linked_marks(), LinkedProgram::SPARSE_MARKS);
    assert_eq!(runtime.linked_stats(full).unwrap(), [8, 8]);
    let pixels = runtime.read_linked_rgba(full).unwrap();
    let rect = link_layout(SIZE[0] as f32, SIZE[1] as f32).unwrap().main;
    let active: Vec<_> = highlighted_pixels(&pixels, rect).collect();
    assert!(active.len() >= 32);
    assert!(active.iter().all(|&(x, y)| {
        x >= rect[0] + 8.0
            && y >= rect[1] + 8.0
            && x < rect[0] + rect[2] - 8.0
            && y < rect[1] + rect[3] - 8.0
    }));
    runtime
        .select_linked_compaction(
            &mut graph,
            SelectionBox {
                min: [0.0; 3],
                max: [0.0; 3],
            },
        )
        .unwrap();
    runtime.wait().unwrap();
    let compacted = graph.surface().unwrap();
    assert_eq!(runtime.linked_stats(compacted).unwrap(), [1, 1]);
    assert_single_visible(&runtime, compacted);

    let words = vec![0; 8193 * 3];
    let dense = runtime.dispatch(&kernel, &words, None).unwrap();
    let ordinary = runtime
        .render_linked_plan(&dense, &plan(8193), SIZE, ANGLES)
        .unwrap();
    assert_eq!(ordinary.linked_marks(), LinkedProgram::DENSE_MARKS);
    assert_eq!(runtime.linked_stats(&ordinary).unwrap(), [8193, 8193]);
}
