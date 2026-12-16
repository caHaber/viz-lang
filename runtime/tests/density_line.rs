use viz_gpu::{DensityLine, LinkedSurface, ResidentProjection, Runtime, SelectionBox};
use viz_lang_compiler::{HistogramChart, LinkedViewOptions, gpu_kernel, parse, stdlib, verify};

const SIZE: [u32; 2] = [192, 160];
const CAMERA: [f32; 2] = [0.6, 0.45];
const CLOUD: [[f32; 3]; 10] = [
    [0.0, 0.0, 0.0],
    [0.0, 1.0, 0.5],
    [0.0, 0.5, 0.5],
    [0.03125, 0.4, 0.5],
    [0.125, 0.75, 1.0],
    [0.875, 0.0, 0.0],
    [1.0, 1.0, 1.0],
    [0.75, 1.0, 0.5],
    [0.875, 0.25, 0.25],
    [0.75, 0.6, 0.75],
];
const FULL: SelectionBox = SelectionBox {
    min: [0.; 3],
    max: [1.; 3],
};

fn admit(runtime: &mut Runtime, coordinates: &str, points: &[[f32; 3]]) -> ResidentProjection {
    let source = format!(
        "chart cloud(x:f64,y:f64,z:f64) {{
            compute gpu; missing reject;
            link {{ projection z, x; histogram y, 7; }}
            scatter3d({coordinates});
        }}"
    );
    let program = parse(&source).unwrap();
    let report = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &report.facts, "cloud").unwrap();
    let plan = kernel
        .plan_linked_rows(&program["cloud"], points.len())
        .unwrap();
    let words = points
        .iter()
        .flat_map(|row| row.map(f32::to_bits))
        .collect::<Vec<_>>();
    runtime
        .dispatch_linked_projection(&kernel, &plan, &words)
        .unwrap()
}

fn consumer(projection: &ResidentProjection, counted: bool) -> HistogramChart {
    HistogramChart::compile_density_line(
        projection.plan(),
        counted,
        &stdlib::linked("charts", "brush_fraction").unwrap(),
        "brush_fraction",
    )
    .unwrap()
}

fn oracle(
    points: &[[f32; 3]],
    line: DensityLine,
    brush: [f32; 4],
    slice: [f32; 2],
) -> [[u32; 2]; 32] {
    let mut counts = [[0u32; 2]; 32];
    if points.is_empty() {
        return counts;
    }
    let limits = [2, 0, 1].map(|axis| {
        let lo = points.iter().map(|p| p[axis]).fold(f32::INFINITY, f32::min);
        let hi = points
            .iter()
            .map(|p| p[axis])
            .fold(f32::NEG_INFINITY, f32::max);
        if lo == hi {
            let delta = 1.0f32.max(lo.abs() * 0.05);
            [lo - delta, hi + delta]
        } else {
            [lo, hi]
        }
    });
    for point in points {
        let [x, y, z] = std::array::from_fn(|axis| {
            let [lo, hi] = limits[axis];
            ((point[[2, 0, 1][axis]] - lo) / (hi - lo)).clamp(0.0, 1.0)
        });
        let bin = |v: f32| ((v * 32.0).floor() as usize).min(31);
        let slot = match line {
            DensityLine::Row(index) if bin(y) == index as usize => bin(x),
            DensityLine::Column(index) if bin(x) == index as usize => bin(y),
            _ => continue,
        };
        counts[slot][0] += 1;
        if x >= brush[0]
            && x <= brush[2]
            && y >= brush[1]
            && y <= brush[3]
            && z >= slice[0]
            && z <= slice[1]
        {
            counts[slot][1] += 1;
        }
    }
    counts
}

