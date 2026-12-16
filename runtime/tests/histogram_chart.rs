use viz_gpu::{LinkedSurface, ResidentProjection, Runtime, SelectionBox};
use viz_lang_compiler::{
    HistogramChart, LinkedDistribution, LinkedViewOptions, Program, gpu_kernel, parse, stdlib,
    verify,
};

const SIZE: [u32; 2] = [192, 160];
const CAMERA: [f32; 2] = [0.6, 0.45];
const CLOUD: [[f32; 3]; 7] = [
    [0.0, 0.0, 0.0],
    [0.125, 1.0, 1.0],
    [0.125, 0.5, 0.5],
    [0.875, 0.0, 0.25],
    [1.0, 1.0, 0.75],
    [0.875, 0.5, 0.25],
    [0.5, 0.5, 0.25],
];

fn admit(
    runtime: &mut Runtime,
    bins: u32,
    coordinates: &str,
    words: &[[f32; 3]],
) -> ResidentProjection {
    let source = format!(
        "chart cloud(x:f64,y:f64,z:f64) {{
            compute gpu; missing reject;
            link {{ projection x, y; histogram z, {bins}; }}
            scatter3d({coordinates});
        }}"
    );
    let program = parse(&source).unwrap();
    let report = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &report.facts, "cloud").unwrap();
    let words = words
        .iter()
        .flat_map(|row| row.map(f32::to_bits))
        .collect::<Vec<_>>();
    let plan = kernel.plan(&program["cloud"], &words, 0, true).unwrap();
    runtime
        .dispatch_linked_projection(&kernel, &plan, &words)
        .unwrap()
}

fn chart(projection: &ResidentProjection, counted: bool) -> HistogramChart {
    let standard = stdlib::linked("charts", "brush_fraction").unwrap();
    HistogramChart::compile(projection.plan(), counted, &standard, "brush_fraction").unwrap()
}

fn custom(projection: &ResidentProjection, coordinates: &str) -> HistogramChart {
    let program: Program = parse(&format!(
        "chart custom(bin:f64,bins:f64,total:f64,selected:f64) {{
            compute gpu;
            missing reject;
            scatter({coordinates}) when total > 0.0;
        }}"
    ))
    .unwrap();
    HistogramChart::compile(projection.plan(), false, &program, "custom").unwrap()
}

fn expected(points: &[[f32; 3]], bins: u32, brush: [f32; 4], slice: [f32; 2]) -> Vec<[f32; 4]> {
    if points.is_empty() {
        return vec![[0.0; 4]; bins as usize];
    }
    let mut lo =
        std::array::from_fn::<_, 3, _>(|i| points.iter().fold(f32::INFINITY, |a, p| a.min(p[i])));
    let mut hi = std::array::from_fn::<_, 3, _>(|i| {
        points.iter().fold(f32::NEG_INFINITY, |a, p| a.max(p[i]))
    });
    for i in 0..3 {
        if lo[i] == hi[i] {
            let delta = (lo[i].abs() * 0.05).max(1.0);
            lo[i] -= delta;
            hi[i] += delta;
        }
    }
    let mut counts = vec![[0u32; 2]; bins as usize];
    for point in points {
        let [x, y, z] = std::array::from_fn(|i| (point[i] - lo[i]) / (hi[i] - lo[i]));
        let bin = ((z * bins as f32).floor() as u32).min(bins - 1);
        counts[bin as usize][0] += 1;
        if x >= brush[0]
            && x <= brush[2]
            && y >= brush[1]
            && y <= brush[3]
            && z >= slice[0]
            && z <= slice[1]
        {
            counts[bin as usize][1] += 1;
        }
    }
    counts
        .into_iter()
        .enumerate()
        .map(|(bin, [all, selected])| {
            if all == 0 {
                [0.0; 4]
            } else {
                [
                    (bin as f32 + 0.5) / bins as f32,
                    selected as f32 / all as f32,
                    0.0,
                    1.0,
                ]
            }
        })
        .collect()
}

