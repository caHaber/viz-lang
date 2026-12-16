use viz_gpu::Runtime;
use viz_lang_compiler::{VolumeGrid, VolumeMetadata, VolumeStyle, VolumeView};

fn planar_grid(dimensions: [u32; 3]) -> VolumeGrid {
    let [nx, ny, nz] = dimensions;
    let spacing = [0.5, 1.5, 2.0];
    let values = (0..nx * ny * nz)
        .map(|linear| (linear / nx % ny) as f32 - (ny / 2) as f32)
        .collect();
    VolumeGrid::new(
        VolumeMetadata {
            format: "viz-volume@1".into(),
            title: "Planar resident surface".into(),
            provenance: "Synthetic axis-aligned scalar gradient.".into(),
            data_kind: "synthetic".into(),
            frame: "local-cartesian-z-up".into(),
            order: "x-fastest".into(),
            sample_type: "float32-le".into(),
            spatial_units: "m".into(),
            value_units: "K".into(),
            dimensions,
            spacing,
            origin: [0.0; 3],
            extent: std::array::from_fn(|a| [0.0, spacing[a] * f64::from(dimensions[a] - 1)]),
        },
        values,
    )
    .unwrap()
}

fn view() -> VolumeView {
    VolumeView {
        yaw: 0.57,
        pitch: 0.33,
        zoom: 1.8,
        threshold: 0.0,
        opacity: 0.83,
        clip: None,
    }
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn surface_draws_are_lazy_and_reuse_geometry_across_camera_clip_and_styles() {
    let rt = pollster::block_on(Runtime::new()).unwrap();
    let foreign = pollster::block_on(Runtime::new()).unwrap();
    let grid = planar_grid([5, 7, 9]);
    let size = [109, 75];
    let style = VolumeStyle::Surface;
    let mut resident = rt.start_volume(&grid, size).unwrap();
    let mut view = view();
    let ray_shader = resident.plan().shader_hash.clone();

    assert!(resident.plan().surface.is_none());
    assert_eq!(resident.surface_bytes(), 0);
    assert_eq!(resident.surface_extractions(), 0);
    assert!(rt.inspect_volume_surface(&resident).is_err());

    view.clip = Some([3, 0]);
    assert!(resident.draw_style(&view, style).is_err());
    assert!(resident.plan().surface.is_none());
    assert_eq!(resident.surface_bytes(), 0);
    assert_eq!(resident.render_submissions(), 0);
    view.clip = None;
    resident.draw(&view).unwrap();
    let ray_image = rt.read_volume_rgba(&resident).unwrap();
    assert_eq!(resident.surface_bytes(), 0);

    resident.draw_style(&view, style).unwrap();
    let surface = resident.plan().surface.as_ref().unwrap();
    assert_ne!(resident.plan().shader_hash, ray_shader);
    assert_eq!(resident.plan().texture_bytes, 5 * 7 * 9 * 4);
    assert_eq!(resident.plan().color_bytes, 109 * 75 * 4);
    assert_eq!(resident.plan().automatic_readback_bytes, 0);
    assert_eq!(resident.plan().max_steps, 0);
    assert_eq!(surface.cells, [6, 8, 10]);
    assert_eq!(surface.dispatch, [2, 2, 3]);
    assert_eq!(surface.indirect_bytes, 16);
    assert_eq!(surface.point_bytes, 6 * 8 * 10 * 32);
    assert_eq!(surface.edge_bytes, (4 * 7 * 9 + 5 * 6 * 9 + 5 * 7 * 8) * 4);
    assert_eq!(surface.depth_bytes, 109 * 75 * 4);
    assert_eq!(surface.depth_format, "depth24plus");
    let mesh_bytes =
        surface.point_bytes + surface.edge_bytes + surface.indirect_bytes + surface.depth_bytes;
    assert_eq!(resident.surface_bytes(), mesh_bytes);
    assert_eq!(resident.surface_extractions(), 1);
    assert_eq!(resident.surface_draws(), 1);
    assert_eq!(rt.inspect_volume_surface(&resident).unwrap(), 45);
    assert!(
        foreign
            .inspect_volume_surface(&resident)
            .unwrap_err()
            .message
            .contains("different runtime device")
    );
    let first = rt.read_volume_rgba(&resident).unwrap();
    assert_eq!(first.len(), ray_image.len());
    assert_ne!(first, ray_image);

    view.yaw += 0.2;
    view.clip = Some([2, 3]);
    resident.draw_style(&view, style).unwrap();
    assert_eq!(resident.surface_extractions(), 1);
    assert_eq!(resident.surface_draws(), 2);
    assert_eq!(rt.inspect_volume_surface(&resident).unwrap(), 45);
    assert_ne!(rt.read_volume_rgba(&resident).unwrap(), first);

    resident.draw_style(&view, VolumeStyle::RayMarch).unwrap();
    assert_eq!(resident.plan().shader_hash, ray_shader);
    assert_eq!(resident.surface_bytes(), mesh_bytes);
    assert!(rt.inspect_volume_surface(&resident).is_err());
    resident.draw_style(&view, style).unwrap();
    assert_eq!(resident.surface_extractions(), 1);
    assert_eq!(resident.surface_draws(), 3);

    // Geometry is cache-keyed on the exact binary32 level.
    view.threshold = -0.0;
    resident.draw_style(&view, style).unwrap();
    assert_eq!(resident.surface_extractions(), 2);
    assert_eq!(rt.inspect_volume_surface(&resident).unwrap(), 45);
    view.threshold = grid.range()[0];
    resident.draw_style(&view, style).unwrap();
    assert_eq!(resident.surface_extractions(), 3);
    assert_eq!(rt.inspect_volume_surface(&resident).unwrap(), 0);
    assert_ne!(rt.read_volume_rgba(&resident).unwrap(), first);
    view.threshold = grid.range()[1];
    resident.draw_style(&view, style).unwrap();
    assert_eq!(resident.surface_extractions(), 4);
    assert_eq!(rt.inspect_volume_surface(&resident).unwrap(), 45);

    let frames = resident.render_submissions();
    view.threshold = f32::NAN;
    assert!(resident.draw_style(&view, style).is_err());
    assert_eq!(resident.render_submissions(), frames);
    assert_eq!(resident.view_upload_bytes(), 64 * frames);
    assert_eq!(resident.surface_bytes(), mesh_bytes);
    assert_eq!(rt.inspect_volume_surface(&resident).unwrap(), 45);
    assert_eq!(
        rt.volume_voxel(&resident, [2, 3, 5]).unwrap().to_bits(),
        0.0f32.to_bits()
    );

    let thin = planar_grid([2, 3, 17]);
    let mut other = rt.start_volume(&thin, [77, 51]).unwrap();
    other.draw_style(&self::view(), style).unwrap();
    assert_eq!(rt.inspect_volume_surface(&other).unwrap(), 34);
    assert_eq!(rt.inspect_volume_surface(&resident).unwrap(), 45);
    assert_eq!(other.surface_extractions(), 1);
}
