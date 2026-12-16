use viz_gpu::Runtime;
use viz_lang_compiler::{Grid, VizResult, gpu_kernel, parse, verify};

fn rejects_foreign<T>(result: VizResult<T>) {
    let Err(error) = result else {
        panic!("accepted a GPU resource from a different runtime");
    };
    assert_eq!(error.code, "E_GPU_RUNTIME");
    assert!(
        error.message.contains("different runtime device"),
        "{error}"
    );
}

#[test]
#[ignore = "requires a working wgpu adapter"]
fn native_resident_paths_reject_foreign_buffers_and_targets() {
    let mut first = pollster::block_on(Runtime::new()).unwrap();
    let mut second = pollster::block_on(Runtime::new()).unwrap();
    let program = parse(
        "pub chart linked(x:f64, y:f64, z:f64) {
            compute gpu; missing reject;
            link { projection x,y; histogram z, 8; }
            scatter3d(x,y,z);
        }",
    )
    .unwrap();
    let verified = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &verified.facts, "linked").unwrap();
    let plan = kernel.plan_linked_rows(&program["linked"], 4).unwrap();
    let size = [256, 192];
    let angles = [0.6, 0.5];
    let words: Vec<_> = [
        [0.0_f32, 0.0, 0.0],
        [1.0, 0.0, 1.0],
        [0.0, 1.0, 1.0],
        [1.0, 1.0, 0.0],
    ]
    .into_iter()
    .flatten()
    .map(f32::to_bits)
    .collect();

    // Independently created native instances may reuse internal buffer IDs.
    // Give both devices the same allocation shape before testing crossings.
    let input = first.upload(&words, 3).unwrap();
    let other_input = second.upload(&words, 3).unwrap();
    rejects_foreign(second.dispatch_uploaded(&kernel, &input, None));
    rejects_foreign(second.projection_from_upload(first.upload(&[0; 4], 4).unwrap()));
    assert_eq!(input.buffer.size(), other_input.buffer.size());
    let native = first.dispatch_uploaded(&kernel, &input, None).unwrap();
    let other = second
        .dispatch_uploaded(&kernel, &other_input, None)
        .unwrap();
    assert_eq!(native.buffer.size(), other.buffer.size());
    rejects_foreign(second.read(&native));
    rejects_foreign(second.prepare_compaction(&native));
    rejects_foreign(second.render_linked_plan(&native, &plan, size, angles));
    assert_eq!(first.read(&native).unwrap().len(), 4);

    let linked = first
        .render_linked_plan(&native, &plan, size, angles)
        .unwrap();
    rejects_foreign(second.set_linked_brush(&linked, [0.0, 0.0, 0.5, 1.0]));
    rejects_foreign(second.set_linked_camera(&linked, angles));
    rejects_foreign(second.linked_stats(&linked));
    rejects_foreign(second.linked_histogram(&linked));
    rejects_foreign(second.read_linked_rgba(&linked));
    assert_eq!(first.linked_stats(&linked).unwrap(), [4, 4]);

    let grid = Grid {
        width: 2,
        height: 2,
        wire_step: 1,
        points: 4,
        triangles: 2,
    };
    rejects_foreign(second.surface(&native, &grid, size[0], size[1], angles[0], angles[1]));
    let surface = first
        .surface(&native, &grid, size[0], size[1], angles[0], angles[1])
        .unwrap();
    rejects_foreign(second.redraw_surface(&surface, angles[0], angles[1]));
    rejects_foreign(second.surface_domain(&surface));
    rejects_foreign(second.read_rgba(&surface));
    assert_eq!(first.surface_domain(&surface).unwrap(), [[0.0, 1.0]; 3]);
    assert_eq!(
        first.read_rgba(&surface).unwrap().len(),
        (size[0] * size[1] * 4) as usize
    );

    let malformed = first.upload(&[0; 3], 3).unwrap();
    assert!(first.projection_from_upload(malformed).is_err());
    let raw = [0, 0, 0, 1.0_f32.to_bits()];
    let owned = first
        .projection_from_upload(first.upload(&raw, 4).unwrap())
        .unwrap();
    assert_eq!(first.read(&owned).unwrap(), [raw]);
    assert!(first.prepare_compaction(&owned).is_ok());
}