fn assert_marks(runtime: &Runtime, surface: &LinkedSurface, expected: &[[f32; 4]]) {
    let activity = surface.histogram_chart_activity().unwrap();
    let verified = runtime
        .inspect_histogram_chart(surface, activity.revision, None)
        .unwrap();
    assert_eq!(verified.guard, 0);
    assert_eq!(verified.readback_bytes, 8 + expected.len() as u64 * 16);
    assert_eq!(
        verified.plotted as usize,
        expected.iter().filter(|mark| mark[3] == 1.0).count()
    );
    assert_eq!(
        verified.marks.len(),
        if verified.plotted == 0 {
            0
        } else {
            expected.len()
        }
    );
    for (actual, expected) in verified.marks.iter().zip(expected) {
        for i in 0..4 {
            assert!(
                (actual[i] - expected[i]).abs() <= f32::EPSILON,
                "{actual:?} vs {expected:?}"
            );
        }
    }
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn guarded_secondary_does_not_hide_valid_marks_or_charge_primary_exports() {
    use viz_gpu::LinkedChartSlot::Secondary;
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let other = pollster::block_on(Runtime::new()).unwrap();
    let projection = admit(&mut runtime, 4, "x,y,z", &CLOUD);
    let mut surface = runtime
        .render_linked_plan(projection.resident(), projection.plan(), SIZE, CAMERA)
        .unwrap();
    let valid = chart(&projection, false);
    let invalid = custom(&projection, "0.5, 1.5");
    runtime
        .attach_histogram_chart(&mut surface, &valid, SIZE)
        .unwrap();
    let first = surface.histogram_chart_activity().unwrap();
    assert!(
        other
            .attach_histogram_chart_at(&mut surface, Secondary, &valid, SIZE)
            .is_err()
    );
    runtime
        .attach_histogram_chart_at(&mut surface, Secondary, &invalid, [193, 129])
        .unwrap();
    assert_eq!(surface.histogram_chart_activity().unwrap(), first);
    let resources = surface.histogram_charts();
    let (a, b) = (resources.primary.unwrap(), resources.secondary.unwrap());
    assert_eq!(
        resources.referenced_bytes,
        a.shared_histogram_bytes
            + a.shared_domain_bytes
            + a.additional_peak_bytes
            + b.additional_peak_bytes
    );
    assert_eq!(resources.shared_density_bytes, 0);
    assert!(
        runtime
            .inspect_histogram_chart_at(&surface, Secondary, first.revision, None)
            .is_err()
    );
    let guarded = runtime
        .inspect_histogram_chart_at(&surface, Secondary, None, None)
        .unwrap();
    assert_eq!((guarded.guard, guarded.plotted), (2, 0));
    assert!(guarded.marks.is_empty());
    let brush = [0., 0., 0.5, 1.];
    let slice = [0., 1.];
    runtime
        .set_linked_selection(&surface, brush, slice)
        .unwrap();
    assert_marks(&runtime, &surface, &expected(&CLOUD, 4, brush, slice));
    assert!(
        other
            .read_histogram_chart_rgba_at(&surface, Secondary)
            .is_err()
    );
    let pixels = runtime
        .read_histogram_chart_rgba_at(&surface, Secondary)
        .unwrap();
    assert_eq!(pixels.len(), 193 * 129 * 4);
    let activity = surface.histogram_chart_activity_at(Secondary).unwrap();
    assert_eq!(activity.inspection_bytes, guarded.readback_bytes);
    assert_eq!(activity.exports, 1);
    assert_eq!(activity.export_bytes, 193 * 129 * 4);
    assert_eq!(activity.export_staging_bytes, 1024 * 129);
    assert_eq!(surface.histogram_chart_activity().unwrap().exports, 0);
    let prior = activity.revision;
    runtime
        .attach_histogram_chart_at(&mut surface, Secondary, &valid, SIZE)
        .unwrap();
    assert!(
        runtime
            .inspect_histogram_chart_at(&surface, Secondary, prior, None)
            .is_err()
    );
    assert_eq!(
        surface
            .histogram_chart_activity_at(Secondary)
            .unwrap()
            .exports,
        0
    );
    runtime.detach_histogram_chart(&mut surface).unwrap();
    assert_eq!(surface.histogram_charts().primary, None);
    let valid = runtime
        .inspect_histogram_chart_at(&surface, Secondary, None, None)
        .unwrap();
    assert_eq!(valid.guard, 0);
    assert!(!valid.marks.is_empty());
}

#[test]
#[ignore = "requires native WebGPU"]
fn direct_consumer_checks_identity_brush_precision_and_replacement() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    eprintln!("histogram chart adapter: {:?}", runtime.adapter);
    for bins in [7, 128] {
        let projection = admit(&mut runtime, bins, "x,y,z", &CLOUD);
        let ordinary = chart(&projection, false);
        let mut surface = runtime
            .render_linked_plan(projection.resident(), projection.plan(), SIZE, CAMERA)
            .unwrap();
        assert!(
            runtime
                .attach_histogram_chart(&mut surface, &chart(&projection, true), SIZE)
                .is_err()
        );
        assert!(
            runtime
                .attach_histogram_chart(&mut surface, &ordinary, [127, 160])
                .is_err()
        );
        runtime
            .attach_histogram_chart(&mut surface, &ordinary, SIZE)
            .unwrap();

        assert!(
            surface
                .histogram_chart_texture()
                .unwrap()
                .usage()
                .contains(wgpu::TextureUsages::TEXTURE_BINDING)
        );
        let plan = surface.histogram_chart_plan().unwrap();
        assert_eq!(
            plan.additional_peak_bytes,
            32 * u64::from(bins) + 32 + 176 + 4 * 192 * 160
        );
        assert_eq!(plan.shared_histogram_bytes, u64::from(4 + 2 * bins) * 4);
        assert_eq!(plan.initial_upload_bytes, 176);
        assert_eq!(plan.update_upload_bytes, 0);
        assert_eq!(plan.automatic_readback_bytes, 0);
        assert_eq!(
            surface.histogram_chart_activity().unwrap().inspection_bytes,
            0
        );
        let full = expected(&CLOUD, bins, [0., 0., 1., 1.], [0., 1.]);
        assert_marks(&runtime, &surface, &full);
        let initial = surface.histogram_chart_activity().unwrap();
        assert_eq!(initial.additional_submissions, 1);
        assert_eq!(initial.updates, 1);
        if bins == 7 {
            let other_table = [CLOUD[0]; CLOUD.len()];
            let other_source = admit(&mut runtime, bins, "x,y,z", &other_table);
            let mut another = runtime
                .render_linked_plan(other_source.resident(), other_source.plan(), SIZE, CAMERA)
                .unwrap();
            runtime
                .attach_histogram_chart(&mut another, &ordinary, SIZE)
                .unwrap();
            assert!(
                runtime
                    .inspect_histogram_chart(&another, initial.revision, None)
                    .is_err()
            );
        }

        let brush = [0., 0., 0.5, 0.5];
        let slice = [0.25, 0.75];
        runtime
            .set_linked_selection(&surface, brush, slice)
            .unwrap();
        assert!(
            runtime
                .inspect_histogram_chart(&surface, initial.revision, Some(0))
                .is_err()
        );
        let exact = expected(&CLOUD, bins, brush, slice);
        assert_marks(&runtime, &surface, &exact);
        let activity = surface.histogram_chart_activity().unwrap();
        let inspected = runtime
            .inspect_histogram_chart(&surface, activity.revision, Some(bins / 2))
            .unwrap();
        assert_eq!(inspected.readback_bytes, 24);
        assert_eq!(inspected.start_bin, bins / 2);
        assert!(
            runtime
                .inspect_histogram_chart(&surface, activity.revision, Some(bins))
                .is_err()
        );
        let before = runtime.read_histogram_chart_rgba(&surface).unwrap();
        runtime.set_linked_camera(&surface, [0.7, 0.35]).unwrap();
        let after = runtime.read_histogram_chart_rgba(&surface).unwrap();
        assert_eq!(before, after);
        let rotated = surface.histogram_chart_activity().unwrap();
        assert_eq!(rotated.updates, 2);
        assert_eq!(rotated.dispatches, 6);
        assert_eq!(rotated.draws, 2);
        assert_eq!(rotated.revision, activity.revision);
        assert_eq!(rotated.inspection_bytes, activity.inspection_bytes + 24);

        let wrong_shape = admit(&mut runtime, bins, "x,y,z", &CLOUD[..5]);
        let wrong_kernel = admit(&mut runtime, bins, "y,x,z", &CLOUD);
        assert!(
            runtime
                .attach_histogram_chart(&mut surface, &chart(&wrong_shape, false), SIZE)
                .is_err()
        );
        assert!(
            runtime
                .attach_histogram_chart(&mut surface, &chart(&wrong_kernel, false), SIZE)
                .is_err()
        );
        assert_eq!(surface.histogram_chart_id(), Some(ordinary.id()));
        let edited = custom(&projection, "(bin+0.5)/bins, 1.0-selected/total");
        runtime
            .attach_histogram_chart(&mut surface, &edited, SIZE)
            .unwrap();
        assert_eq!(surface.histogram_chart_id(), Some(edited.id()));
        assert!(
            runtime
                .inspect_histogram_chart(&surface, rotated.revision, None)
                .is_err()
        );
        let reflected = exact
            .iter()
            .map(|&[x, y, z, w]| [x, if w == 1.0 { 1.0 - y } else { y }, z, w])
            .collect::<Vec<_>>();
        assert_marks(&runtime, &surface, &reflected);
        assert_ne!(before, runtime.read_histogram_chart_rgba(&surface).unwrap());
        assert_eq!(
            runtime.linked_stats(&surface).unwrap(),
            [CLOUD.len() as u32, 2]
        );

        let invalid = custom(&projection, "0.5, 1.5");
        runtime
            .attach_histogram_chart(&mut surface, &invalid, SIZE)
            .unwrap();
        let result = runtime
            .inspect_histogram_chart(&surface, None, None)
            .unwrap();
        assert_eq!((result.guard, result.plotted), (2, 0));
        assert!(result.marks.is_empty());
        runtime.detach_histogram_chart(&mut surface).unwrap();
        assert!(surface.histogram_chart_activity().is_none());
    }
}

