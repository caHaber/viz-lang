use viz_gpu::{Runtime, SelectionBox};
use viz_lang_compiler::{
    GpuKernel, LinkedDistribution, Program, gpu_kernel, link_layout, parse, verify,
};

const SIZE: [u32; 2] = [320, 240];
const ANGLES: [f32; 2] = [0.6, 0.4];
const FULL: SelectionBox = SelectionBox {
    min: [0.0; 3],
    max: [1.0; 3],
};
const EMPTY: SelectionBox = SelectionBox {
    min: [2.0; 3],
    max: [3.0; 3],
};

fn chart(bins: usize, z: &str) -> (Program, GpuKernel) {
    let program = parse(&format!(
        "chart cloud(x:f64,y:f64,z:f64) {{
             compute gpu; missing reject;
             link {{ projection z,y; histogram x, {bins}; }}
             scatter3d(x,y,{z});
         }}"
    ))
    .unwrap();
    let checked = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &checked.facts, "cloud").unwrap();
    (program, kernel)
}

fn fixture(repeats: usize) -> Vec<u32> {
    (0..repeats)
        .flat_map(|_| 0..=128)
        .flat_map(|i| {
            let x = i as f32 / 128.0;
            [x, 0.5, 1.0 - x].map(f32::to_bits)
        })
        .collect()
}

fn counts(bins: usize, repeats: usize, lower: usize, upper: usize) -> (Vec<u32>, Vec<u32>) {
    let mut histogram = vec![0; 4 + 2 * bins];
    for i in 0..=128 {
        // Steps are exact binary fractions. The chart bins X, and the Z
        // projection brush and X slice reduce to an inclusive range of i.
        let bin = (i * bins / 128).min(bins - 1);
        histogram[0] += repeats as u32;
        histogram[4 + bin] += repeats as u32;
        if (lower..=upper).contains(&i) {
            histogram[1] += repeats as u32;
            histogram[4 + bins + bin] += repeats as u32;
        }
    }
    histogram[2] = *histogram[4..4 + bins].iter().max().unwrap();
    let mut cumulative = histogram.clone();
    cumulative[2] = histogram[0];
    for i in 1..bins {
        cumulative[4 + i] += cumulative[4 + i - 1];
        cumulative[4 + bins + i] += cumulative[4 + bins + i - 1];
    }
    (histogram, cumulative)
}

