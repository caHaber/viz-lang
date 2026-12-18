use viz_gpu::{
    DensityLine, HistogramChartActivity, LinkedChartSlot, LinkedSurface, Runtime, SelectionBox,
};
use viz_lang_compiler::{HistogramChart, LinkedViewOptions, gpu_kernel, parse, stdlib, verify};

use LinkedChartSlot::{Primary, Secondary};

const SIZE: [u32; 2] = [192, 160];
const CAMERA: [f32; 2] = [0.6, 0.45];
const POINTS: [[f32; 3]; 10] = [
    [0., 0., 0.],
    [0., 0.5, 0.25],
    [0.125, 0.5, 0.25],
    [0.125, 0.5, 0.75],
    [0.25, 1., 1.],
    [0.75, 0., 1.],
    [0.875, 0.5, 0.25],
    [0.875, 0.5, 0.5],
    [1., 0.5, 0.75],
    [1., 1., 0.],
];
const BRUSH: [f32; 4] = [0., 0., 0.5, 1.];
const SLICE: [f32; 2] = [0.25, 0.5];
const FULL: ([f32; 4], [f32; 2]) = ([0., 0., 1., 1.], [0., 1.]);
const ROW: DensityLine = DensityLine::Row(16);

fn fixture(
    runtime: &mut Runtime,
    counted: bool,
) -> (viz_gpu::ResidentProjection, HistogramChart, HistogramChart) {
    let program = parse(
        "chart cloud(x:f64,y:f64,z:f64) {
            compute gpu; missing reject;
            link { projection x, y; histogram z, 8; }
            scatter3d(x,y,z);
        }",
    )
    .unwrap();
    let report = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &report.facts, "cloud").unwrap();
    let plan = kernel
        .plan_linked_rows(&program["cloud"], POINTS.len())
        .unwrap();
    let words: Vec<_> = POINTS.iter().flat_map(|p| p.map(f32::to_bits)).collect();
    let projection = runtime
        .dispatch_linked_projection(&kernel, &plan, &words)
        .unwrap();
    let standard = stdlib::linked("charts", "brush_fraction").unwrap();
    let histogram =
        HistogramChart::compile(projection.plan(), counted, &standard, "brush_fraction").unwrap();
    let line = HistogramChart::compile_density_line(
        projection.plan(),
        counted,
        &standard,
        "brush_fraction",
    )
    .unwrap();
    (projection, histogram, line)
}

fn oracle(
    points: &[[f32; 3]],
    (brush, slice): ([f32; 4], [f32; 2]),
    line: DensityLine,
) -> (Vec<[u32; 2]>, Vec<[u32; 2]>) {
    let mut histogram = vec![[0; 2]; 8];
    let mut density = vec![[0; 2]; 32];
    // Each nonempty fixture has distinct extrema on all three axes.
    let limits = [0, 1, 2].map(|axis| {
        points
            .iter()
            .map(|p| f64::from(p[axis]))
            .fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], v| {
                [lo.min(v), hi.max(v)]
            })
    });
    let bin = |t: f64, bins| ((t * f64::from(bins)) as usize).min(bins as usize - 1);
    let [left, top, right, bottom] = brush.map(f64::from);
    let [low, high] = slice.map(f64::from);
    for row in points {
        let [x, y, z] = [0, 1, 2].map(|axis| {
            let [lo, hi] = limits[axis];
            (f64::from(row[axis]) - lo) / (hi - lo)
        });
        let selected = u32::from(
            (left..=right).contains(&x) && (top..=bottom).contains(&y) && (low..=high).contains(&z),
        );
        let hist = &mut histogram[bin(z, 8)];
        hist[0] += 1;
        hist[1] += selected;
        let (column, row) = (bin(x, 32), bin(y, 32));
        let along = match line {
            DensityLine::Row(i) if row == i as usize => column,
            DensityLine::Column(i) if column == i as usize => row,
            _ => continue,
        };
        density[along][0] += 1;
        density[along][1] += selected;
    }
    (histogram, density)
}

fn state(surface: &LinkedSurface, slot: LinkedChartSlot) -> HistogramChartActivity {
    surface.histogram_chart_activity_at(slot).unwrap()
}