#[test]
#[ignore = "requires native WebGPU"]
fn counted_consumer_tracks_same_size_reselection_empty_and_source_focus() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let projection = admit(&mut runtime, 4, "x,y,z", &CLOUD);
    let mut graph = runtime
        .prepare_linked_compaction_with_source_grid(
            &projection,
            SIZE,
            CAMERA,
            LinkedViewOptions {
                distribution: LinkedDistribution::Cumulative,
                equal_tail: false,
            },
            7,
        )
        .unwrap();
    let ordinary_peak = graph.plan().peak_resident_bytes;
    let consumer = chart(&projection, true);
    runtime
        .attach_compacted_histogram_chart(&mut graph, &consumer, SIZE)
        .unwrap();
    assert!(graph.surface().is_none());
    let plan = graph.plan();
    assert_eq!(
        plan.peak_resident_bytes - ordinary_peak,
        plan.histogram_chart.unwrap().additional_peak_bytes
    );
    assert_eq!(plan.automatic_readback_bytes, 0);
    assert!(
        plan.brush_stages()
            .any(|stage| stage == "pack resident histogram table")
    );

    let brush = [0., 0., 1., 1.];
    let slice = [0., 1.];
    let left = SelectionBox {
        min: [0., 0., 0.],
        max: [0.25, 1., 1.],
    };
    let right = SelectionBox {
        min: [0.75, 0., 0.],
        max: [1., 1., 1.],
    };
    runtime.select_linked_compaction(&mut graph, left).unwrap();
    let surface = graph.surface().unwrap();
    let first = surface.histogram_chart_activity().unwrap();
    assert_eq!(first.additional_submissions, 0);
    assert_eq!(first.inspection_bytes, 0);
    assert_marks(&runtime, surface, &expected(&CLOUD[..3], 4, brush, slice));
    let before = runtime.read_histogram_chart_rgba(surface).unwrap();
    runtime.set_linked_source_focus(surface, Some(1)).unwrap();
    assert_eq!(
        graph
            .surface()
            .unwrap()
            .histogram_chart_activity()
            .unwrap()
            .revision,
        first.revision
    );
    assert_eq!(runtime.read_histogram_chart_rgba(surface).unwrap(), before);

    runtime.select_linked_compaction(&mut graph, right).unwrap();
    let surface = graph.surface().unwrap();
    assert!(
        runtime
            .inspect_histogram_chart(surface, first.revision, None)
            .is_err()
    );
    assert_marks(&runtime, surface, &expected(&CLOUD[3..6], 4, brush, slice));
    assert_ne!(runtime.read_histogram_chart_rgba(surface).unwrap(), before);
    assert_eq!(runtime.linked_stats(surface).unwrap()[0], 3);
    let second = surface
        .histogram_chart_activity()
        .unwrap()
        .revision
        .unwrap();
    let zero_brush = [1., 0., 1., 1.];
    let zero_slice = [0., 0.25];
    runtime
        .set_linked_selection(surface, zero_brush, zero_slice)
        .unwrap();
    assert_eq!(runtime.linked_stats(surface).unwrap(), [3, 0]);
    assert_marks(
        &runtime,
        surface,
        &expected(&CLOUD[3..6], 4, zero_brush, zero_slice),
    );
    let brushed = surface
        .histogram_chart_activity()
        .unwrap()
        .revision
        .unwrap();
    assert_eq!(brushed.range, second.range);
    assert_eq!(brushed.histogram, second.histogram + 1);
    runtime.set_linked_selection(surface, brush, slice).unwrap();

    runtime
        .select_linked_compaction(
            &mut graph,
            SelectionBox {
                min: [0., 0., 0.],
                max: [0., 0., 0.],
            },
        )
        .unwrap();
    assert_marks(
        &runtime,
        graph.surface().unwrap(),
        &expected(&CLOUD[..1], 4, brush, slice),
    );
    runtime
        .select_linked_compaction(
            &mut graph,
            SelectionBox {
                min: [0., 0.875, 0.],
                max: [0., 1., 1.],
            },
        )
        .unwrap();
    assert_marks(
        &runtime,
        graph.surface().unwrap(),
        &expected(&[], 4, brush, slice),
    );
    let activity = graph.surface().unwrap().histogram_chart_activity().unwrap();
    assert_eq!(activity.updates, 6);
    assert_eq!(activity.draws, 6);
    assert_eq!(activity.dispatches, 18);
    assert_eq!(activity.revision.unwrap().range, 4);
    runtime
        .detach_compacted_histogram_chart(&mut graph)
        .unwrap();
    assert_eq!(graph.plan().peak_resident_bytes, ordinary_peak);
}

