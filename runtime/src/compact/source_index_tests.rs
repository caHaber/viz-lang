use super::*;

fn projection(runtime: &Runtime, points: &[[f32; 4]]) -> Resident {
    let words: Vec<_> = points.iter().flatten().map(|word| word.to_bits()).collect();
    runtime
        .projection_from_upload(runtime.upload(&words, 4).unwrap())
        .unwrap()
}

const FULL: SelectionBox = SelectionBox {
    min: [-4.0; 3],
    max: [4.0; 3],
};

fn verify_index(
    runtime: &Runtime,
    compacted: &Compacted<'_>,
    points: &[[f32; 4]],
    selected: impl Fn(&[f32; 4]) -> bool,
) {
    let mut inverse = vec![0; points.len()];
    let mut expected = Vec::new();
    let mut ordinals = Vec::new();
    for (source, point) in points.iter().enumerate() {
        if point[3] == 1.0 && selected(point) {
            expected.push(point.map(f32::to_bits));
            ordinals.push(source as u32);
            inverse[source] = expected.len() as u32;
        }
    }
    assert_eq!(
        runtime.inspect_compacted_indices(compacted).unwrap(),
        ordinals
    );
    assert_eq!(runtime.inspect_compacted_rows(compacted).unwrap(), expected);
    assert_eq!(
        runtime
            .read_words_at(
                compacted.source_index_buffer().unwrap(),
                points.len() as u64 * 4,
                points.len(),
                <[u32]>::to_vec,
            )
            .unwrap(),
        inverse
    );
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn source_index_tracks_membership_projection_revisions_and_guards() {
    let runtime = pollster::block_on(Runtime::new()).unwrap();
    eprintln!(
        "source-index adapter: {} {:?}",
        runtime.adapter.name, runtime.adapter.backend
    );
    let mut points: Vec<_> = (0..387)
        .map(|i| {
            let x = (i % 9) as f32 - 4.0;
            let y = (i / 9 % 9) as f32 - 4.0;
            [x, y, 0.0, 1.0]
        })
        .collect();
    points[127][3] = -1.0;
    points[128][3] = 0.0;
    points[255][0] = f32::NAN;
    points[386][2] = f32::INFINITY;
    let input = projection(&runtime, &points);
    let other = pollster::block_on(Runtime::new()).unwrap();
    assert!(other.prepare_indexed_compaction(&input).is_err());
    let mut direct = runtime.prepare_compaction(&input).unwrap();
    let mut indexed = runtime.prepare_indexed_compaction(&input).unwrap();
    assert_eq!(direct.plan().source_index_bytes, 0);
    assert_eq!(direct.plan().automatic_readback_bytes, 0);
    assert_eq!(indexed.plan().automatic_readback_bytes, 0);
    assert_eq!(indexed.plan().source_index_bytes, points.len() as u64 * 8);
    {
        let plain = direct.select(FULL).unwrap();
        assert!(plain.source_index_buffer().is_none());
        assert!(runtime.inspect_compacted_indices(&plain).is_err());
    }
    let retained = indexed.source_index_buffer().unwrap().clone();
    assert_eq!(retained.size(), points.len() as u64 * 8);
    assert_eq!(
        retained.usage(),
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC
    );

    // Test the XY footprint independently. This lattice is exact in both
    // the floating inputs and the Q10 snapped coordinates.
    let disk = |p: &[f32; 4]| p[0] * p[0] + p[1] * p[1] <= 16.0 && p[2].is_finite();
    let ellipse = indexed.select_ellipse(FULL, [Axis::X, Axis::Y]).unwrap();
    assert_eq!(ellipse.source_index_buffer(), Some(&retained));
    assert!(other.inspect_compacted_indices(&ellipse).is_err());
    verify_index(&runtime, &ellipse, &points, disk);
    assert_eq!(
        runtime
            .read_words(&ellipse.workspace.guard, 1, |v| v[0])
            .unwrap(),
        1
    );

    let invalid = SelectionBox {
        min: [f32::NAN; 3],
        max: [0.0; 3],
    };
    assert!(indexed.select(invalid).is_err());
    assert!(indexed.select_ellipse(FULL, [Axis::X, Axis::X]).is_err());
    assert_eq!(runtime.read_words(&retained, 1, |v| v[0]).unwrap(), 4);

    let empty = SelectionBox {
        min: [5.0; 3],
        max: [5.0; 3],
    };
    let cleared = indexed.select(empty).unwrap();
    assert_eq!(cleared.source_index_buffer(), Some(&retained));
    verify_index(&runtime, &cleared, &points, |_| false);

    // Queue another projection revision into the same backing allocation.
    // The next scatter must rebuild inverse membership even at fixed size.
    points.reverse();
    points[0] = [-1.0, 0.0, 0.0, 1.0];
    points[387 - 1] = [1.0, 0.0, 0.0, 1.0];
    runtime.queue_handle().write_buffer(
        &input.buffer,
        0,
        bytemuck::cast_slice(points.as_flattened()),
    );
    let left = SelectionBox {
        min: [-4.0; 3],
        max: [-1.0, 4.0, 4.0],
    };
    let right = SelectionBox {
        min: [1.0, -4.0, -4.0],
        max: [4.0; 3],
    };
    indexed.select(left).unwrap();
    let latest = indexed.select(right).unwrap();
    assert_eq!(latest.source_index_buffer(), Some(&retained));
    verify_index(&runtime, &latest, &points, |p| {
        (1.0..=4.0).contains(&p[0]) && p[2].is_finite()
    });

    let mut invalid_shape = input;
    invalid_shape.rows = 0;
    assert!(runtime.prepare_indexed_compaction(&invalid_shape).is_err());
}

#[test]
#[ignore = "paired max-row timing requires a working wgpu adapter and an isolated timing slot"]
fn source_index_paired_device_cost() {
    use std::time::Instant;
    let runtime = pollster::block_on(Runtime::new()).unwrap();
    let points: Vec<_> = (0..MAX_GPU_PAIRS)
        .map(|i| [(i % 8) as f32, 0.0, 0.0, 1.0])
        .collect();
    let input = projection(&runtime, &points);
    let mut plain = runtime.prepare_compaction(&input).unwrap();
    let mut indexed = runtime.prepare_indexed_compaction(&input).unwrap();
    for workspace in [&mut plain, &mut indexed] {
        workspace.select(FULL).unwrap();
    }
    runtime.wait().unwrap();
    let mut timings = [Vec::new(), Vec::new()];
    for i in 0..21 {
        let max = if i % 2 == 0 { 3.0 } else { 7.0 };
        let selection = SelectionBox {
            min: [0.0; 3],
            max: [max; 3],
        };
        let mut pair = [(0, &mut plain), (1, &mut indexed)];
        if i % 4 >= 2 {
            pair.reverse();
        }
        for (variant, workspace) in pair {
            let start = Instant::now();
            workspace.select(selection).unwrap();
            runtime.wait().unwrap();
            timings[variant].push(start.elapsed());
        }
    }
    for (variant, samples) in timings.iter_mut().enumerate() {
        samples.sort_unstable();
        eprintln!(
            "adapter={} variant={} rows={} indexedBytes={} p50Ms={:.3} p95Ms={:.3}",
            runtime.adapter.name,
            if variant == 0 { "plain" } else { "indexed" },
            MAX_GPU_PAIRS,
            if variant == 0 {
                0
            } else {
                indexed.plan().source_index_bytes
            },
            samples[10].as_secs_f64() * 1e3,
            samples[19].as_secs_f64() * 1e3,
        );
    }
    let result = indexed.select(FULL).unwrap();
    let inspected = runtime.inspect_compacted_indices(&result).unwrap();
    let baseline = plain.select(FULL).unwrap();
    assert_eq!(
        runtime.inspect_compacted_count(&baseline).unwrap(),
        inspected.len()
    );
    assert!(
        inspected
            .iter()
            .copied()
            .eq((0..MAX_GPU_PAIRS as u32).filter(|i| i % 8 <= 4))
    );
}
