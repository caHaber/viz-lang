use viz_gpu::{DensityLine, HistogramChartActivity, LinkedChartSlot, LinkedSurface, Runtime};
use viz_lang_compiler::{
    DevicePlan, HistogramChart, LinkedViewOptions, gpu_kernel, parse, stdlib, verify,
};

use LinkedChartSlot::{Primary, Secondary};

const SIZE: [u32; 2] = [192, 160];
const POINTS: [[f32; 3]; 6] = [
    [0., 0., 0.],
    [0.25, 0.5, 0.25],
    [0.75, 0.5, 0.25],
    [0.125, 0.5, 0.375],
    [0.875, 0.5, 0.375],
    [1., 1., 1.],
];

fn consumer(producer: &DevicePlan, fraction: &str) -> HistogramChart {
    let program = parse(&format!(
        "chart reported_share(bin:f64,bins:f64,total:f64,selected:f64) {{
            compute gpu;
            missing reject;
            scatter((bin + 0.5) / bins, {fraction}) when total > 0.0;
        }}"
    ))
    .unwrap();
    HistogramChart::compile(producer, false, &program, "reported_share").unwrap()
}

fn activity(surface: &LinkedSurface, slot: LinkedChartSlot) -> HistogramChartActivity {
    surface.histogram_chart_activity_at(slot).unwrap()
}