#[test]
#[ignore = "requires native WebGPU"]
fn producer_guard_and_wrong_owner_suppress_consumer() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let other = pollster::block_on(Runtime::new()).unwrap();
    let projection = admit(&mut runtime, 7, "x,y,z/x", &CLOUD);
    let mut surface = runtime
        .render_linked_plan(projection.resident(), projection.plan(), SIZE, CAMERA)
        .unwrap();
    let ordinary = chart(&projection, false);
    assert!(
        other
            .attach_histogram_chart(&mut surface, &ordinary, SIZE)
            .is_err()
    );
    runtime
        .attach_histogram_chart(&mut surface, &ordinary, SIZE)
        .unwrap();
    assert!(other.inspect_histogram_chart(&surface, None, None).is_err());
    assert!(other.read_histogram_chart_rgba(&surface).is_err());
    assert_eq!(
        surface.histogram_chart_activity().unwrap().inspection_bytes,
        0
    );
    let result = runtime
        .inspect_histogram_chart(&surface, None, Some(1))
        .unwrap();
    assert_eq!((result.guard, result.plotted), (1, 0));
    assert!(result.marks.is_empty());

    let mut counted = runtime
        .prepare_linked_compaction(&projection, SIZE, CAMERA)
        .unwrap();
    let counted_chart = chart(&projection, true);
    runtime
        .attach_compacted_histogram_chart(&mut counted, &counted_chart, SIZE)
        .unwrap();
    runtime
        .select_linked_compaction(
            &mut counted,
            SelectionBox {
                min: [0.; 3],
                max: [1.; 3],
            },
        )
        .unwrap();
    let result = runtime
        .inspect_histogram_chart(counted.surface().unwrap(), None, None)
        .unwrap();
    assert_eq!((result.guard, result.plotted), (1, 0));
    assert!(result.marks.is_empty());

    let upload = runtime
        .upload(
            &CLOUD
                .iter()
                .flat_map(|p| [p[0], p[1], p[2], 1.0].map(f32::to_bits))
                .collect::<Vec<_>>(),
            4,
        )
        .unwrap();
    let raw = runtime.projection_from_upload(upload).unwrap();
    let mut unchecked = runtime
        .render_linked_plan(&raw, projection.plan(), SIZE, CAMERA)
        .unwrap();
    assert!(
        runtime
            .attach_histogram_chart(&mut unchecked, &ordinary, SIZE)
            .is_err()
    );
}

