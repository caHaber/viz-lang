use serde_json::json;
use viz_lang_compiler::{Precision, VOLUME_WGSL, VolumeGrid, VolumeMetadata, VolumeView, hash};

fn metadata(dimensions: [u32; 3], origin: [f64; 3], spacing: [f64; 3]) -> VolumeMetadata {
    let extent: [[f64; 2]; 3] = std::array::from_fn(|i| {
        [
            origin[i],
            origin[i] + f64::from(dimensions[i] - 1) * spacing[i],
        ]
    });
    serde_json::from_value(json!({
        "format":"viz-volume@1","title":" Independent samples ","provenance":" Measured fixture ",
        "data_kind":"observed","frame":"local-cartesian-z-up","order":"x-fastest",
        "sample_type":"float32-le","spatial_units":"m","value_units":" K ",
        "dimensions":dimensions,"origin":origin,"spacing":spacing,"extent":extent,
    }))
    .unwrap()
}

fn example() -> VolumeGrid {
    let meta = metadata([2, 3, 4], [10.0, -20.0, 5.0], [0.5, 2.0, 1.0]);
    VolumeGrid::new(meta, (0..24).map(|i| i as f32 - 10.0).collect()).unwrap()
}

#[test]
fn x_fastest_sampling_preserves_centres_and_canonical_identity() {
    let grid = example();
    assert_eq!(grid.metadata().title, "Independent samples");
    assert_eq!(grid.metadata().provenance, "Measured fixture");
    assert_eq!(grid.metadata().value_units, "K");
    assert_eq!(grid.dimensions(), [2, 3, 4]);
    assert_eq!(grid.range(), [-10.0, 13.0]);
    assert_eq!(grid.voxel([1, 1, 2]).unwrap(), 5.0);
    assert_eq!(grid.coordinates([1, 1, 2]).unwrap(), [10.5, -18.0, 7.0]);
    assert_eq!(grid.coordinates([1, 2, 3]).unwrap(), [10.5, -16.0, 8.0]);
    for outside in [[2, 0, 0], [0, 3, 0], [0, 0, 4], [0, 0, u32::MAX]] {
        assert_eq!(grid.voxel(outside).unwrap_err().code, "E_VOLUME");
        assert_eq!(grid.coordinates(outside).unwrap_err().code, "E_VOLUME");
    }

    let mut equivalent = grid.metadata().clone();
    equivalent.title = format!("\u{feff}{} ", equivalent.title);
    equivalent.extent[1][0] += 1e-10;
    let same = VolumeGrid::new(equivalent, grid.values().to_vec()).unwrap();
    assert_eq!(same.id(), grid.id());
    assert_eq!(same.metadata().extent, grid.metadata().extent);
    let mut other_origin = grid.metadata().clone();
    other_origin.origin[0] += 1.0;
    other_origin.extent[0] = other_origin.extent[0].map(|value| value + 1.0);
    assert_ne!(
        VolumeGrid::new(other_origin, grid.values().to_vec())
            .unwrap()
            .id(),
        grid.id()
    );
}

#[test]
fn identity_and_range_preserve_signed_zero_and_small_float_words() {
    let meta = metadata([2, 2, 2], [-0.0, 0.0, 0.0], [1.0; 3]);
    let positive = VolumeGrid::new(meta.clone(), vec![0.0; 8]).unwrap();
    let mut values = vec![0.0; 8];
    values[4] = -0.0;
    let mixed = VolumeGrid::new(meta.clone(), values.clone()).unwrap();
    assert_ne!(positive.id(), mixed.id());
    assert_eq!(mixed.range().map(f32::to_bits), [(-0.0f32).to_bits(), 0]);
    assert_eq!(
        mixed.voxel([0, 0, 1]).unwrap().to_bits(),
        (-0.0f32).to_bits()
    );
    assert_eq!(mixed.metadata().origin[0].to_bits(), (-0.0f64).to_bits());
    values[4] = f32::from_bits(1);
    let tiny = VolumeGrid::new(meta, values).unwrap();
    assert_ne!(tiny.id(), mixed.id());
    assert_eq!(tiny.range()[1].to_bits(), 1);
}