#[test]
#[ignore = "requires native WebGPU"]
fn replace_histogram_expression_keeps_brushed_producer_and_density_peer() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let producer = parse(
        "chart cloud(x:f64,y:f64,z:f64) {
            compute gpu; missing reject;
            link { projection x, y; histogram z, 4; }
            scatter3d(x,y,z);
        }",
    )
    .unwrap();
    let report = verify(&producer).unwrap();
    let kernel = gpu_kernel(&producer, &report.facts, "cloud").unwrap();
    let plan = kernel
        .plan_linked_rows(&producer["cloud"], POINTS.len())
        .unwrap();
    let words: Vec<_> = POINTS.iter().flat_map(|p| p.map(f32::to_bits)).collect();
    let projection = runtime
        .dispatch_linked_projection(&kernel, &plan, &words)
        .unwrap();
    let mut surface = runtime
        .render_linked_plan_with_density(
            projection.resident(),
            projection.plan(),
            SIZE,
            [0.6, 0.45],
            LinkedViewOptions::default(),
        )
        .unwrap();

    let original = consumer(projection.plan(), "selected / total");
    let revised = consumer(projection.plan(), "(selected / total) * 0.5");
    let wrong_plan = kernel
        .plan_linked_rows(&producer["cloud"], POINTS.len() + 1)
        .unwrap();
    let incompatible = consumer(&wrong_plan, "(selected / total) * 0.5");
    let standard = stdlib::linked("charts", "brush_fraction").unwrap();
    let density =
        HistogramChart::compile_density_line(projection.plan(), false, &standard, "brush_fraction")
            .unwrap();
    let row = DensityLine::Row(16);
    runtime
        .attach_histogram_chart(&mut surface, &original, SIZE)
        .unwrap();
    runtime
        .attach_density_line_chart_at(&mut surface, Secondary, &density, row, SIZE)
        .unwrap();
    let first = activity(&surface, Primary).revision.unwrap();

    runtime
        .set_linked_selection(&surface, [0., 0., 0.5, 1.], [0.25, 0.5])
        .unwrap();
    let before = activity(&surface, Primary);
    let current = before.revision.unwrap();
    let peer = activity(&surface, Secondary);
    let peer_revision = peer.revision.unwrap();
    let peer_texture = surface
        .histogram_chart_texture_at(Secondary)
        .unwrap()
        .clone();
    let producer_state = surface.density_activity().unwrap();
    let producer_texture = surface.color.clone();
    let resources = surface.histogram_charts();
    assert_ne!(first, current);
    assert_eq!(before.inspection_bytes, 0);
    assert_eq!(peer.inspection_bytes, 0);
    assert_eq!(producer_state.automatic_readback_bytes, 0);

    let stale = runtime
        .replace_histogram_chart_at(&mut surface, Primary, first, &revised, SIZE)
        .unwrap_err();
    assert!(stale.message.contains("current rendered slot revision"));
    let wrong_slot = runtime
        .replace_histogram_chart_at(&mut surface, Primary, peer_revision, &revised, SIZE)
        .unwrap_err();
    assert!(
        wrong_slot
            .message
            .contains("current rendered slot revision")
    );
    let wrong = runtime
        .replace_histogram_chart_at(&mut surface, Primary, current, &incompatible, SIZE)
        .unwrap_err();
    assert!(
        wrong
            .message
            .contains("does not match the checked resident producer")
    );
    assert_eq!(activity(&surface, Primary), before);
    assert_eq!(activity(&surface, Secondary), peer);
    assert_eq!(surface.density_activity().unwrap(), producer_state);
    assert_eq!(surface.color, producer_texture);
    assert_eq!(surface.histogram_charts(), resources);
    assert_eq!(surface.histogram_chart_id_at(Primary), Some(original.id()));

    runtime.wait().unwrap();
    let old_bin = runtime
        .inspect_histogram_chart_counts(&surface, Some(current), 1)
        .unwrap();
    assert_eq!(old_bin.guard, 0);
    assert_eq!(old_bin.counts, Some([4, 2]));
    assert_eq!(old_bin.marks[0][..2], [0.375, 0.5]);
    assert_eq!(old_bin.readback_bytes, 32);

    runtime
        .replace_histogram_chart_at(&mut surface, Primary, current, &revised, SIZE)
        .unwrap();
    let fresh = activity(&surface, Primary);
    let next = fresh.revision.unwrap();
    assert_ne!(original.id(), revised.id());
    assert_eq!(surface.histogram_chart_id_at(Primary), Some(revised.id()));
    assert_eq!(next.producer, current.producer);
    assert_eq!(next.histogram, current.histogram);
    assert_eq!(next.range, current.range);
    assert_eq!(next.density, current.density);
    assert!(next.attachment > current.attachment);
    assert_eq!((fresh.updates, fresh.dispatches, fresh.draws), (1, 3, 1));
    assert_eq!(fresh.additional_submissions, 1);
    assert_eq!(fresh.selector_upload_bytes, 0);
    assert_eq!(fresh.inspection_bytes, 0);
    assert_eq!(activity(&surface, Secondary), peer);
    assert_eq!(
        surface.histogram_chart_texture_at(Secondary),
        Some(&peer_texture)
    );
    assert_eq!(surface.density_activity().unwrap(), producer_state);
    assert_eq!(surface.color, producer_texture);
    assert_eq!(surface.histogram_charts(), resources);
    assert_eq!(resources.primary.unwrap().automatic_readback_bytes, 0);
    assert_eq!(resources.secondary.unwrap().automatic_readback_bytes, 0);

    runtime.wait().unwrap();
    assert_eq!(activity(&surface, Primary), fresh);
    assert_eq!(activity(&surface, Secondary), peer);
    assert!(
        runtime
            .inspect_histogram_chart_counts(&surface, Some(current), 1)
            .is_err()
    );
    let edited = runtime
        .inspect_histogram_chart_counts(&surface, Some(next), 1)
        .unwrap();
    assert_eq!(edited.guard, 0);
    assert_eq!(edited.counts, old_bin.counts);
    assert_eq!(edited.marks[0][..2], [0.375, 0.25]);
    assert_eq!(edited.readback_bytes, 32);
    let untouched = runtime
        .inspect_histogram_chart_counts_at(&surface, Secondary, Some(peer_revision), 8)
        .unwrap();
    assert_eq!(untouched.density_line, Some(row));
    assert_eq!(untouched.counts, Some([1, 1]));
    assert_eq!(untouched.marks[0][..2], [8.5 / 32.0, 1.0]);
}
