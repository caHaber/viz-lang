use viz_gpu::Runtime;
use viz_lang_compiler::{VolumeColumnPlan, VolumeColumnRequest, VolumeGrid, VolumeMetadata, parse};

fn volume(offset: f32) -> VolumeGrid {
    let dimensions = [7, 5, 3];
    let origin = [1e12, -2.0, 3.0];
    let spacing = [0.00015, 0.00025, 0.0005];
    let extent = std::array::from_fn(|axis| {
        [
            origin[axis],
            origin[axis] + f64::from(dimensions[axis] - 1) * spacing[axis],
        ]
    });
    let meta = VolumeMetadata {
        format: "viz-volume@1".into(),
        title: "Odd voxel grid".into(),
        provenance: "Synthetic index-coded values".into(),
        data_kind: "synthetic".into(),
        frame: "local-cartesian-z-up".into(),
        order: "x-fastest".into(),
        sample_type: "float32-le".into(),
        spatial_units: "km".into(),
        value_units: "K anomaly".into(),
        dimensions,
        spacing,
        origin,
        extent,
    };
    let mut values = Vec::new();
    for z in 0..3 {
        for y in 0..5 {
            for x in 0..7 {
                values.push((x + 100 * y + 10000 * z) as f32 + offset);
            }
        }
    }
    if offset == 0.0 {
        values[0] = -0.0;
    }
    VolumeGrid::new(meta, values).unwrap()
}

fn plan(grid: &VolumeGrid) -> VolumeColumnPlan {
    let source = grid.column_source();
    let program = parse(&source.local_chart_source()).unwrap();
    VolumeColumnPlan::compile(&source, &program, "voxel_profile").unwrap()
}

fn request(axis: u32, voxel: [u32; 3]) -> VolumeColumnRequest {
    VolumeColumnRequest {
        axis,
        voxel,
        expected_grid: None,
        expected_identity: None,
    }
}

#[test]
fn checked_recipe_pins_coordinates_units_and_selection_without_sample_rows() {
    let grid = volume(0.0);
    let plan = plan(&grid);
    assert_eq!(plan.axis_bytes, 60);
    assert_eq!(plan.selector_bytes, 16);
    assert_eq!(plan.range_bytes, 16);
    assert_eq!(plan.marks_bytes, 112);
    assert_eq!(plan.automatic_readback_bytes, 0);
    assert_eq!(plan.source.axis_positions()[2], {
        let [lo, hi] = grid.metadata().extent[0];
        ((grid.coordinates([2, 0, 0]).unwrap()[0] - lo) / (hi - lo)) as f32
    });
    assert_ne!(plan.source.axis_positions()[2], 2.0 / 6.0);
    let first = plan.select(&request(0, [1, 3, 2])).unwrap();
    let mut cursor = request(0, [4, 3, 2]);
    cursor.expected_identity = Some(first.id.clone());
    let last = plan.select(&cursor).unwrap();
    assert_eq!(first.id, last.id);
    assert_ne!(first.coordinates, last.coordinates);
    assert_eq!(last.coordinates, grid.coordinates([4, 3, 2]).unwrap());
    assert_ne!(plan.select(&request(0, [4, 1, 2])).unwrap().id, last.id);
    assert!(plan.select(&request(3, [0, 0, 0])).is_err());
    assert!(plan.select(&request(0, [7, 0, 0])).is_err());
    cursor.voxel[1] = 1;
    assert!(plan.select(&cursor).is_err());
    cursor.expected_identity = None;
    cursor.expected_grid = Some("other grid".into());
    assert!(plan.select(&cursor).is_err());
    for altered in [
        plan.source.local_chart_source().replace("\"km\"", "\"m\""),
        plan.source
            .local_chart_source()
            .replace("line(position, value)", "line(2.0*position, value)"),
    ] {
        assert!(
            VolumeColumnPlan::compile(&plan.source, &parse(&altered).unwrap(), "voxel_profile")
                .is_err()
        );
    }
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn texture_columns_keep_exact_samples_and_leave_volume_passes_untouched() {
    let runtime = pollster::block_on(Runtime::new()).unwrap();
    let other = pollster::block_on(Runtime::new()).unwrap();
    let grid = volume(0.0);
    let recipe = plan(&grid);
    let resident = runtime.start_volume(&grid, [192, 160]).unwrap();
    assert!(
        other
            .start_volume_column(&resident, &recipe, [192, 160])
            .is_err()
    );
    let mismatch = runtime.start_volume(&volume(1.0), [192, 160]).unwrap();
    assert!(
        runtime
            .start_volume_column(&mismatch, &recipe, [192, 160])
            .is_err()
    );
    let mut column = runtime
        .start_volume_column(&resident, &recipe, [192, 160])
        .unwrap();
    assert!(
        runtime
            .inspect_volume_column(&mut column, None, None)
            .is_err()
    );
    let mut prior = None;
    for axis in 0..3 {
        let selected = column.select(&request(axis, [0, 0, 0])).unwrap();
        let expected = selected.id.as_str();
        if let Some(prior) = prior.as_deref() {
            assert!(
                runtime
                    .inspect_volume_column(&mut column, Some(prior), None)
                    .is_err()
            );
        }
        let report = runtime
            .inspect_volume_column(&mut column, Some(expected), None)
            .unwrap();
        assert_eq!(report.status, 0);
        assert_eq!(report.readback_bytes, 4 + u64::from(selected.samples) * 4);
        let words = (0..selected.samples)
            .map(|index| {
                let mut voxel = [0, 0, 0];
                voxel[axis as usize] = index;
                grid.voxel(voxel).unwrap().to_bits()
            })
            .collect::<Vec<_>>();
        assert_eq!(report.words, words);
        let cursor = column
            .select(&request(axis, {
                let mut point = [0, 0, 0];
                point[axis as usize] = 1;
                point
            }))
            .unwrap();
        assert_eq!(cursor.id, selected.id);
        prior = Some(selected.id);
    }
    assert_eq!(column.activity().passes, 3);
    assert_eq!(column.activity().draws, 3);
    assert_eq!(column.activity().selector_upload_bytes, 48);
    assert_eq!(column.activity().cursor_updates, 3);
    assert_eq!(column.activity().automatic_readback_bytes, 0);
    assert_eq!(resident.render_submissions(), 0);
    assert!(
        other
            .inspect_volume_column(&mut column, None, None)
            .is_err()
    );
    let single = runtime
        .inspect_volume_column(&mut column, None, Some(0))
        .unwrap();
    assert_eq!(single.words, [(-0.0f32).to_bits()]);
    assert_eq!(single.readback_bytes, 8);
    assert!(
        runtime
            .read_volume_column_rgba(&column)
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| i16::from(pixel[2]) - i16::from(pixel[0]) > 30)
    );
    // The profile's texture binding retains its actual source after parent drop.
    drop(resident);
    column.select(&request(0, [0, 1, 1])).unwrap();
    assert_eq!(
        runtime
            .inspect_volume_column(&mut column, None, Some(1))
            .unwrap()
            .words,
        [10101.0f32.to_bits()]
    );
}