#[test]
#[ignore = "requires native WebGPU and a quiet host"]
fn checked_histogram_chart_paired_queue_complete_cost() {
    use std::time::{Duration, Instant};
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let pairs = 15;
    let bins = 128;
    let target = [256, 192];
    let brush = [0.125, 0.125, 0.75, 0.75];
    let full = SelectionBox {
        min: [0.; 3],
        max: [1.; 3],
    };
    for side in [49, 256] {
        let points = (0..side * side)
            .map(|i| {
                [
                    (i % side) as f32 / (side - 1) as f32,
                    (i / side) as f32 / (side - 1) as f32,
                    (i % 32) as f32 / 31.0,
                ]
            })
            .collect::<Vec<_>>();
        let projection = admit(&mut runtime, bins, "x,y,z", &points);
        let mut control = runtime
            .prepare_linked_compaction(&projection, target, CAMERA)
            .unwrap();
        let mut treatment = runtime
            .prepare_linked_compaction(&projection, target, CAMERA)
            .unwrap();
        runtime
            .attach_compacted_histogram_chart(&mut treatment, &chart(&projection, true), target)
            .unwrap();
        let mut samples = [[Vec::new(), Vec::new()], [Vec::new(), Vec::new()]];
        for pair in 0..pairs + 3 {
            let mut graphs = [(0, &mut control), (1, &mut treatment)];
            if pair % 2 != 0 {
                graphs.reverse();
            }
            for (lane, graph) in graphs {
                let start = Instant::now();
                runtime.select_linked_compaction(graph, full).unwrap();
                runtime.wait().unwrap();
                let full_ms = start.elapsed();
                let current_brush = if pair % 2 != 0 {
                    [0.25, 0.25, 0.875, 0.875]
                } else {
                    brush
                };
                let start = Instant::now();
                runtime
                    .set_linked_selection(graph.surface().unwrap(), current_brush, [0., 1.])
                    .unwrap();
                runtime.wait().unwrap();
                let brush_ms = start.elapsed();
                if pair >= 3 {
                    samples[lane][0].push(full_ms);
                    samples[lane][1].push(brush_ms);
                }
            }
        }
        let stats = |values: &mut Vec<Duration>| {
            values.sort_unstable();
            [50, 95].map(|p| values[(p * values.len()).div_ceil(100) - 1].as_secs_f64() * 1000.0)
        };
        let plan = treatment.plan().histogram_chart.unwrap();
        let activity = treatment
            .surface()
            .unwrap()
            .histogram_chart_activity()
            .unwrap();
        assert_eq!(plan.automatic_readback_bytes, 0);
        assert_eq!(activity.inspection_bytes, 0);
        assert_eq!(activity.additional_submissions, 0);
        assert_eq!(activity.updates, 2 * (pairs + 3) as u64);
        let inspected = runtime
            .inspect_histogram_chart(treatment.surface().unwrap(), activity.revision, None)
            .unwrap();
        assert_eq!(inspected.guard, 0);
        assert!(inspected.plotted > 0);
        assert_eq!(
            runtime.linked_stats(control.surface().unwrap()).unwrap(),
            runtime.linked_stats(treatment.surface().unwrap()).unwrap()
        );
        eprintln!(
            "{} / {:?}, {} rows and {bins} bins ({pairs} pairs; ms p50/p95): control full {:?}, brush {:?}; companion full {:?}, brush {:?}; +{} logical bytes including color, {} explicit inspection bytes",
            runtime.adapter.name,
            runtime.adapter.backend,
            points.len(),
            stats(&mut samples[0][0]),
            stats(&mut samples[0][1]),
            stats(&mut samples[1][0]),
            stats(&mut samples[1][1]),
            plan.additional_peak_bytes,
            inspected.readback_bytes,
        );
    }
}