fn check(runtime: &Runtime, surface: &LinkedSurface, counts: [[u32; 2]; 32], line: DensityLine) {
    let state = surface.histogram_chart_activity().unwrap();
    let snapshot = runtime
        .inspect_histogram_chart(surface, state.revision, None)
        .unwrap();
    let plotted = counts.iter().filter(|c| c[0] > 0).count();
    assert_eq!(snapshot.guard, 0);
    assert_eq!(snapshot.density_line, Some(line));
    assert_eq!(snapshot.readback_bytes, 520);
    assert_eq!(snapshot.plotted as usize, plotted);
    assert_eq!(snapshot.marks.len(), if plotted == 0 { 0 } else { 32 });
    for (slot, &coordinates) in snapshot.marks.iter().enumerate() {
        let [total, selected] = counts[slot];
        let expected = if total == 0 {
            [0.; 4]
        } else {
            [
                (slot as f32 + 0.5) / 32.,
                selected as f32 / total as f32,
                0.,
                1.,
            ]
        };
        assert_eq!(coordinates, expected, "{line:?}, slot {slot}");
    }
    let slot = counts.iter().position(|c| c[0] > 0).unwrap_or(0);
    let observed = runtime
        .inspect_histogram_chart_counts(surface, state.revision, slot as u32)
        .unwrap();
    assert_eq!(observed.counts, Some(counts[slot]));
    assert_eq!(observed.readback_bytes, 32);
}

#[test]
#[ignore = "requires native WebGPU"]
fn density_line_normalized_axes_movement_and_owner() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let projection = admit(&mut runtime, "x,y,z", &CLOUD);
    let recipe = consumer(&projection, false);
    let mut direct = runtime
        .render_linked_plan_with_density(
            projection.resident(),
            projection.plan(),
            SIZE,
            CAMERA,
            LinkedViewOptions::default(),
        )
        .unwrap();
    let mut points = runtime
        .render_linked_plan(projection.resident(), projection.plan(), SIZE, CAMERA)
        .unwrap();
    let row = DensityLine::Row(0);
    assert!(
        runtime
            .attach_density_line_chart(&mut points, &recipe, row, SIZE)
            .is_err()
    );
    assert!(
        runtime
            .attach_histogram_chart(&mut direct, &recipe, SIZE)
            .is_err()
    );
    assert!(
        runtime
            .attach_density_line_chart(&mut direct, &recipe, DensityLine::Column(32), SIZE)
            .is_err()
    );
    let other = pollster::block_on(Runtime::new()).unwrap();
    assert!(
        other
            .attach_density_line_chart(&mut direct, &recipe, row, SIZE)
            .is_err()
    );
    runtime
        .attach_density_line_chart(&mut direct, &recipe, row, SIZE)
        .unwrap();
    let plan = direct.histogram_chart_plan().unwrap();
    assert_eq!(plan.bins, 32);
    assert_eq!(plan.selector_bytes, 4);
    assert_eq!(plan.shared_density_bytes, 8216);
    assert_eq!(plan.shared_histogram_bytes, 0);
    assert_eq!(plan.initial_upload_bytes, 180);
    assert_eq!(plan.additional_peak_bytes - plan.color_bytes, 1236);
    assert_eq!(plan.automatic_readback_bytes, 0);
    assert_eq!(
        direct.histogram_chart_activity().unwrap().inspection_bytes,
        0
    );

    let brush = [0., 0., 0.5, 1.];
    let slice = [0., 0.5];
    runtime.set_linked_selection(&direct, brush, slice).unwrap();
    check(&runtime, &direct, oracle(&CLOUD, row, brush, slice), row);
    let parent = direct.density_activity().unwrap();
    let revision = direct.histogram_chart_activity().unwrap().revision;
    let row_pixels = runtime.read_histogram_chart_rgba(&direct).unwrap();
    let column = DensityLine::Column(16);
    runtime.set_density_line_chart(&direct, column).unwrap();
    assert_eq!(direct.density_activity().unwrap(), parent);
    assert!(
        runtime
            .inspect_histogram_chart(&direct, revision, None)
            .is_err()
    );
    check(
        &runtime,
        &direct,
        oracle(&CLOUD, column, brush, slice),
        column,
    );
    assert_ne!(
        runtime.read_histogram_chart_rgba(&direct).unwrap(),
        row_pixels
    );

    let state = direct.histogram_chart_activity().unwrap();
    assert_eq!(state.selector_upload_bytes, 4);
    assert_eq!(state.revision.unwrap().density, revision.unwrap().density);
    assert_eq!(state.revision.unwrap().line, revision.unwrap().line + 1);
    assert_eq!(state.additional_submissions, 2);
    assert!(other.set_density_line_chart(&direct, row).is_err());
    runtime.set_density_line_chart(&direct, column).unwrap();
    runtime.set_linked_camera(&direct, [0.7, 0.6]).unwrap();
    assert_eq!(direct.histogram_chart_activity().unwrap(), state);

    let last = DensityLine::Column(31);
    runtime.set_density_line_chart(&direct, last).unwrap();
    check(&runtime, &direct, oracle(&CLOUD, last, brush, slice), last);
    let empty = DensityLine::Row(4);
    runtime.set_density_line_chart(&direct, empty).unwrap();
    check(
        &runtime,
        &direct,
        oracle(&CLOUD, empty, brush, slice),
        empty,
    );
}

