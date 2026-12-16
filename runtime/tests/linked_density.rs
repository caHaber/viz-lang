use std::time::{Duration, Instant};
use viz_gpu::{Runtime, SelectionBox};
use viz_lang_compiler::{LinkedViewOptions, gpu_kernel, parse, verify};

const FULL: SelectionBox = SelectionBox {
    min: [0.; 3],
    max: [1.; 3],
};

fn samples(mut times: Vec<Duration>) -> [f64; 2] {
    times.sort_unstable();
    [50, 95].map(|percentile| {
        times[(times.len() * percentile).div_ceil(100) - 1].as_secs_f64() * 1000.0
    })
}

#[test]
#[ignore = "requires a native wgpu adapter and a quiet host for timing"]
fn projection_density_paired_queue_complete_cost() {
    let source = r#"
        chart field(x:f64,y:f64,z:f64) {
            missing reject; compute gpu;
            link { projection x, y; histogram z, 16; }
            scatter3d(x,y,z);
        }
    "#;
    let program = parse(source).unwrap();
    let report = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &report.facts, "field").unwrap();
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let pairs = std::env::var("VIZ_LINKED_DENSITY_PAIRS")
        .ok()
        .map_or(11, |raw| {
            let count: usize = raw.parse().expect("VIZ_LINKED_DENSITY_PAIRS is an integer");
            assert!((1..=31).contains(&count));
            count
        });
    for side in [49usize, 1024] {
        for clustered in [false, true] {
            let n = side * side;
            let data: Vec<_> = (0..n)
                .flat_map(|i| {
                    let point = if clustered {
                        [0.5; 3]
                    } else {
                        [
                            (i % side) as f32 / (side - 1) as f32,
                            (i / side) as f32 / (side - 1) as f32,
                            (i % 16) as f32 / 15.,
                        ]
                    };
                    point.map(f32::to_bits)
                })
                .collect();
            let plan = kernel.plan(&program["field"], &data, 0, true).unwrap();
            let retained = runtime
                .dispatch_linked_projection(&kernel, &plan, &data)
                .unwrap();
            let view = [256, 192];
            let angles = [0.6, 0.4];
            let mut plain = runtime
                .prepare_linked_compaction(&retained, view, angles)
                .unwrap();
            let mut density = runtime
                .prepare_linked_compaction_with_density(
                    &retained,
                    view,
                    angles,
                    LinkedViewOptions::default(),
                    None,
                )
                .unwrap();
            assert_eq!(
                density.plan().peak_resident_bytes - plain.plan().peak_resident_bytes,
                8216
            );
            for graph in [&mut plain, &mut density] {
                runtime.select_linked_compaction(graph, FULL).unwrap();
                runtime
                    .set_linked_selection(
                        graph.surface().unwrap(),
                        [0.25, 0.25, 0.75, 0.75],
                        [0., 1.],
                    )
                    .unwrap();
                runtime.wait().unwrap();
            }
            let mut full = [Vec::new(), Vec::new()];
            let mut brush = [Vec::new(), Vec::new()];
            let mut camera = [Vec::new(), Vec::new()];
            for pair in 0..pairs {
                let mut variants = [(0, &mut plain), (1, &mut density)];
                if pair / 2 % 2 == 1 {
                    variants.reverse();
                }
                for (variant, graph) in variants {
                    let start = Instant::now();
                    runtime.select_linked_compaction(graph, FULL).unwrap();
                    runtime.wait().unwrap();
                    full[variant].push(start.elapsed());
                    let surface = graph.surface().unwrap();
                    let start = Instant::now();
                    let brush_bounds = if pair % 2 == 0 {
                        [0.125, 0.125, 0.625, 0.625]
                    } else {
                        [0.25, 0.25, 0.75, 0.75]
                    };
                    runtime
                        .set_linked_selection(surface, brush_bounds, [0.2, 0.8])
                        .unwrap();
                    runtime.wait().unwrap();
                    brush[variant].push(start.elapsed());
                    let start = Instant::now();
                    runtime
                        .set_linked_camera(surface, [0.6 + pair as f32 / 50., 0.4])
                        .unwrap();
                    runtime.wait().unwrap();
                    camera[variant].push(start.elapsed());
                }
            }
            let surface = density.surface().unwrap();
            let state = surface.density_activity().unwrap();
            assert_eq!(state.full_dispatches, (pairs + 1) as u64);
            assert_eq!(state.brush_dispatches, (pairs + 1) as u64);
            assert_eq!(state.draws, (pairs * 3 + 2) as u64);
            assert_eq!(state.automatic_readback_bytes, 0);
            assert_eq!(state.inspection_bytes, 0);
            let center = runtime
                .inspect_linked_density_cell(surface, [16, 16], Some(state.revision))
                .unwrap();
            if clustered {
                assert_eq!((center.all, center.selected), (n as u32, n as u32));
            } else {
                assert!(center.all > 0 && center.selected < center.all);
            }
            assert_eq!(center.bytes, 12);
            for (((label, full), brush), camera) in ["points", "density"]
                .into_iter()
                .zip(full)
                .zip(brush)
                .zip(camera)
            {
                eprintln!(
                    "{} rows={n} clustered={clustered} mode={label} queue_ms_p50_p95 full={:?} brush={:?} camera={:?}",
                    runtime.adapter.name,
                    samples(full),
                    samples(brush),
                    samples(camera),
                );
            }
        }
    }
}