#[test]
fn rejects_unrepresentable_adjacent_centres_and_invalid_inputs() {
    let collapsed = metadata([8; 3], [1e12, 0.0, 0.0], [3e-5; 3]);
    assert!(collapsed.extent[0][1] > collapsed.extent[0][0]);
    let error = VolumeGrid::new(collapsed, vec![0.0; 512]).unwrap_err();
    assert!(error.message.contains("adjacent sample centres"));

    let representable = metadata([8; 3], [1e12, 0.0, 0.0], [0.001; 3]);
    let grid = VolumeGrid::new(representable, vec![0.0; 512]).unwrap();
    for x in 1..8 {
        assert!(
            grid.coordinates([x - 1, 0, 0]).unwrap()[0] < grid.coordinates([x, 0, 0]).unwrap()[0]
        );
    }

    let default = metadata([2; 3], [0.0; 3], [1.0; 3]);
    let mut invalid = default.clone();
    invalid.frame = "other".into();
    assert!(VolumeGrid::new(invalid, vec![0.0; 8]).is_err());
    let mut invalid = default.clone();
    invalid.spatial_units = "feet".into();
    assert!(VolumeGrid::new(invalid, vec![0.0; 8]).is_err());
    let mut invalid = default.clone();
    invalid.provenance = " ".into();
    assert!(VolumeGrid::new(invalid, vec![0.0; 8]).is_err());
    let mut invalid = default.clone();
    invalid.extent[2][1] = 1.01;
    assert!(VolumeGrid::new(invalid, vec![0.0; 8]).is_err());
    let thin = metadata([2; 3], [0.0; 3], [1.0, 0.000001, 1.0]);
    assert!(VolumeGrid::new(thin, vec![0.0; 8]).is_err());
    assert!(VolumeGrid::new(default.clone(), vec![0.0; 7]).is_err());
    for bad in [f32::NAN, f32::INFINITY, 1e19] {
        let mut values = vec![0.0; 8];
        values[3] = bad;
        assert_eq!(
            VolumeGrid::new(default.clone(), values)
                .unwrap_err()
                .details
                .unwrap()["sample"],
            3
        );
    }
}

#[test]
fn retained_plan_matches_the_four_vec4_shader_abi() {
    let grid = example();
    let plan = grid.plan([800, 600]).unwrap();
    assert_eq!(plan.grid, grid.id());
    assert_eq!(plan.size, [800, 600]);
    assert_eq!(plan.dimensions, [2, 3, 4]);
    assert_eq!(plan.shader_hash, hash(&VOLUME_WGSL));
    assert_eq!(plan.precision, Precision::F32);
    assert_eq!(plan.texture_bytes, 24 * 4);
    assert_eq!(plan.uniform_bytes, 64);
    assert_eq!(plan.color_bytes, 800 * 600 * 4);
    assert_eq!(plan.max_steps, 64);
    assert_eq!(plan.automatic_readback_bytes, 0);
    let mut view = VolumeView {
        yaw: 0.5,
        pitch: -1.25,
        zoom: 1.75,
        threshold: 2.0,
        opacity: 0.75,
        clip: Some([1, 1]),
    };
    assert_eq!(
        plan.uniforms(&view).unwrap(),
        [
            0.5,
            -1.25,
            1.75,
            4.0 / 3.0,
            1.0 / 12.0,
            0.5,
            1.0 / 3.0,
            0.0,
            2.0,
            13.0,
            0.75,
            -10.0,
            1.0,
            1.0,
            0.5,
            64.0
        ]
    );
    view.clip = None;
    assert_eq!(&plan.uniforms(&view).unwrap()[12..], &[0.0, 0.0, 0.0, 64.0]);
    for bad in [Some([3, 0]), Some([1, 3])] {
        view.clip = bad;
        assert!(plan.uniforms(&view).is_err());
    }
    view.clip = None;
    for bad in [f32::NAN, f32::INFINITY, -11.0, 14.0] {
        view.threshold = bad;
        assert!(plan.uniforms(&view).is_err());
    }
    view.threshold = 2.0;
    assert!(
        plan.uniforms(&VolumeView {
            zoom: 0.0,
            ..view.clone()
        })
        .is_err()
    );
    assert!(
        plan.uniforms(&VolumeView {
            pitch: 1.5,
            ..view.clone()
        })
        .is_err()
    );
    assert!(
        plan.uniforms(&VolumeView {
            opacity: 1.1,
            ..view.clone()
        })
        .is_err()
    );
    assert!(
        plan.uniforms(&VolumeView {
            yaw: f32::NAN,
            ..view
        })
        .is_err()
    );
}