fn assert_port(
    runtime: &Runtime,
    surface: &LinkedSurface,
    slot: LinkedChartSlot,
    line: Option<DensityLine>,
    expected: &[[u32; 2]],
) {
    let before = state(surface, slot);
    let plotted = expected.iter().filter(|pair| pair[0] > 0).count() as u32;
    for (bin, &[total, selected]) in expected.iter().enumerate() {
        let receipt = runtime
            .inspect_histogram_chart_counts_at(surface, slot, before.revision, bin as u32)
            .unwrap();
        assert_eq!(receipt.guard, 0);
        assert_eq!(receipt.density_line, line);
        assert_eq!(receipt.plotted, plotted);
        assert_eq!(
            receipt.counts,
            Some([total, selected]),
            "{slot:?} bin {bin}"
        );
        assert_eq!(receipt.readback_bytes, 32);
        if total > 0 {
            let expected_x = (bin as f32 + 0.5) / expected.len() as f32;
            assert_eq!(
                receipt.marks,
                vec![[expected_x, selected as f32 / total as f32, 0., 1.]]
            );
        } else if plotted > 0 {
            assert_eq!(receipt.marks, vec![[0.; 4]]);
        } else {
            assert!(receipt.marks.is_empty());
        }
    }
    assert_eq!(
        state(surface, slot).inspection_bytes - before.inspection_bytes,
        32 * expected.len() as u64
    );
}

fn assert_shared_refresh(
    before: HistogramChartActivity,
    after: HistogramChartActivity,
    full: bool,
) {
    assert_eq!(after.dispatches, before.dispatches + 3);
    assert_eq!(after.draws, before.draws + 1);
    assert_eq!(after.updates, before.updates + 1);
    assert_eq!(after.additional_submissions, before.additional_submissions);
    assert_eq!(after.inspection_bytes, before.inspection_bytes);
    assert_eq!(after.selector_upload_bytes, before.selector_upload_bytes);
    let old = before.revision.unwrap();
    let new = after.revision.unwrap();
    assert_eq!(new.histogram, old.histogram + 1);
    assert_eq!(new.density, old.density + 1);
    assert_eq!(new.range, old.range + u64::from(full));
    assert_eq!(new.attachment, old.attachment);
    assert_eq!(new.line, old.line);
}

fn assert_stale(
    runtime: &Runtime,
    surface: &LinkedSurface,
    slot: LinkedChartSlot,
    before: HistogramChartActivity,
) {
    assert!(state(surface, slot).revision.is_some());
    assert!(
        runtime
            .inspect_histogram_chart_counts_at(surface, slot, before.revision, 0)
            .is_err()
    );
}

