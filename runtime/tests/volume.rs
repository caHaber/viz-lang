use viz_gpu::Runtime;
use viz_lang_compiler::{VolumeGrid, VolumeMetadata, VolumeView};

fn sampled_grid(dimensions: [u32; 3], values: Vec<f32>) -> VolumeGrid {
    let origin = [-3.0, 2.0, -10.0];
    let spacing = [2.0, 3.0, 0.5];
    VolumeGrid::new(
        VolumeMetadata {
            format: "viz-volume@1".into(),
            title: "Synthetic laminae".into(),
            provenance: "Deterministic test grid, no observations.".into(),
            data_kind: "synthetic".into(),
            frame: "local-cartesian-z-up".into(),
            order: "x-fastest".into(),
            sample_type: "float32-le".into(),
            spatial_units: "m".into(),
            value_units: "K anomaly".into(),
            dimensions,
            spacing,
            origin,
            extent: std::array::from_fn(|axis| {
                [
                    origin[axis],
                    origin[axis] + spacing[axis] * f64::from(dimensions[axis] - 1),
                ]
            }),
        },
        values,
    )
    .unwrap()
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn volume_retains_an_odd_grid_and_reads_texels_and_frames_explicitly() {
    let runtime = pollster::block_on(Runtime::new()).unwrap();
    let foreign = pollster::block_on(Runtime::new()).unwrap();
    let dimensions = [7, 5, 65];
    let [nx, ny, nz] = dimensions;
    let count = (nx * ny * nz) as usize;
    let mut values: Vec<_> = (0..count).map(|i| i as f32 / count as f32).collect();
    values[0] = -0.0;
    values[1] = f32::from_bits(1);
    let grid = sampled_grid(dimensions, values);
    let size = [257, 129];
    let mut volume = runtime.start_volume(&grid, size).unwrap();
    assert_eq!(volume.plan().dimensions, dimensions);
    assert_eq!(volume.plan().texture_bytes, (count * 4) as u64);
    assert_eq!(volume.plan().uniform_bytes, 64);
    assert_eq!(volume.plan().color_bytes, 257 * 129 * 4);
    assert_eq!(volume.plan().max_steps, 65);
    assert_eq!(volume.plan().automatic_readback_bytes, 0);
    assert_eq!(volume.view_upload_bytes(), 0);
    assert!(runtime.read_volume_rgba(&volume).is_err());
    assert!(runtime.volume_voxel(&volume, [nx, 0, 0]).is_err());
    assert!(runtime.volume_voxel(&volume, [0, ny, 0]).is_err());
    assert!(runtime.volume_voxel(&volume, [0, 0, nz]).is_err());
    for index in [[0, 0, 0], [1, 0, 0], [2, 3, 4], [6, 4, 64]] {
        assert_eq!(
            runtime.volume_voxel(&volume, index).unwrap().to_bits(),
            grid.voxel(index).unwrap().to_bits()
        );
    }
    let violation = foreign.volume_voxel(&volume, [0, 0, 0]).unwrap_err();
    assert!(violation.message.contains("different runtime device"));

    let mut view = VolumeView {
        yaw: 0.5,
        pitch: 0.28,
        zoom: 1.85,
        threshold: 0.25,
        opacity: 0.8,
        clip: None,
    };
    volume.draw(&view).unwrap();
    runtime.wait().unwrap();
    let full = runtime.read_volume_rgba(&volume).unwrap();
    assert_eq!(full.len(), (257 * 129 * 4) as usize);
    assert!(full.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    assert!(full.as_chunks::<4>().0.iter().any(|p| p[0] > 64));
    assert!(foreign.read_volume_rgba(&volume).is_err());

    view.clip = Some([2, 26]);
    volume.draw(&view).unwrap();
    let clipped = runtime.read_volume_rgba(&volume).unwrap();
    assert_ne!(full, clipped);
    view.yaw += 0.32;
    volume.draw(&view).unwrap();
    assert_ne!(clipped, runtime.read_volume_rgba(&volume).unwrap());
    assert_eq!(volume.render_submissions(), 3);
    assert_eq!(volume.view_upload_bytes(), 192);

    for clip in [Some([3, 0]), Some([0, nx])] {
        view.clip = clip;
        assert!(volume.draw(&view).is_err());
    }
    view.clip = None;
    view.threshold = f32::NAN;
    assert!(volume.draw(&view).is_err());
    assert_eq!(volume.render_submissions(), 3);
    assert_eq!(volume.view_upload_bytes(), 192);
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn tiny_and_constant_scalar_ranges_render_without_a_fixed_range_floor() {
    let runtime = pollster::block_on(Runtime::new()).unwrap();
    let mut view = VolumeView {
        yaw: 0.34,
        pitch: 0.19,
        zoom: 1.75,
        threshold: 0.0,
        opacity: 0.9,
        clip: None,
    };
    let values: Vec<_> = (0..27).map(|i| i as f32 / 26.0).collect();
    let standard = sampled_grid([3; 3], values.clone());
    let tiny = sampled_grid([3; 3], values.iter().map(|value| value * 1e-30).collect());
    let uniform = sampled_grid([3; 3], vec![1e-30; 27]);
    let size = [103, 73];
    let mut first = runtime.start_volume(&standard, size).unwrap();
    let mut second = runtime.start_volume(&tiny, size).unwrap();
    let mut constant = runtime.start_volume(&uniform, size).unwrap();

    first.draw(&view).unwrap();
    second.draw(&view).unwrap();
    let ordinary = runtime.read_volume_rgba(&first).unwrap();
    let narrow = runtime.read_volume_rgba(&second).unwrap();
    let max_difference = ordinary
        .iter()
        .zip(&narrow)
        .map(|(a, b)| a.abs_diff(*b))
        .max()
        .unwrap();
    assert!(
        max_difference <= 2,
        "equivalent narrow range differed by {max_difference}"
    );
    view.threshold = 1e-30;
    constant.draw(&view).unwrap();
    let lit = runtime.read_volume_rgba(&constant).unwrap();
    view.opacity = 0.0;
    constant.draw(&view).unwrap();
    let background = runtime.read_volume_rgba(&constant).unwrap();
    assert_ne!(lit, background);
    assert_eq!(
        runtime
            .volume_voxel(&constant, [1, 1, 1])
            .unwrap()
            .to_bits(),
        1e-30_f32.to_bits()
    );
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn parallel_rays_still_hit_the_thinnest_supported_slab() {
    let runtime = pollster::block_on(Runtime::new()).unwrap();
    let mut meta = sampled_grid([2; 3], vec![1.; 8]).metadata().clone();
    meta.origin = [0.; 3];
    meta.spacing = [1e-5, 1., 1.];
    meta.extent = meta.spacing.map(|s| [0., s]);
    let grid = VolumeGrid::new(meta, vec![1.; 8]).unwrap();
    // An odd raster has an exact centre ray parallel to the thin X slab.
    let mut scene = runtime.start_volume(&grid, [33, 33]).unwrap();
    scene
        .draw(&VolumeView {
            yaw: 0.,
            pitch: 0.,
            zoom: 1.,
            threshold: 1.,
            opacity: 1.,
            clip: None,
        })
        .unwrap();
    let rgba = runtime.read_volume_rgba(&scene).unwrap();
    let centre = (16 * 33 + 16) * 4;
    assert!(rgba[centre] > 200, "centre ray should hit the lit sample");
    assert!(rgba[centre - 4] < 32 && rgba[centre + 4] < 32);
}