#[test]
fn raster_and_steps_are_bounded_independently_of_samples() {
    let grid = VolumeGrid::new(metadata([128, 2, 2], [0.0; 3], [1.0; 3]), vec![3.0; 512]).unwrap();
    let plan = grid.plan([4096, 1024]).unwrap();
    assert_eq!(plan.max_steps, 128);
    assert_eq!(plan.color_bytes, 4_194_304 * 4);
    let resized = plan.for_size([600, 800]).unwrap();
    assert_eq!(
        serde_json::to_value(&resized).unwrap(),
        serde_json::to_value(grid.plan([600, 800]).unwrap()).unwrap()
    );
    assert_eq!(resized.shader_hash, plan.shader_hash);
    let view = VolumeView {
        yaw: 0.5,
        pitch: 0.25,
        zoom: 1.85,
        threshold: 3.0,
        opacity: 1.0,
        clip: None,
    };
    assert_eq!(resized.uniforms(&view).unwrap()[3], 0.75);
    for bad in [[4096, 1025], [0, 32], [1, 4097], [u32::MAX, u32::MAX]] {
        assert!(grid.plan(bad).is_err());
        assert!(plan.for_size(bad).is_err());
    }
}

#[test]
fn surface_plan_keeps_texture_and_bounds_every_buffer() {
    use viz_lang_compiler::{VolumeStyle, stdlib, verify, volume_surface_shader};
    let ray = example().plan([640, 400]).unwrap();
    let surface = ray.for_style(VolumeStyle::Surface).unwrap();
    assert_eq!(surface.style(), VolumeStyle::Surface);
    assert_eq!(surface.texture_bytes, ray.texture_bytes);
    assert_eq!(surface.automatic_readback_bytes, 0);
    assert_eq!(surface.max_steps, 0);
    assert_eq!(surface.shader_hash, hash(&volume_surface_shader().unwrap()));
    assert_ne!(surface.shader_hash, ray.shader_hash);
    let mesh = surface.surface.as_ref().unwrap();
    assert_eq!(mesh.cells, [3, 4, 5]);
    assert_eq!(mesh.dispatch, [1, 1, 2]);
    assert_eq!(mesh.point_bytes, 3 * 4 * 5 * 32);
    assert_eq!(mesh.edge_bytes, 4 * (3 * 4 + 2 * 2 * 4 + 2 * 3 * 3));
    assert_eq!(mesh.indirect_bytes, 16);
    assert_eq!(mesh.depth_bytes, 640 * 400 * 4);
    let small = surface.for_size([7, 5]).unwrap();
    assert_eq!(small.surface.as_ref().unwrap().depth_bytes, 7 * 5 * 4);
    assert_eq!(
        small.surface.as_ref().unwrap().point_bytes,
        mesh.point_bytes
    );
    for (name, id) in [
        ("level_crossing", &mesh.level_crossing_id),
        ("surface_lighting", &mesh.surface_lighting_id),
    ] {
        let program = stdlib::linked("geometry", name).unwrap();
        assert_eq!(&verify(&program).unwrap().facts[name].id, id);
    }
    let back = surface.for_style(VolumeStyle::RayMarch).unwrap();
    assert_eq!(hash(&ray), hash(&back));
    assert!(!serde_json::to_string(&back).unwrap().contains("surface"));
    let view = VolumeView {
        yaw: 0.,
        pitch: 0.,
        zoom: 1.,
        threshold: 0.,
        opacity: 1.,
        clip: None,
    };
    assert_eq!(
        surface.uniforms(&view).unwrap()[7],
        (2 + 3 * 256 + 4 * 65536) as f32
    );
    assert_eq!(ray.uniforms(&view).unwrap()[7], 0.);
}