#[test]
#[ignore = "requires native WebGPU"]
fn density_line_compacted_replacement_and_guard() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let projection = admit(&mut runtime, "x,y,z", &CLOUD);
    let recipe = consumer(&projection, true);
    let mut graph = runtime
        .prepare_linked_compaction_with_density(
            &projection,
            SIZE,
            CAMERA,
            LinkedViewOptions::default(),
            None,
        )
        .unwrap();
    let line = DensityLine::Row(0);
    runtime
        .attach_compacted_density_line_chart(&mut graph, &recipe, line, SIZE)
        .unwrap();
    let plan = graph.plan();
    assert!(
        plan.stages()
            .any(|pass| pass == "pack resident density line")
    );
    let brush = [0., 0., 1., 1.];
    let slice = [0., 1.];
    runtime
        .select_linked_compaction(
            &mut graph,
            SelectionBox {
                max: [0.25, 1., 1.],
                ..FULL
            },
        )
        .unwrap();
    let left = graph.surface().unwrap();
    check(
        &runtime,
        left,
        oracle(&CLOUD[..5], line, brush, slice),
        line,
    );
    let prior = left.histogram_chart_activity().unwrap().revision;
    runtime
        .select_linked_compaction(
            &mut graph,
            SelectionBox {
                min: [0.75, 0., 0.],
                ..FULL
            },
        )
        .unwrap();
    let right = graph.surface().unwrap();
    assert!(runtime.inspect_histogram_chart(right, prior, None).is_err());
    check(
        &runtime,
        right,
        oracle(&CLOUD[5..], line, brush, slice),
        line,
    );
    let state = right.histogram_chart_activity().unwrap();
    assert_eq!(state.additional_submissions, 0);
    assert_eq!(state.revision.unwrap().range, 2);
    runtime
        .select_linked_compaction(
            &mut graph,
            SelectionBox {
                min: [2.; 3],
                max: [3.; 3],
            },
        )
        .unwrap();
    check(
        &runtime,
        graph.surface().unwrap(),
        oracle(&[], line, brush, slice),
        line,
    );

    let guarded = admit(&mut runtime, "x,y,z/x", &CLOUD);
    let mut surface = runtime
        .render_linked_plan_with_density(
            guarded.resident(),
            guarded.plan(),
            SIZE,
            CAMERA,
            LinkedViewOptions::default(),
        )
        .unwrap();
    runtime
        .attach_density_line_chart(&mut surface, &consumer(&guarded, false), line, SIZE)
        .unwrap();
    let receipt = runtime
        .inspect_histogram_chart_counts(&surface, None, 0)
        .unwrap();
    assert_eq!(receipt.guard, 1);
    assert!(receipt.marks.is_empty());
    assert_eq!(receipt.counts, None);
}

