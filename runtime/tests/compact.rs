use viz_gpu::{Runtime, SelectionBox};
use viz_lang_compiler::{Precision, gpu_kernel, parse, verify};

#[test]
#[ignore = "requires a working wgpu adapter; run with --include-ignored"]
fn compacts_a_retained_projection_and_dispatches_bounds_indirectly() {
    let kernel = projection_kernel();
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    eprintln!(
        "Compaction adapter: {} {:?}",
        runtime.adapter.name, runtime.adapter.backend
    );
    let points: Vec<_> = (0..415)
        .map(|i| {
            [
                (i % 7) as f32 - 3.0,
                i as f32 - 207.0,
                4.0 - (i % 11) as f32,
                if i % 5 == 0 { 0.0 } else { 1.0 },
            ]
        })
        .collect();
    let words: Vec<_> = points.iter().flatten().map(|word| word.to_bits()).collect();
    let mut input = runtime.dispatch(&kernel, &words, None).unwrap();
    let mut compaction = runtime.prepare_compaction(&input).unwrap();
    let plan = compaction.plan();
    assert_eq!(plan.precision, Precision::F32);
    assert_eq!(plan.capacity_rows, 415);
    assert_eq!(plan.workgroup_rows, 128);
    assert_eq!(plan.input_bytes, 415 * 16);
    assert_eq!(plan.output_capacity_bytes, plan.input_bytes);
    assert_eq!(plan.block_offset_bytes, 16);
    assert_eq!(plan.count_bytes, 4);
    assert_eq!(plan.indirect_dispatch_bytes, 12);
    assert_eq!(plan.bounds_bytes, 24);
    assert_eq!(plan.selection_upload_bytes, 32);
    assert_eq!(plan.automatic_readback_bytes, 0);

    let full = SelectionBox {
        min: [-10.0, -1000.0, -10.0],
        max: [10.0, 1000.0, 10.0],
    };
    let ties = SelectionBox {
        min: [1.0, -170.0, -2.0],
        max: [1.0, 178.0, 2.0],
    };
    let empty = SelectionBox {
        min: [20.0; 3],
        max: [20.0; 3],
    };
    assert!(
        compaction
            .select(SelectionBox {
                min: [f32::NAN; 3],
                max: [0.0; 3]
            })
            .is_err()
    );
    assert!(
        compaction
            .select(SelectionBox {
                min: [1.0; 3],
                max: [0.0; 3]
            })
            .is_err()
    );

    {
        let mut first = compaction.select(full).unwrap();
        first.compute_bounds();
    }
    // Enqueue a second selection without waiting for the first submission.
    let mut reused = None;
    for selection in [ties, empty, full, ties] {
        let expected: Vec<[u32; 4]> = points
            .iter()
            .filter(|point| {
                point[3] == 1.0
                    && (0..3).all(|axis| {
                        point[axis] >= selection.min[axis] && point[axis] <= selection.max[axis]
                    })
            })
            .map(|point| point.map(f32::to_bits))
            .collect();
        let mut compacted = compaction.select(selection).unwrap();
        assert!(compacted.bounds_buffer().is_none());
        assert!(runtime.inspect_compacted_bounds(&compacted).is_err());
        compacted.compute_bounds();
        runtime.wait().unwrap();

        let buffers = (
            compacted.rows_buffer().clone(),
            compacted.count_buffer().clone(),
            compacted.indirect_dispatch_buffer().clone(),
            compacted.bounds_buffer().unwrap().clone(),
        );
        assert_eq!(&buffers, reused.get_or_insert_with(|| buffers.clone()));
        // This is the first mapping operation after the compaction and
        // indirect bounds dispatch. Inspection is explicit and optional.
        assert_eq!(
            runtime.inspect_compacted_count(&compacted).unwrap(),
            expected.len()
        );
        assert_eq!(
            runtime.inspect_compacted_rows(&compacted).unwrap(),
            expected
        );
        let bounds = runtime.inspect_compacted_bounds(&compacted).unwrap();
        if expected.is_empty() {
            assert!(bounds.is_none());
        } else {
            let bounds = bounds.unwrap();
            for axis in 0..3 {
                let values = expected.iter().map(|point| f32::from_bits(point[axis]));
                assert_eq!(
                    bounds.min[axis],
                    values.clone().fold(f32::INFINITY, f32::min)
                );
                assert_eq!(bounds.max[axis], values.fold(f32::NEG_INFINITY, f32::max));
            }
        }
    }

    input.precision = Precision::I32;
    assert!(runtime.prepare_compaction(&input).is_err());

    // Use raw f32 projection-layout words so the producer does not normalize
    // subnormals before the selection stage sees them.
    let special = [
        [0x8000_0000, 0, 0, 0x3f80_0000],
        [0, 0, 0, 0x3f80_0000],
        [1, 0, 0, 0x3f80_0000],
        [0x8000_0001, 0, 0, 0x3f80_0000],
        [f32::INFINITY.to_bits(), 0, 0, 0x3f80_0000],
        [f32::NAN.to_bits(), 0, 0, 0x3f80_0000],
    ];
    let uploaded = runtime.upload(special.as_flattened(), 4).unwrap();
    let raw_projection = runtime.projection_from_upload(uploaded).unwrap();
    let mut exact = runtime.prepare_compaction(&raw_projection).unwrap();
    let zeros = exact
        .select(SelectionBox {
            min: [-0.0; 3],
            max: [0.0; 3],
        })
        .unwrap();
    assert_eq!(
        runtime.inspect_compacted_rows(&zeros).unwrap(),
        special[..2]
    );
    let subnormal = f32::from_bits(1);
    let mut finite = exact
        .select(SelectionBox {
            min: [-subnormal; 3],
            max: [subnormal; 3],
        })
        .unwrap();
    finite.compute_bounds();
    assert_eq!(
        runtime.inspect_compacted_rows(&finite).unwrap(),
        special[..4]
    );
    let bounds = runtime.inspect_compacted_bounds(&finite).unwrap().unwrap();
    assert_eq!(bounds.min[0].to_bits(), 0x8000_0001);
    assert_eq!(bounds.max[0].to_bits(), 1);
}