#[test]
#[ignore = "requires a native wgpu adapter"]
fn cumulative_resident_selection_and_indirect_draw() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let foreign = pollster::block_on(Runtime::new()).unwrap();
    const REPEATS: usize = 3;
    let words = fixture(REPEATS);
    let brush = [0.25, 0.0, 0.75, 1.0];
    let slice = [0.0, 0.5];
    for bins in [5, 128] {
        let (program, kernel) = chart(bins, "z");
        let plan = kernel.plan(&program["cloud"], &words, 0, true).unwrap();
        let projection = runtime
            .dispatch_linked_projection(&kernel, &plan, &words)
            .unwrap();
        let ordinary = runtime
            .render_linked_plan(projection.resident(), &plan, SIZE, ANGLES)
            .unwrap();
        assert_eq!(ordinary.distribution(), LinkedDistribution::Histogram);
        assert_eq!(ordinary.cumulative_bytes(), 0);
        assert!(runtime.linked_cumulative(&ordinary).is_err());
        let mut bad_plan = plan.clone();
        bad_plan.links.as_mut().unwrap().bins = 129;
        assert!(
            runtime
                .render_linked_plan_with_distribution(
                    projection.resident(),
                    &bad_plan,
                    SIZE,
                    ANGLES,
                    LinkedDistribution::Cumulative
                )
                .is_err()
        );
        let cumulative = runtime
            .render_linked_plan_with_distribution(
                projection.resident(),
                &plan,
                SIZE,
                ANGLES,
                LinkedDistribution::Cumulative,
            )
            .unwrap();
        assert_eq!(cumulative.distribution(), LinkedDistribution::Cumulative);
        assert_eq!(cumulative.cumulative_bytes(), (4 + 2 * bins as u64) * 4);
        assert!(foreign.linked_cumulative(&cumulative).is_err());
        assert_eq!(plan.transfers.readback, 0);

        for surface in [&ordinary, &cumulative] {
            runtime.set_linked_selection(surface, brush, slice).unwrap();
        }
        let (expected_histogram, expected_cumulative) = counts(bins, REPEATS, 32, 64);
        assert_eq!(
            runtime.linked_histogram(&ordinary).unwrap(),
            expected_histogram
        );
        assert_eq!(
            runtime.linked_histogram(&cumulative).unwrap(),
            expected_histogram
        );
        assert_eq!(
            runtime.linked_cumulative(&cumulative).unwrap(),
            expected_cumulative
        );

        if bins == 5 {
            let hist = runtime.read_linked_rgba(&ordinary).unwrap();
            let prefix = runtime.read_linked_rgba(&cumulative).unwrap();
            let [x, y, w, h] = link_layout(SIZE[0] as f32, SIZE[1] as f32)
                .unwrap()
                .histogram;
            assert!((y as usize..(y + h) as usize).any(|row| {
                let offset = row * SIZE[0] as usize * 4;
                let pixels = offset + x as usize * 4..offset + (x + w) as usize * 4;
                hist[pixels.clone()] != prefix[pixels]
            }));
        }
        assert!(
            runtime
                .set_linked_selection(&cumulative, brush, [1.0, 0.0])
                .is_err()
        );
        assert!(
            runtime
                .set_linked_camera(&cumulative, [f32::NAN, 0.0])
                .is_err()
        );
        runtime.set_linked_camera(&cumulative, [1.0, 0.5]).unwrap();
        assert_eq!(
            runtime.linked_cumulative(&cumulative).unwrap(),
            expected_cumulative
        );

        let baseline = runtime
            .prepare_linked_compaction(&projection, SIZE, ANGLES)
            .unwrap();
        let mut compact = runtime
            .prepare_linked_compaction_with_distribution(
                &projection,
                SIZE,
                ANGLES,
                LinkedDistribution::Cumulative,
            )
            .unwrap();
        let compact_plan = compact.plan();
        assert_eq!(compact_plan.cumulative_bytes, cumulative.cumulative_bytes());
        assert_eq!(
            compact_plan.peak_resident_bytes - baseline.plan().peak_resident_bytes,
            compact_plan.cumulative_bytes
        );
        assert_eq!(
            compact_plan.stages().count(),
            baseline.plan().stages().count() + 1
        );
        assert_eq!(compact_plan.automatic_readback_bytes, 0);
        assert!(compact.surface().is_none());
        for (cut, expected_rows) in [(FULL, true), (EMPTY, false), (FULL, true)] {
            runtime.select_linked_compaction(&mut compact, cut).unwrap();
            let surface = compact.surface().unwrap();
            runtime.set_linked_selection(surface, brush, slice).unwrap();
            if expected_rows {
                assert_eq!(
                    runtime.linked_histogram(surface).unwrap(),
                    expected_histogram
                );
                assert_eq!(
                    runtime.linked_cumulative(surface).unwrap(),
                    expected_cumulative
                );
            } else {
                assert_eq!(
                    runtime.linked_cumulative(surface).unwrap(),
                    vec![0; 4 + 2 * bins]
                );
                assert_eq!(
                    runtime.linked_histogram(surface).unwrap(),
                    vec![0; 4 + 2 * bins]
                );
            }
        }
    }

    let (program, kernel) = chart(5, "sqrt(z)");
    let words = [0.0f32, 0.0, -1.0, 1.0, 1.0, 1.0].map(f32::to_bits);
    let plan = kernel.plan(&program["cloud"], &words, 0, true).unwrap();
    let projection = runtime
        .dispatch_linked_projection(&kernel, &plan, &words)
        .unwrap();
    let mut compact = runtime
        .prepare_linked_compaction_with_distribution(
            &projection,
            SIZE,
            ANGLES,
            LinkedDistribution::Cumulative,
        )
        .unwrap();
    runtime
        .select_linked_compaction(&mut compact, FULL)
        .unwrap();
    assert_eq!(
        runtime
            .inspect_linked_compaction(&compact)
            .unwrap()
            .projection_errors,
        1
    );
    assert_eq!(
        runtime
            .linked_cumulative(compact.surface().unwrap())
            .unwrap(),
        vec![0; 14]
    );
    eprintln!(
        "Cumulative GPU parity on {} {:?}",
        runtime.adapter.name, runtime.adapter.backend
    );
}