#[test]
#[ignore = "requires a quiet native WebGPU device"]
fn density_line_queue_complete_cost() {
    use std::time::{Duration, Instant};
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let pairs = 9;
    let viewport = [256, 192];
    for side in [49, 1024] {
        let denominator = (side - 1) as f32;
        let points = (0..side * side)
            .map(|i| {
                [
                    (i % side) as f32 / denominator,
                    (i / side) as f32 / denominator,
                    (i % 63) as f32 / 62.0,
                ]
            })
            .collect::<Vec<_>>();
        let projection = admit(&mut runtime, "x,y,z", &points);
        let prepare = || {
            runtime
                .prepare_linked_compaction_with_density(
                    &projection,
                    viewport,
                    CAMERA,
                    LinkedViewOptions::default(),
                    None,
                )
                .unwrap()
        };
        let mut control = prepare();
        let mut treatment = prepare();
        let recipe = consumer(&projection, true);
        runtime
            .attach_compacted_density_line_chart(
                &mut treatment,
                &recipe,
                DensityLine::Row(0),
                viewport,
            )
            .unwrap();
        let mut samples = [[Vec::new(), Vec::new()], [Vec::new(), Vec::new()]];
        let mut moves = Vec::new();
        for pair in 0..pairs + 3 {
            let mut graphs = [(0, &mut control), (1, &mut treatment)];
            if pair % 2 == 1 {
                graphs.reverse();
            }
            for (lane, graph) in graphs {
                let start = Instant::now();
                runtime.select_linked_compaction(graph, FULL).unwrap();
                runtime.wait().unwrap();
                let full = start.elapsed();
                let surface = graph.surface().unwrap();
                let start = Instant::now();
                runtime
                    .set_linked_brush(surface, [0., 0., 0.5, 1.])
                    .unwrap();
                runtime.wait().unwrap();
                let brush = start.elapsed();
                if pair >= 3 {
                    samples[lane][0].push(full);
                    samples[lane][1].push(brush);
                }
            }
            let surface = treatment.surface().unwrap();
            let start = Instant::now();
            let line = if pair % 2 == 0 {
                DensityLine::Column(12)
            } else {
                DensityLine::Row(19)
            };
            runtime.set_density_line_chart(surface, line).unwrap();
            runtime.wait().unwrap();
            if pair >= 3 {
                moves.push(start.elapsed());
            }
        }
        let surface = treatment.surface().unwrap();
        let activity = surface.histogram_chart_activity().unwrap();
        assert_eq!(activity.inspection_bytes, 0);
        assert_eq!(activity.selector_upload_bytes, (pairs + 3) as u64 * 4);
        assert_eq!(activity.additional_submissions, (pairs + 3) as u64);
        let receipt = runtime
            .inspect_histogram_chart_counts(surface, activity.revision, 16)
            .unwrap();
        assert_eq!(receipt.guard, 0);
        let plan = treatment.plan().histogram_chart.unwrap();
        assert_eq!(plan.automatic_readback_bytes, 0);
        let percentile = |durations: &mut [Duration]| {
            durations.sort_unstable();
            [50, 95]
                .map(|p| durations[(p * durations.len()).div_ceil(100) - 1].as_secs_f64() * 1000.)
        };
        eprintln!(
            "{} / {:?}, {} rows, {pairs} pairs (queue-complete ms p50/p95) control full {:?}, brush {:?}; companion full {:?}, brush {:?}; selector only {:?}; +{} logical payload bytes including color, {} explicit inspection bytes",
            runtime.adapter.name,
            runtime.adapter.backend,
            points.len(),
            percentile(&mut samples[0][0]),
            percentile(&mut samples[0][1]),
            percentile(&mut samples[1][0]),
            percentile(&mut samples[1][1]),
            percentile(&mut moves),
            plan.additional_peak_bytes,
            receipt.readback_bytes
        );
    }
}

fn check_counts_at(
    runtime: &Runtime,
    surface: &LinkedSurface,
    slot: viz_gpu::LinkedChartSlot,
    counts: [[u32; 2]; 32],
    line: DensityLine,
) {
    let rev = surface.histogram_chart_activity_at(slot).unwrap().revision;
    let bin = counts.iter().position(|c| c[0] > 0).unwrap_or(0);
    let observed = runtime
        .inspect_histogram_chart_counts_at(surface, slot, rev, bin as u32)
        .unwrap();
    assert_eq!(observed.guard, 0);
    assert_eq!(observed.density_line, Some(line));
    assert_eq!(observed.counts, Some(counts[bin]));
    assert_eq!(observed.readback_bytes, 32);
}

