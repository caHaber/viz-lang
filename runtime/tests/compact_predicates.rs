use std::time::Instant;
use viz_gpu::{CompactionShape, Runtime, SelectionBox};
use viz_lang_compiler::{Axis, gpu_kernel, parse, verify};

const SOURCE: &str = "chart cloud(x:f64, y:f64, z:f64) {
    compute gpu; missing reject;
    link { projection z,x; histogram y, 7; }
    scatter3d(x,y,z);
}";
const BOX: SelectionBox = SelectionBox {
    min: [-2.0, -0.5, -4.0],
    max: [2.0, 0.5, 4.0],
};

fn inside(point: [f32; 3], shape: CompactionShape) -> bool {
    if !(0..3).all(|axis| (BOX.min[axis]..=BOX.max[axis]).contains(&point[axis])) {
        return false;
    }
    if shape == CompactionShape::Box {
        return true;
    }
    // Independent reference in i64. The fixture's analytic projection sends
    // Z to the horizontal channel and X to the vertical channel.
    let lattice = |v: f32| (f64::from(v) * 1024.0).trunc() as i64;
    let [vertical, horizontal] = [lattice(point[0]) / 2, lattice(point[2]) / 4];
    vertical * vertical + horizontal * horizontal <= 1_048_576
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn ellipse_preserves_order_and_linked_reduction_across_axes_empty_and_guard() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let foreign = pollster::block_on(Runtime::new()).unwrap();
    let program = parse(SOURCE).unwrap();
    let report = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &report.facts, "cloud").unwrap();
    let mut points = vec![
        [0.0, 0.0, 0.0],
        [2.0, 0.5, 0.0],
        [-2.0, -0.5, -0.0],
        [0.0, 0.0, 4.0],
        [0.0, 0.0, -4.0],
        [2.0, 0.0, 4.0],
        [614.0 / 512.0, 0.0, 819.0 / 256.0],
        [614.0 / 512.0, 0.0, 820.0 / 256.0],
        [2.0 + f32::EPSILON * 2.0, 0.0, 0.0],
        [0.0, 0.75, 0.0],
    ];
    points.extend((0..600).map(|i| {
        [
            (i % 35) as f32 / 8.0 - 2.0,
            (i % 9) as f32 / 8.0 - 0.5,
            (i % 69) as f32 / 8.0 - 4.0,
        ]
    }));
    let words: Vec<_> = points
        .iter()
        .flatten()
        .map(|value| value.to_bits())
        .collect();
    let plan = kernel
        .plan_linked_rows(&program["cloud"], points.len())
        .unwrap();
    let raw = runtime.dispatch(&kernel, &words, None).unwrap();
    let mut selection = runtime.prepare_compaction(&raw).unwrap();
    let expected: Vec<_> = points
        .iter()
        .copied()
        .filter(|p| inside(*p, CompactionShape::Ellipse))
        .map(|[x, y, z]| [x, y, z, 1.0].map(f32::to_bits))
        .collect();
    let selected = selection.select_ellipse(BOX, [Axis::Z, Axis::X]).unwrap();
    assert_eq!(runtime.inspect_compacted_rows(&selected).unwrap(), expected);

    // Exercise asymmetric snapped bounds and both signs of truncating
    // division. Compute in i128 so the oracle cannot share an i32 overflow.
    let asymmetric = SelectionBox {
        min: [-1.77, -0.375, -3.33],
        max: [1.25, 0.375, 2.75],
    };
    let lattice = |value: f32| (f64::from(value) * 1024.0).trunc() as i128;
    let expected_asymmetric: Vec<_> = points
        .iter()
        .copied()
        .filter(|point| {
            (0..3).all(|axis| (asymmetric.min[axis]..=asymmetric.max[axis]).contains(&point[axis]))
        })
        .filter(|point| {
            let [u, v] = [2, 0].map(|axis| {
                let lo = lattice(asymmetric.min[axis]);
                let width = lattice(asymmetric.max[axis]) - lo;
                let twice_offset = 2 * (lattice(point[axis]) - lo);
                let displacement = twice_offset - width;
                displacement.signum() * (displacement.abs() * 1024 / width)
            });
            u.pow(2) + v.pow(2) <= 1024i128.pow(2)
        })
        .map(|[x, y, z]| [x, y, z, 1.0].map(f32::to_bits))
        .collect();
    assert!(!expected_asymmetric.is_empty());
    let selected = selection
        .select_ellipse(asymmetric, [Axis::Z, Axis::X])
        .unwrap();
    assert_eq!(
        runtime.inspect_compacted_rows(&selected).unwrap(),
        expected_asymmetric
    );
    let projection = runtime
        .dispatch_linked_projection(&kernel, &plan, &words)
        .unwrap();
    let mut graph = runtime
        .prepare_linked_compaction(&projection, [256, 192], [0.7, 0.5])
        .unwrap();
    assert_eq!(graph.plan().projection_axes, [Axis::Z, Axis::X]);
    assert_eq!(graph.plan().compaction.selection_upload_bytes, 32);
    assert_eq!(graph.plan().automatic_readback_bytes, 0);
    assert!(
        foreign
            .select_linked_predicate(&mut graph, BOX, CompactionShape::Ellipse)
            .is_err()
    );

    for shape in [
        CompactionShape::Box,
        CompactionShape::Ellipse,
        CompactionShape::Box,
    ] {
        runtime
            .select_linked_predicate(&mut graph, BOX, shape)
            .unwrap();
        runtime.wait().unwrap();
        let surface = graph.surface().unwrap();
        let kept: Vec<_> = points.iter().filter(|p| inside(**p, shape)).collect();
        let counts = runtime.inspect_linked_compaction(&graph).unwrap();
        assert_eq!(counts.rows, kept.len() as u32);
        assert_eq!(counts.projection_errors, 0);
        let histogram = runtime.linked_histogram(surface).unwrap();
        let mut bins = [0_u32; 7];
        for p in kept {
            bins[(((p[1] + 0.5) * 7.0) as usize).min(6)] += 1;
        }
        assert_eq!(histogram[0], counts.rows);
        assert_eq!(histogram[1], counts.rows);
        assert_eq!(&histogram[4..11], bins.as_slice());
        runtime.set_linked_camera(surface, [1.0, 0.35]).unwrap();
        assert_eq!(runtime.linked_histogram(surface).unwrap(), histogram);
    }

    let last = runtime.linked_stats(graph.surface().unwrap()).unwrap();
    for invalid in [
        SelectionBox {
            min: [-257.0, -0.5, -4.0],
            max: BOX.max,
        },
        SelectionBox {
            min: [0.0, -0.5, -4.0],
            max: [0.0001, 0.5, 4.0],
        },
        SelectionBox {
            min: [-2.0, f32::NAN, -4.0],
            max: BOX.max,
        },
    ] {
        assert!(
            runtime
                .select_linked_predicate(&mut graph, invalid, CompactionShape::Ellipse)
                .is_err()
        );
        assert_eq!(
            runtime.linked_stats(graph.surface().unwrap()).unwrap(),
            last
        );
    }
    let empty = SelectionBox {
        min: [20.0, -0.5, 20.0],
        max: [21.0, 0.5, 21.0],
    };
    runtime
        .select_linked_predicate(&mut graph, empty, CompactionShape::Ellipse)
        .unwrap();
    assert_eq!(
        runtime.linked_stats(graph.surface().unwrap()).unwrap(),
        [0, 0]
    );
    assert!(
        runtime
            .inspect_linked_compaction_bounds(&graph)
            .unwrap()
            .is_none()
    );

    let guarded = parse(&SOURCE.replace("scatter3d(x,y,z)", "scatter3d(sqrt(x),y,z)")).unwrap();
    let facts = verify(&guarded).unwrap();
    let kernel = gpu_kernel(&guarded, &facts.facts, "cloud").unwrap();
    let plan = kernel.plan_linked_rows(&guarded["cloud"], 2).unwrap();
    let words = [-1.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0].map(f32::to_bits);
    let projection = runtime
        .dispatch_linked_projection(&kernel, &plan, &words)
        .unwrap();
    let mut graph = runtime
        .prepare_linked_compaction(&projection, [256, 192], [0.7, 0.5])
        .unwrap();
    runtime
        .select_linked_predicate(&mut graph, BOX, CompactionShape::Ellipse)
        .unwrap();
    let counts = runtime.inspect_linked_compaction(&graph).unwrap();
    assert_eq!((counts.rows, counts.projection_errors), (1, 1));
    assert_eq!(
        runtime.linked_stats(graph.surface().unwrap()).unwrap(),
        [0, 0]
    );
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn times_both_shapes_on_identical_retained_rows() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let program = parse(SOURCE).unwrap();
    let checked = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &checked.facts, "cloud").unwrap();
    let rows = 65_536;
    let words: Vec<_> = (0..rows)
        .flat_map(|i| {
            [
                (i % 32) as f32 / 64.0,
                (i % 17) as f32 / 64.0,
                (i / 32 % 32) as f32 / 64.0,
            ]
            .map(f32::to_bits)
        })
        .collect();
    let plan = kernel.plan_linked_rows(&program["cloud"], rows).unwrap();
    let projection = runtime
        .dispatch_linked_projection(&kernel, &plan, &words)
        .unwrap();
    let mut graph = runtime
        .prepare_linked_compaction(&projection, [256, 192], [0.7, 0.5])
        .unwrap();
    for shape in [CompactionShape::Box, CompactionShape::Ellipse] {
        runtime
            .select_linked_predicate(&mut graph, BOX, shape)
            .unwrap();
        runtime.wait().unwrap();
    }
    let mut millis = [vec![], vec![]];
    for i in 0..7 {
        for which in [i % 2, 1 - i % 2] {
            let start = Instant::now();
            runtime
                .select_linked_predicate(
                    &mut graph,
                    BOX,
                    [CompactionShape::Box, CompactionShape::Ellipse][which],
                )
                .unwrap();
            runtime.wait().unwrap();
            millis[which].push(start.elapsed().as_secs_f64() * 1000.0);
        }
    }
    assert_eq!(
        runtime.linked_stats(graph.surface().unwrap()).unwrap(),
        [rows as u32; 2]
    );
    assert_eq!(graph.plan().automatic_readback_bytes, 0);
    for samples in &mut millis {
        samples.sort_by(f64::total_cmp);
    }
    eprintln!(
        "{} {:?}: 65,536 identical retained rows, queue-complete box {:.2?} ms, ellipse {:.2?} ms; both upload 32 bytes",
        runtime.adapter.name, runtime.adapter.backend, millis[0], millis[1]
    );
}