#[test]
#[ignore = "requires a native wgpu adapter and a quiet machine for paired timing"]
fn measure_cumulative_linked_updates() {
    use std::time::{Duration, Instant};

    const BINS: usize = 128;
    const REPEATS: usize = 512;
    const SAMPLES: usize = 16;
    let words = fixture(REPEATS);
    let (program, kernel) = chart(BINS, "z");
    let plan = kernel.plan(&program["cloud"], &words, 0, true).unwrap();
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    let projection = runtime
        .dispatch_linked_projection(&kernel, &plan, &words)
        .unwrap();
    let mut histogram = runtime
        .prepare_linked_compaction(&projection, SIZE, ANGLES)
        .unwrap();
    let mut cumulative = runtime
        .prepare_linked_compaction_with_distribution(
            &projection,
            SIZE,
            ANGLES,
            LinkedDistribution::Cumulative,
        )
        .unwrap();
    for graph in [&mut histogram, &mut cumulative] {
        runtime.select_linked_compaction(graph, FULL).unwrap();
    }
    runtime.wait().unwrap();
    let surfaces = [histogram.surface().unwrap(), cumulative.surface().unwrap()];
    let mut samples = [Vec::new(), Vec::new()];
    for step in 0..SAMPLES + 2 {
        let slice = [0.0, if step % 2 == 0 { 0.5 } else { 0.75 }];
        for order in 0..2 {
            let index = (step + order) % 2;
            let started = Instant::now();
            runtime
                .set_linked_selection(surfaces[index], [0.0, 0.0, 1.0, 1.0], slice)
                .unwrap();
            runtime.wait().unwrap();
            if step >= 2 {
                samples[index].push(started.elapsed());
            }
        }
    }
    // Explicit inspection follows all timing and checks both variants on the
    // same final brush. The sample includes the same 24-byte brush write.
    let (expected_bins, expected_prefix) = counts(BINS, REPEATS, 0, 96);
    assert_eq!(
        runtime.linked_histogram(surfaces[0]).unwrap(),
        expected_bins
    );
    assert_eq!(
        runtime.linked_histogram(surfaces[1]).unwrap(),
        expected_bins
    );
    assert_eq!(
        runtime.linked_cumulative(surfaces[1]).unwrap(),
        expected_prefix
    );
    for (surface, samples) in surfaces.into_iter().zip(&mut samples) {
        samples.sort_unstable();
        let ms = |time: Duration| time.as_secs_f64() * 1000.0;
        let p50 = (ms(samples[SAMPLES / 2 - 1]) + ms(samples[SAMPLES / 2])) / 2.0;
        let p95 = ms(samples[(95 * SAMPLES).div_ceil(100) - 1]);
        eprintln!(
            "{} {:?}, {:?}, {} rows × {BINS} bins, {SAMPLES} samples: p50 {p50:.3} ms, p95 {p95:.3} ms, prefix {} bytes",
            runtime.adapter.name,
            runtime.adapter.backend,
            surface.distribution(),
            words.len() / 3,
            surface.cumulative_bytes(),
        );
    }
}
