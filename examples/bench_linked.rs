//! Queue-complete native benchmark for synthetic linked scatterplots.
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{env, error::Error, time::Instant};
use viz_gpu::Runtime;
use viz_lang_compiler::{CHECKER, gpu_kernel, hash, parse, verify};

const SOURCE: &str = "
pub chart field(x:f64, y:f64, z:f64) {
    compute gpu;
    missing reject;
    link { projection x, y; histogram z, 32; }
    scatter3d(x, y, z);
}
";
const VIEWPORT: [u32; 2] = [768, 512];
const BRUSHES: [[f32; 4]; 2] = [[0.25, 0.25, 0.75, 0.75], [0.0, 0.0, 0.5, 0.25]];

fn elapsed(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1_000.0
}

fn words_sha(words: impl IntoIterator<Item = u32>) -> String {
    let mut digest = Sha256::new();
    for word in words {
        digest.update(word.to_le_bytes());
    }
    format!("{:x}", digest.finalize())
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let rows = args.next().as_deref().unwrap_or("4096").parse::<usize>()?;
    let samples = args.next().as_deref().unwrap_or("7").parse::<usize>()?;
    if !(64..=1_048_576).contains(&rows) || samples == 0 || args.next().is_some() {
        return Err("usage: bench_linked [rows (64–1048576)] [positive sample count]".into());
    }

    let start = Instant::now();
    let program = parse(SOURCE)?;
    let report = verify(&program)?;
    let kernel = gpu_kernel(&program, &report.facts, "field")?;
    let compiler_ms = elapsed(start);

    let start = Instant::now();
    let mut words = Vec::with_capacity(rows * 3);
    let mut expected_bins = [[0u32; 32]; 3];
    for row in 0..rows {
        let x = row % 64;
        let y = (row * 13 + row / 64) % 64;
        let z = (row * 31 + row / 4_096) % 64;
        words.extend([x, y, z].map(|value| (value as f32).to_bits()));
        let bin = (z * 32 / 63).min(31);
        expected_bins[0][bin] += 1;
        expected_bins[1][bin] += u32::from((16..=47).contains(&x) && (16..=47).contains(&y));
        expected_bins[2][bin] += u32::from(x <= 31 && y <= 15);
    }
    let generate_ms = elapsed(start);
    let start = Instant::now();
    let plan = kernel.plan(&program["field"], &words, 0, true)?;
    let links = plan
        .links
        .as_ref()
        .ok_or("device plan has no linked views")?;
    let plan_ms = elapsed(start);

    let start = Instant::now();
    let mut runtime = pollster::block_on(Runtime::new())?;
    let adapter_ms = elapsed(start);
    let start = Instant::now();
    let uploaded = runtime.upload(&words, kernel.columns)?;
    runtime.wait()?;
    let upload_ms = elapsed(start);
    let start = Instant::now();
    let resident = runtime.dispatch_uploaded(&kernel, &uploaded, None)?;
    runtime.wait()?;
    let cold_project_ms = elapsed(start);
    let start = Instant::now();
    let surface = runtime.render_linked_plan(&resident, &plan, VIEWPORT, [0.72, 0.53])?;
    runtime.wait()?;
    let cold_link_ms = elapsed(start);

    for brush in BRUSHES {
        runtime.set_linked_brush(&surface, brush)?;
        runtime.wait()?;
    }
    let mut brush_ms = Vec::with_capacity(samples);
    for i in 0..samples {
        let start = Instant::now();
        runtime.set_linked_brush(&surface, BRUSHES[i % BRUSHES.len()])?;
        runtime.wait()?;
        brush_ms.push(elapsed(start));
    }
    // Parity and explicit readbacks start only after the warm timing lane.
    let start = Instant::now();
    let projection = runtime.read(&resident)?;
    let expected_projection = words
        .as_chunks::<3>()
        .0
        .iter()
        .map(|row| [row[0], row[1], row[2], 1.0_f32.to_bits()]);
    if projection.len() != rows || !projection.iter().copied().eq(expected_projection) {
        return Err("full projection differs from the independent input oracle".into());
    }
    let projection_sha = words_sha(projection.into_iter().flatten());
    let projection_inspection_ms = elapsed(start);

    let mut inspection = Vec::new();
    for (index, brush) in BRUSHES.into_iter().enumerate() {
        runtime.set_linked_brush(&surface, brush)?;
        runtime.wait()?;
        let start = Instant::now();
        let counters = runtime.linked_histogram(&surface)?;
        let selected = expected_bins[index + 1].iter().sum::<u32>();
        let peak = *expected_bins[0].iter().max().unwrap();
        if counters.len() != 68
            || counters[..4] != [rows as u32, selected, peak, 0]
            || counters[4..36] != expected_bins[0]
            || counters[36..] != expected_bins[index + 1]
        {
            return Err(format!(
                "linked histogram differs from the independent oracle for brush {index}"
            )
            .into());
        }
        let counter_ms = elapsed(start);
        let start = Instant::now();
        let pixels = runtime.read_linked_rgba(&surface)?;
        let color_ms = elapsed(start);
        if pixels.len() != (VIEWPORT[0] * VIEWPORT[1] * 4) as usize {
            return Err("linked RGBA length differs from the requested viewport".into());
        }
        inspection.push(json!({
            "brush":brush, "histogram":counters,
            "histogram_bytes":counters.len()*4, "histogram_ms":counter_ms,
            "rgba_sha256":format!("{:x}",Sha256::digest(&pixels)), "rgba_bytes":pixels.len(),
            "rgba_ms":color_ms,
        }));
    }
    let link_program = plan
        .linked_program
        .as_ref()
        .ok_or("linked plan omitted checked helpers")?;

    println!(
        "{}",
        json!({
            "adapter": {
                "name": runtime.adapter.name,
                "backend": format!("{:?}", runtime.adapter.backend),
                "device_type": format!("{:?}", runtime.adapter.device_type),
                "driver": runtime.adapter.driver
            },
            "format":"viz-lang:linked-benchmark@2",
            "synthetic_input": {"rows": rows, "columns": 3, "bytes": words.len() * 4,
                "sha256": words_sha(words.iter().copied())},
            "fingerprints":{
                "checker": CHECKER.as_str(), "kernel":kernel.id, "project_wgsl":kernel.shader_hash,
                "bounds_wgsl":hash(&viz_lang_compiler::bounds_shader(kernel.precision)),
                "linked_wgsl":link_program.histogram_recipe(links.bins,false)?.shader_hash,
            },
            "viewport": VIEWPORT,
            "histogram_bins": links.bins,
            "brushes": BRUSHES,
            "warm_up_brush_updates": 2,
            "setup_ms": {
                "compile": compiler_ms, "generate_input": generate_ms, "plan": plan_ms,
                "adapter": adapter_ms, "upload": upload_ms, "cold_project": cold_project_ms,
                "cold_link": cold_link_ms
            },
            "brush_redraw_queue_complete_ms": brush_ms,
            "automatic_readback_bytes": 0,
            "inspection":{
                "projection_sha256":projection_sha, "projection_bytes":rows*16,
                "projection_ms":projection_inspection_ms, "brushes":inspection
            },
        })
    );
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