#[test]
#[ignore = "requires native WebGPU"]
fn direct_mixed_slots_share_selection_and_isolate_replacement() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let (projection, histogram, line) = fixture(&mut runtime, false);
    let mut surface = runtime
        .render_linked_plan_with_density(
            projection.resident(),
            projection.plan(),
            SIZE,
            CAMERA,
            LinkedViewOptions::default(),
        )
        .unwrap();
    runtime
        .attach_histogram_chart(&mut surface, &histogram, SIZE)
        .unwrap();
    runtime
        .attach_density_line_chart_at(&mut surface, Secondary, &line, ROW, SIZE)
        .unwrap();
    let resources = surface.histogram_charts();
    let (p, s) = (resources.primary.unwrap(), resources.secondary.unwrap());
    assert!(p.shared_histogram_bytes > 0);
    assert!(s.shared_density_bytes > 0);
    assert_eq!((p.selector_bytes, s.selector_bytes), (0, 4));
    assert_eq!(
        (p.automatic_readback_bytes, s.automatic_readback_bytes),
        (0, 0)
    );
    assert_eq!(resources.shared_domain_bytes, p.shared_domain_bytes);
    assert_eq!(p.shared_domain_bytes, s.shared_domain_bytes);
    assert_eq!(
        resources.referenced_bytes,
        p.shared_histogram_bytes
            + s.shared_density_bytes
            + p.shared_domain_bytes
            + p.additional_peak_bytes
            + s.additional_peak_bytes
    );
    let before = [Primary, Secondary].map(|slot| state(&surface, slot));
    assert!(before.iter().all(|s| s.inspection_bytes == 0));
    assert_stale(&runtime, &surface, Secondary, before[0]);

    let density_before = surface.density_activity().unwrap();
    runtime
        .set_linked_selection(&surface, BRUSH, SLICE)
        .unwrap();
    for (slot, old) in [Primary, Secondary].into_iter().zip(before) {
        assert_shared_refresh(old, state(&surface, slot), false);
        assert_stale(&runtime, &surface, slot, old);
    }
    let density_after = surface.density_activity().unwrap();
    assert_eq!(
        density_after.brush_dispatches,
        density_before.brush_dispatches + 1
    );
    assert_eq!(
        density_after.full_dispatches,
        density_before.full_dispatches
    );
    assert_eq!(density_after.automatic_readback_bytes, 0);

    let moved = DensityLine::Column(4);
    let primary = state(&surface, Primary);
    let previous = state(&surface, Secondary);
    assert!(
        runtime
            .set_density_line_chart_at(&surface, Primary, moved)
            .is_err()
    );
    runtime
        .set_density_line_chart_at(&surface, Secondary, moved)
        .unwrap();
    assert_eq!(surface.density_activity().unwrap(), density_after);
    assert_eq!(state(&surface, Primary), primary);
    let active = state(&surface, Secondary);
    assert_stale(&runtime, &surface, Secondary, previous);
    assert_eq!(active.dispatches, previous.dispatches + 3);
    assert_eq!(active.draws, previous.draws + 1);
    assert_eq!(
        active.selector_upload_bytes,
        previous.selector_upload_bytes + 4
    );
    assert_eq!(
        active.additional_submissions,
        previous.additional_submissions + 1
    );
    let old = previous.revision.unwrap();
    let new = active.revision.unwrap();
    assert_eq!(new.line, old.line + 1);
    assert_eq!(new.density, old.density);
    assert_eq!(new.histogram, old.histogram);

    runtime.set_linked_camera(&surface, [0.7, 0.6]).unwrap();
    assert_eq!(state(&surface, Primary), primary);
    assert_eq!(state(&surface, Secondary), active);
    assert!(
        runtime
            .attach_histogram_chart_at(&mut surface, Secondary, &line, SIZE)
            .is_err()
    );
    assert_eq!(state(&surface, Primary), primary);
    assert_eq!(state(&surface, Secondary), active);
    assert_eq!(surface.histogram_charts(), resources);
    let (h, d) = oracle(&POINTS, (BRUSH, SLICE), moved);
    assert_port(&runtime, &surface, Primary, None, &h);
    assert_port(&runtime, &surface, Secondary, Some(moved), &d);

    let primary = state(&surface, Primary);
    let replaced = state(&surface, Secondary);
    runtime
        .attach_histogram_chart_at(&mut surface, Secondary, &histogram, SIZE)
        .unwrap();
    assert_stale(&runtime, &surface, Secondary, replaced);
    assert_eq!(surface.histogram_charts().shared_density_bytes, 0);
    assert_eq!(
        surface.histogram_charts().shared_histogram_bytes,
        p.shared_histogram_bytes
    );
    assert_port(&runtime, &surface, Secondary, None, &h);
    let replaced = state(&surface, Secondary);
    runtime
        .detach_histogram_chart_at(&mut surface, Secondary)
        .unwrap();
    assert_eq!(state(&surface, Primary), primary);
    assert!(surface.histogram_chart_texture_at(Secondary).is_none());
    assert!(
        runtime
            .inspect_histogram_chart_counts_at(&surface, Secondary, None, 0)
            .is_err()
    );
    assert_eq!(surface.histogram_charts().shared_density_bytes, 0);
    assert_eq!(
        surface.histogram_charts().additional_peak_bytes,
        p.additional_peak_bytes
    );

    runtime
        .attach_density_line_chart_at(&mut surface, Secondary, &line, ROW, SIZE)
        .unwrap();
    assert_stale(&runtime, &surface, Secondary, replaced);
    let (_, d) = oracle(&POINTS, (BRUSH, SLICE), ROW);
    assert_port(&runtime, &surface, Secondary, Some(ROW), &d);
    assert_eq!(state(&surface, Primary), primary);
}