fn projection_kernel() -> viz_lang_compiler::GpuKernel {
    let source = r#"
chart points(x:f64, y:f64, z:f64, active:f64) {
    missing reject;
    compute gpu;
    scatter3d(x,y,z) when active > 0.0;
}
"#;
    let program = parse(source).unwrap();
    let report = verify(&program).unwrap();
    gpu_kernel(&program, &report.facts, "points").unwrap()
}

#[test]
#[ignore = "requires a wgpu adapter and allocates a million-row source and output"]
fn maximum_rows_compaction_timings() {
    use std::time::Instant;
    use viz_lang_compiler::webgpu::MAX_GPU_PAIRS;

    let kernel = projection_kernel();
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let point = |i: usize| {
        [
            (i % 17) as f32 - 8.0,
            i as f32 - MAX_GPU_PAIRS as f32 / 2.0,
            (i % 257) as f32 - 128.0,
            if i.is_multiple_of(9) { 0.0 } else { 1.0 },
        ]
    };
    let words: Vec<_> = (0..MAX_GPU_PAIRS)
        .flat_map(|i| point(i).map(f32::to_bits))
        .collect();
    let mut input = runtime.dispatch(&kernel, &words, None).unwrap();
    drop(words);
    runtime.wait().unwrap();

    let started = Instant::now();
    let mut compaction = runtime.prepare_compaction(&input).unwrap();
    let prepare_ms = started.elapsed().as_secs_f64() * 1000.0;
    let plan = compaction.plan();
    assert_eq!(plan.capacity_rows, 1_048_576);
    assert_eq!(plan.workgroup_rows, 128);
    assert_eq!(plan.block_offset_bytes, 32_768);
    assert_eq!(plan.output_capacity_bytes, 16_777_216);
    assert_eq!(plan.automatic_readback_bytes, 0);

    let full = SelectionBox {
        min: [-8.0, -524_288.0, -128.0],
        max: [8.0, 524_287.0, 128.0],
    };
    let mut samples_ms = Vec::new();
    let boxes = [
        SelectionBox {
            min: [0.0, full.min[1], full.min[2]],
            max: [0.0, full.max[1], full.max[2]],
        },
        SelectionBox {
            min: full.min,
            max: [-1.0, full.max[1], full.max[2]],
        },
        full,
    ];
    for bounds in boxes[..2].iter().copied() {
        let started = Instant::now();
        let mut compacted = compaction.select(bounds).unwrap();
        compacted.compute_bounds();
        runtime.wait().unwrap();
        samples_ms.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    let started = Instant::now();
    let mut compacted = compaction.select(boxes[2]).unwrap();
    compacted.compute_bounds();
    runtime.wait().unwrap();
    samples_ms.push(started.elapsed().as_secs_f64() * 1000.0);

    let started = Instant::now();
    let inspected_bounds = runtime
        .inspect_compacted_bounds(&compacted)
        .unwrap()
        .unwrap();
    let bounds_inspect_ms = started.elapsed().as_secs_f64() * 1000.0;
    let started = Instant::now();
    let inspected_rows = runtime.inspect_compacted_rows(&compacted).unwrap();
    let rows_inspect_ms = started.elapsed().as_secs_f64() * 1000.0;
    let expected = (0..MAX_GPU_PAIRS)
        .filter(|i| i % 9 != 0)
        .map(|i| point(i).map(f32::to_bits));
    assert_eq!(
        inspected_rows.len(),
        MAX_GPU_PAIRS - MAX_GPU_PAIRS.div_ceil(9)
    );
    for (index, (actual, expected)) in inspected_rows.iter().copied().zip(expected).enumerate() {
        assert_eq!(actual, expected, "selected row {index}");
    }
    assert_eq!(inspected_bounds.min, [-8.0, -524_287.0, -128.0]);
    assert_eq!(inspected_bounds.max, [8.0, 524_287.0, 128.0]);

    // The max-row check rejects one more row before allocating any output.
    input.rows += 1;
    assert!(runtime.prepare_compaction(&input).is_err());
    let limits = runtime.device.limits();
    eprintln!(
        "{} {:?}, rows={}, selected={}\n{plan:?}\n         device limits: max storage binding={} B, max buffer={} B, max workgroups per dimension={}\n         prepare={prepare_ms:.2} ms, select and indirect bounds={samples_ms:.2?} ms\n         explicit bounds=28 B in {bounds_inspect_ms:.2} ms, explicit count and rows={} B in {rows_inspect_ms:.2} ms",
        runtime.adapter.name,
        runtime.adapter.backend,
        MAX_GPU_PAIRS,
        inspected_rows.len(),
        limits.max_storage_buffer_binding_size,
        limits.max_buffer_size,
        limits.max_compute_workgroups_per_dimension,
        inspected_rows.len() * 16 + 4,
    );
}