#[test]
#[ignore = "requires native WebGPU"]
fn density_line_dual_slots_isolation_and_detach() {
    use viz_gpu::LinkedChartSlot::{Primary, Secondary};

    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let projection = admit(&mut runtime, "x,y,z", &CLOUD);
    let recipe = consumer(&projection, false);
    let mut surface = runtime
        .render_linked_plan_with_density(
            projection.resident(),
            projection.plan(),
            SIZE,
            CAMERA,
            LinkedViewOptions::default(),
        )
        .unwrap();

    let row = DensityLine::Row(0);
    let col = DensityLine::Column(16);
    runtime
        .attach_density_line_chart(&mut surface, &recipe, row, SIZE)
        .unwrap();
    runtime
        .attach_density_line_chart_at(&mut surface, Secondary, &recipe, col, SIZE)
        .unwrap();
    assert_eq!(
        surface.histogram_chart_plan_at(Primary),
        surface.histogram_chart_plan()
    );
    assert!(surface.histogram_chart_plan_at(Secondary).is_some());

    let brush = [0., 0., 0.5, 1.];
    let slice = [0., 0.5];
    runtime
        .set_linked_selection(&surface, brush, slice)
        .unwrap();
    check(&runtime, &surface, oracle(&CLOUD, row, brush, slice), row);
    check_counts_at(
        &runtime,
        &surface,
        Secondary,
        oracle(&CLOUD, col, brush, slice),
        col,
    );

    let act_p = surface.histogram_chart_activity().unwrap();
    let act_s = surface.histogram_chart_activity_at(Secondary).unwrap();
    assert_ne!(act_p.revision, act_s.revision);

    // Cross-slot revision rejection.
    assert!(
        runtime
            .inspect_histogram_chart_counts_at(&surface, Secondary, act_p.revision, 0)
            .is_err()
    );
    assert!(
        runtime
            .inspect_histogram_chart_counts(&surface, act_s.revision, 0)
            .is_err()
    );

    // Moving a column stales only its previous revision.
    let col2 = DensityLine::Column(31);
    let parent = surface.density_activity().unwrap();
    runtime
        .set_density_line_chart_at(&surface, Secondary, col2)
        .unwrap();
    assert_eq!(surface.density_activity().unwrap(), parent);
    assert_eq!(surface.histogram_chart_activity().unwrap(), act_p);
    assert!(
        runtime
            .inspect_histogram_chart_counts_at(&surface, Secondary, act_s.revision, 0)
            .is_err()
    );
    let act_s2 = surface.histogram_chart_activity_at(Secondary).unwrap();
    assert_eq!(act_s2.selector_upload_bytes, 4);
    assert_eq!(
        act_s2.revision.unwrap().density,
        act_s.revision.unwrap().density
    );
    assert_eq!(
        act_s2.revision.unwrap().line,
        act_s.revision.unwrap().line + 1
    );
    check_counts_at(
        &runtime,
        &surface,
        Secondary,
        oracle(&CLOUD, col2, brush, slice),
        col2,
    );

    let after_inspection = surface.histogram_chart_activity_at(Secondary).unwrap();
    assert_eq!(
        after_inspection.inspection_bytes,
        act_s2.inspection_bytes + 32
    );
    // Camera motion reuses both outputs.
    runtime.set_linked_camera(&surface, [0.7, 0.6]).unwrap();
    assert_eq!(surface.histogram_chart_activity().unwrap(), act_p);
    assert_eq!(
        surface.histogram_chart_activity_at(Secondary).unwrap(),
        after_inspection
    );

    // Brush update advances both slots independently.
    let brush2 = [0.5, 0., 1., 1.];
    let slice2 = [0., 1.];
    runtime
        .set_linked_selection(&surface, brush2, slice2)
        .unwrap();
    check(&runtime, &surface, oracle(&CLOUD, row, brush2, slice2), row);
    check_counts_at(
        &runtime,
        &surface,
        Secondary,
        oracle(&CLOUD, col2, brush2, slice2),
        col2,
    );

    // Validate the replacement before releasing either chart.
    let before_fail = surface.histogram_chart_activity_at(Secondary).unwrap();
    assert!(
        runtime
            .attach_density_line_chart_at(
                &mut surface,
                Secondary,
                &recipe,
                DensityLine::Column(32),
                SIZE,
            )
            .is_err()
    );
    assert_eq!(
        surface.histogram_chart_activity_at(Secondary).unwrap(),
        before_fail
    );
    check_counts_at(
        &runtime,
        &surface,
        Secondary,
        oracle(&CLOUD, col2, brush2, slice2),
        col2,
    );

    // The primary chart remains available after the secondary detaches.
    runtime
        .detach_histogram_chart_at(&mut surface, Secondary)
        .unwrap();
    assert!(surface.histogram_chart_plan_at(Secondary).is_none());
    assert!(surface.histogram_chart_activity_at(Secondary).is_none());
    assert!(
        runtime
            .inspect_histogram_chart_counts_at(&surface, Secondary, None, 0)
            .is_err()
    );
    check(&runtime, &surface, oracle(&CLOUD, row, brush2, slice2), row);
}