#[test]
#[ignore = "requires native WebGPU"]
fn compacted_mixed_slots_reuse_on_same_size_reselection_and_partial_teardown() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let (projection, histogram, line) = fixture(&mut runtime, true);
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
    // Reverse the slot assignment to ensure neither port depends on primary.
    runtime
        .attach_compacted_histogram_chart_at(&mut graph, Secondary, &histogram, SIZE)
        .unwrap();
    runtime
        .attach_compacted_density_line_chart(&mut graph, &line, ROW, SIZE)
        .unwrap();
    let plan = graph.plan();
    let p = plan.histogram_chart.unwrap();
    let s = plan.secondary_chart.unwrap();
    assert_eq!(
        plan.peak_resident_bytes,
        base_peak + p.additional_peak_bytes + s.additional_peak_bytes
    );
    assert_eq!(plan.automatic_readback_bytes, 0);
    assert_eq!(
        plan.stages()
            .filter(|name| *name == "reduce linked projection density")
            .count(),
        1
    );
    let brush_stages: Vec<_> = plan.brush_stages().collect();
    assert_eq!(
        brush_stages
            .iter()
            .filter(|&&name| name == "reduce linked selected projection density")
            .count(),
        1
    );
    assert_eq!(
        brush_stages
            .iter()
            .filter(|&&name| name == "dispatch linked selected histogram indirectly")
            .count(),
        1
    );
    assert!(brush_stages.ends_with(&[p.stages(), s.stages()].concat()));

    let left = SelectionBox {
        min: [0.; 3],
        max: [0.25, 1., 1.],
    };
    let right = SelectionBox {
        min: [0.75, 0., 0.],
        max: [1.; 3],
    };
    runtime.select_linked_compaction(&mut graph, left).unwrap();
    let surface = graph.surface().unwrap();
    for slot in [Primary, Secondary] {
        let activity = state(surface, slot);
        assert_eq!((activity.dispatches, activity.draws), (3, 1));
        assert_eq!(
            (activity.additional_submissions, activity.inspection_bytes),
            (0, 0)
        );
    }
    let (h, d) = oracle(&POINTS[..5], FULL, ROW);
    assert_port(&runtime, surface, Primary, Some(ROW), &d);
    assert_port(&runtime, surface, Secondary, None, &h);

    let before = [Primary, Secondary].map(|slot| state(surface, slot));
    runtime.set_linked_selection(surface, BRUSH, SLICE).unwrap();
    for (slot, old) in [Primary, Secondary].into_iter().zip(before) {
        assert_shared_refresh(old, state(surface, slot), false);
        assert_stale(&runtime, surface, slot, old);
    }
    let (h_left, d_left) = oracle(&POINTS[..5], (BRUSH, SLICE), ROW);
    assert_port(&runtime, surface, Primary, Some(ROW), &d_left);
    assert_port(&runtime, surface, Secondary, None, &h_left);
    let before = [Primary, Secondary].map(|slot| state(surface, slot));

    runtime.select_linked_compaction(&mut graph, right).unwrap();
    let surface = graph.surface().unwrap();
    for (slot, old) in [Primary, Secondary].into_iter().zip(before) {
        assert_shared_refresh(old, state(surface, slot), true);
        assert_stale(&runtime, surface, slot, old);
    }
    let (h_right, d_right) = oracle(&POINTS[5..], (BRUSH, SLICE), ROW);
    assert_ne!(h_left, h_right);
    assert_ne!(d_left, d_right);
    assert_port(&runtime, surface, Primary, Some(ROW), &d_right);
    assert_port(&runtime, surface, Secondary, None, &h_right);

    let before = [Primary, Secondary].map(|slot| state(surface, slot));
    assert!(
        runtime
            .attach_compacted_density_line_chart_at(
                &mut graph,
                Secondary,
                &line,
                DensityLine::Row(32),
                SIZE
            )
            .is_err()
    );
    assert_eq!(
        [Primary, Secondary].map(|slot| state(graph.surface().unwrap(), slot)),
        before
    );
    assert_eq!(graph.plan(), plan);
    runtime
        .detach_compacted_histogram_chart_at(&mut graph, Primary)
        .unwrap();
    let plan = graph.plan();
    assert!(plan.histogram_chart.is_none());
    assert_eq!(
        plan.peak_resident_bytes,
        base_peak + s.additional_peak_bytes
    );
    assert_eq!(state(graph.surface().unwrap(), Secondary), before[1]);

    let empty = SelectionBox {
        min: [2.; 3],
        max: [3.; 3],
    };
    runtime.select_linked_compaction(&mut graph, empty).unwrap();
    let surface = graph.surface().unwrap();
    assert!(surface.histogram_chart_activity_at(Primary).is_none());
    assert_shared_refresh(before[1], state(surface, Secondary), true);
    assert_port(&runtime, surface, Secondary, None, &[[0; 2]; 8]);
}

#[test]
#[ignore = "requires native WebGPU"]
fn guarded_port_switch_keeps_direct_brush_and_peer() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let (projection, histogram, line) = fixture(&mut runtime, false);
    let (_, _, wrong_line) = fixture(&mut runtime, true);
    let mut surface = runtime
        .render_linked_plan_with_density(
            projection.resident(),
            projection.plan(),
            SIZE,
            CAMERA,
            LinkedViewOptions::default(),
        )
        .unwrap();
    runtime
        .attach_histogram_chart(&mut surface, &histogram, SIZE)
        .unwrap();
    runtime
        .attach_density_line_chart_at(&mut surface, Secondary, &line, ROW, SIZE)
        .unwrap();
    let obsolete = state(&surface, Primary).revision.unwrap();
    runtime
        .set_linked_selection(&surface, BRUSH, SLICE)
        .unwrap();
    let previous = state(&surface, Primary);
    let expected = previous.revision.unwrap();
    let peer = state(&surface, Secondary);
    let producer = surface.density_activity().unwrap();
    let color = surface.histogram_chart_texture_at(Primary).unwrap().clone();
    let peer_color = surface
        .histogram_chart_texture_at(Secondary)
        .unwrap()
        .clone();
    let before = surface.histogram_charts();

    for (revision, recipe, selector, size) in [
        (obsolete, &line, Some(ROW), SIZE),
        (peer.revision.unwrap(), &line, Some(ROW), SIZE),
        (expected, &wrong_line, Some(ROW), SIZE),
        (expected, &histogram, Some(ROW), SIZE),
        (expected, &line, None, SIZE),
        (expected, &line, Some(DensityLine::Column(32)), SIZE),
        (expected, &line, Some(ROW), [127, SIZE[1]]),
    ] {
        assert!(
            runtime
                .replace_linked_chart_at(&mut surface, Primary, revision, recipe, selector, size)
                .is_err()
        );
        assert_eq!(surface.histogram_charts(), before);
        assert_eq!(state(&surface, Primary), previous);
        assert_eq!(state(&surface, Secondary), peer);
        assert_eq!(surface.density_activity().unwrap(), producer);
        assert_eq!(surface.histogram_chart_texture_at(Primary), Some(&color));
    }

    let column = DensityLine::Column(4);
    let switched = runtime
        .replace_linked_chart_at(&mut surface, Primary, expected, &line, Some(column), SIZE)
        .unwrap();
    let candidate = switched.after.primary.unwrap();
    assert_eq!(switched.previous_revision, expected);
    assert_eq!(
        switched.revision,
        state(&surface, Primary).revision.unwrap()
    );
    assert_ne!(switched.revision.attachment, expected.attachment);
    assert_eq!(
        (
            switched.revision.producer,
            switched.revision.histogram,
            switched.revision.range,
            switched.revision.density
        ),
        (
            expected.producer,
            expected.histogram,
            expected.range,
            expected.density
        )
    );
    assert_eq!(switched.before, before);
    assert_eq!(switched.after, surface.histogram_charts());
    assert_eq!(switched.after.shared_histogram_bytes, 0);
    assert_eq!(
        switched.after.shared_density_bytes,
        before.shared_density_bytes
    );
    assert_eq!(
        switched.peak_additional_bytes,
        before.additional_peak_bytes + candidate.additional_peak_bytes
    );
    assert_eq!(
        switched.peak_referenced_bytes,
        before.referenced_bytes + candidate.additional_peak_bytes
    );
    assert_eq!(
        (
            switched.settings_upload_bytes,
            switched.selector_upload_bytes
        ),
        (176, 4)
    );
    assert_eq!(
        (
            switched.submissions,
            switched.compute_dispatches,
            switched.draws,
            switched.automatic_readback_bytes
        ),
        (1, 3, 1, 0)
    );
    assert_eq!(state(&surface, Primary).inspection_bytes, 0);
    assert_eq!(state(&surface, Secondary), peer);
    assert_eq!(
        surface.histogram_chart_texture_at(Secondary),
        Some(&peer_color)
    );
    assert_eq!(surface.density_activity().unwrap(), producer);

    // Only the attachment changed, so the old ticket must still be refused.
    assert!(
        runtime
            .replace_linked_chart_at(&mut surface, Primary, expected, &histogram, None, SIZE)
            .is_err()
    );
    assert_eq!(state(&surface, Primary).revision, Some(switched.revision));

    let alien = pollster::block_on(Runtime::new()).unwrap();
    let ownership = alien
        .replace_linked_chart_at(
            &mut surface,
            Primary,
            switched.revision,
            &histogram,
            None,
            SIZE,
        )
        .unwrap_err();
    assert!(ownership.message.contains("different runtime device"));
    assert_eq!(state(&surface, Primary).revision, Some(switched.revision));
    assert_eq!(surface.histogram_charts(), switched.after);

    runtime.wait().unwrap();
    let (_, counts) = oracle(&POINTS, (BRUSH, SLICE), column);
    assert_port(&runtime, &surface, Primary, Some(column), &counts);
    let moved = DensityLine::Column(28);
    runtime
        .set_density_line_chart_at(&surface, Primary, moved)
        .unwrap();
    let current = state(&surface, Primary).revision.unwrap();
    assert_eq!(current.line, switched.revision.line + 1);
    assert!(
        runtime
            .replace_linked_chart_at(
                &mut surface,
                Primary,
                switched.revision,
                &histogram,
                None,
                SIZE
            )
            .is_err()
    );
    assert!(
        runtime
            .replace_histogram_chart_at(&mut surface, Primary, current, &histogram, SIZE)
            .is_err()
    );
    assert_eq!(state(&surface, Secondary), peer);
    let back = runtime
        .replace_linked_chart_at(&mut surface, Primary, current, &histogram, None, SIZE)
        .unwrap();
    let next = back.after.primary.unwrap();
    assert_eq!(
        back.peak_additional_bytes,
        back.before.additional_peak_bytes + next.additional_peak_bytes
    );
    assert_eq!(
        back.peak_referenced_bytes,
        back.before.referenced_bytes + next.additional_peak_bytes + next.shared_histogram_bytes
    );
    assert_eq!(
        (back.selector_upload_bytes, back.automatic_readback_bytes),
        (0, 0)
    );
    assert_eq!(state(&surface, Secondary), peer);
    assert_eq!(surface.density_activity().unwrap(), producer);
    let (hist, _) = oracle(&POINTS, (BRUSH, SLICE), moved);
    assert_port(&runtime, &surface, Primary, None, &hist);
}