#[test]
#[ignore = "requires native WebGPU"]
fn density_line_compacted_dual_slots_peak_and_detach() {
    use viz_gpu::LinkedChartSlot::Secondary;

    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let projection = admit(&mut runtime, "x,y,z", &CLOUD);
    let recipe = consumer(&projection, true);
    let mut graph = runtime
        .prepare_linked_compaction_with_density(
            &projection,
            SIZE,
            CAMERA,
            LinkedViewOptions::default(),
            None,
        )
        .unwrap();
    let base_peak = graph.plan().peak_resident_bytes;

    let row = DensityLine::Row(0);
    let col = DensityLine::Column(16);
    runtime
        .attach_compacted_density_line_chart(&mut graph, &recipe, row, SIZE)
        .unwrap();
    runtime
        .attach_compacted_density_line_chart_at(&mut graph, Secondary, &recipe, col, SIZE)
        .unwrap();

    let plan = graph.plan();
    let p = plan.histogram_chart.unwrap();
    let s = plan.secondary_chart.unwrap();
    assert_eq!(p.shared_density_bytes, 8216);
    assert_eq!(s.shared_density_bytes, 8216);
    assert_eq!(
        plan.peak_resident_bytes,
        base_peak + p.additional_peak_bytes + s.additional_peak_bytes
    );
    assert_eq!(plan.automatic_readback_bytes, 0);

    runtime.select_linked_compaction(&mut graph, FULL).unwrap();
    let brush = [0., 0., 1., 1.];
    let slice = [0., 1.];
    assert_eq!(
        plan.stages()
            .filter(|stage| *stage == "pack resident density line")
            .count(),
        2
    );
    assert_eq!(
        plan.brush_stages()
            .filter(|stage| *stage == "reduce linked selected projection density")
            .count(),
        1
    );
    let surface = graph.surface().unwrap();
    check(&runtime, surface, oracle(&CLOUD, row, brush, slice), row);
    check_counts_at(
        &runtime,
        surface,
        Secondary,
        oracle(&CLOUD, col, brush, slice),
        col,
    );

    runtime
        .detach_compacted_histogram_chart_at(&mut graph, Secondary)
        .unwrap();
    let after = graph.plan();
    assert!(after.secondary_chart.is_none());
    assert!(after.histogram_chart.is_some());
    assert_eq!(
        after.peak_resident_bytes,
        base_peak + p.additional_peak_bytes
    );
    runtime.select_linked_compaction(&mut graph, FULL).unwrap();
    check(
        &runtime,
        graph.surface().unwrap(),
        oracle(&CLOUD, row, brush, slice),
        row,
    );
}