#[test]
#[ignore = "requires native WebGPU"]
fn guarded_port_switch_refuses_obsolete_compacted_range_even_at_same_count() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let (projection, histogram, line) = fixture(&mut runtime, true);
    let mut graph = runtime
        .prepare_linked_compaction_with_density(
            &projection,
            SIZE,
            CAMERA,
            LinkedViewOptions::default(),
            None,
        )
        .unwrap();
    let base = graph.plan().peak_resident_bytes;
    runtime
        .attach_compacted_histogram_chart_at(&mut graph, Secondary, &histogram, SIZE)
        .unwrap();
    runtime
        .attach_compacted_density_line_chart(&mut graph, &line, ROW, SIZE)
        .unwrap();
    let left = SelectionBox {
        min: [0.; 3],
        max: [0.25, 1., 1.],
    };
    let right = SelectionBox {
        min: [0.75, 0., 0.],
        max: [1.; 3],
    };
    runtime.select_linked_compaction(&mut graph, left).unwrap();
    let obsolete = state(graph.surface().unwrap(), Secondary).revision.unwrap();
    runtime.select_linked_compaction(&mut graph, right).unwrap();
    let surface = graph.surface().unwrap();
    let previous = state(surface, Secondary);
    let peer = state(surface, Primary);
    let before = surface.histogram_charts();
    let expected = previous.revision.unwrap();
    assert_eq!(expected.range, obsolete.range + 1);
    assert!(
        runtime
            .replace_compacted_linked_chart_at(
                &mut graph,
                Secondary,
                obsolete,
                &line,
                Some(ROW),
                SIZE
            )
            .is_err()
    );
    assert_eq!(graph.surface().unwrap().histogram_charts(), before);
    let replacement = runtime
        .replace_compacted_linked_chart_at(
            &mut graph,
            Secondary,
            expected,
            &line,
            Some(DensityLine::Column(16)),
            SIZE,
        )
        .unwrap();
    assert_eq!(replacement.after.shared_histogram_bytes, 0);
    assert_eq!(
        graph.plan().peak_resident_bytes,
        base + replacement.after.additional_peak_bytes
    );
    assert_eq!(graph.plan().automatic_readback_bytes, 0);
    let surface = graph.surface().unwrap();
    assert_eq!(state(surface, Primary), peer);
    assert_eq!(state(surface, Secondary).inspection_bytes, 0);
    assert_eq!(replacement.revision.range, expected.range);
    let (_, density) = oracle(&POINTS[5..], FULL, DensityLine::Column(16));
    assert_port(
        &runtime,
        surface,
        Secondary,
        Some(DensityLine::Column(16)),
        &density,
    );
}
