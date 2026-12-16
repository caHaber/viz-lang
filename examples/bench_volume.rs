//! Queue-complete native benchmark for checked resident volume rendering.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{env, error::Error, time::Instant};
use viz_gpu::{ResidentVolume, Runtime};
use viz_lang_compiler::{CHECKER, VolumeGrid, VolumeStyle, VolumeView, hash};
use viz_runtime::volume::{THERMAL_FIELD_ID, embedded_grid, thermal_grid};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const WARMUP: usize = 4;
const COLOR_ROW_ALIGNMENT: u64 = 256;

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1_000.0
}

fn ensure(condition: bool, message: &str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(message.into())
    }
}

fn draw(
    rt: &Runtime,
    resident: &mut ResidentVolume,
    view: &VolumeView,
    style: VolumeStyle,
) -> Result<f64> {
    let started = Instant::now();
    resident.draw_style(view, style)?;
    rt.wait()?;
    Ok(ms(started))
}

fn start(rt: &Runtime, grid: &VolumeGrid, size: [u32; 2]) -> Result<(ResidentVolume, f64)> {
    let started = Instant::now();
    let resident = rt.start_volume(grid, size)?;
    rt.wait()?;
    Ok((resident, ms(started)))
}

fn distribution(samples: &[f64]) -> Value {
    let mut sorted = samples.to_vec();
    sorted.sort_by(f64::total_cmp);
    let rank = |percent: usize| sorted[(sorted.len() * percent).div_ceil(100) - 1];
    json!({"count":samples.len(),"samples_ms":samples,"p50_ms":rank(50),"p95_ms":rank(95)})
}

fn views(dimensions: [u32; 3], levels: [f32; 2], count: usize) -> Vec<[VolumeView; 2]> {
    (0..count)
        .map(|index| {
            let orbit = index as f32 * 0.17_f32;
            let fixed = VolumeView {
                yaw: 0.51 + orbit,
                pitch: [0.24, 0.28, 0.32, 0.36][index % 4],
                zoom: 1.85,
                threshold: levels[0],
                opacity: 0.8,
                clip: (index % 2 != 0).then_some([2, dimensions[2] * 2 / 3]),
            };
            let varying = VolumeView {
                threshold: levels[(index + 1) % 2],
                ..fixed.clone()
            };
            [fixed, varying]
        })
        .collect()
}

// Count adjacent true-sample pairs independently of the shader and dual cells.
fn expected_quads(grid: &VolumeGrid, level: f32) -> u32 {
    let [nx, ny, nz] = grid.dimensions().map(|dimension| dimension as usize);
    let values = grid.values();
    let plane = nx * ny;
    let mut crossings = 0;
    for z in 0..nz {
        for y in 0..ny {
            for x in 0..nx {
                let index = x + nx * y + plane * z;
                let high = values[index] >= level;
                if x + 1 < nx {
                    crossings += u32::from((values[index + 1] >= level) != high);
                }
                if y + 1 < ny {
                    crossings += u32::from((values[index + nx] >= level) != high);
                }
                if z + 1 < nz {
                    crossings += u32::from((values[index + plane] >= level) != high);
                }
            }
        }
    }
    crossings
}

fn checked_inspection(
    rt: &Runtime,
    resident: &mut ResidentVolume,
    grid: &VolumeGrid,
    base: &VolumeView,
    levels: [f32; 2],
    pixels: bool,
) -> Result<Value> {
    let size = resident.plan().size;
    let mut quads = Vec::with_capacity(2);
    for level in levels {
        let expected = expected_quads(grid, level);
        let view = VolumeView {
            threshold: level,
            clip: None,
            ..base.clone()
        };
        let _ = draw(rt, resident, &view, VolumeStyle::Surface)?;
        let started = Instant::now();
        let actual = rt.inspect_volume_surface(resident)?;
        let elapsed = ms(started);
        ensure(
            actual == expected && actual > 0,
            "surface quad count differs from the nonempty CPU edge oracle",
        )?;
        quads.push(json!({"level":level,"level_bits":format!("{:08x}",level.to_bits()),
            "expected_quads":expected,"device_quads":actual,"readback_bytes":4,"queue_complete_ms":elapsed}));
    }
    let voxel = grid.dimensions().map(|dimension| dimension / 2);
    let expected = grid.voxel(voxel)?.to_bits();
    let started = Instant::now();
    let actual = rt.volume_voxel(resident, voxel)?.to_bits();
    let elapsed = ms(started);
    ensure(
        actual == expected,
        "resident voxel differs from checked grid sample",
    )?;
    let color = if pixels {
        let started = Instant::now();
        let rgba = rt.read_volume_rgba(resident)?;
        let elapsed = ms(started);
        let row_bytes = u64::from(size[0]) * 4;
        let staging =
            row_bytes.div_ceil(COLOR_ROW_ALIGNMENT) * COLOR_ROW_ALIGNMENT * u64::from(size[1]);
        ensure(
            rgba.len() as u64 == row_bytes * u64::from(size[1])
                && rgba.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 255),
            "explicit framebuffer has unexpected dimensions or alpha",
        )?;
        Some(
            json!({"bytes":rgba.len(),"staging_bytes":staging,"queue_complete_ms":elapsed,"rgba_sha256":format!("{:x}", Sha256::digest(&rgba))}),
        )
    } else {
        None
    };
    Ok(
        json!({"quad_count":quads,"voxel":{"index":voxel,"expected_bits":format!("{expected:08x}"),
        "device_bits":format!("{actual:08x}"),"readback_bytes":4,"queue_complete_ms":elapsed},
        "rgba":color,"total_readback_bytes":12 + if pixels {resident.plan().color_bytes} else {0}}),
    )
}

fn bench(
    rt: &Runtime,
    dataset: &str,
    samples: usize,
    size: [u32; 2],
    pixels: bool,
) -> Result<Value> {
    let started = Instant::now();
    let grid = match dataset {
        "plume" => thermal_grid()?,
        "strata" => embedded_grid(include_bytes!("../viz/examples/volume/strata.json"))?,
        _ => return Err("unknown volume dataset".into()),
    };
    let ingest_ms = ms(started);
    let [min, max] = grid.range().map(f64::from);
    let fractions = if dataset == "plume" {
        [0.16, 0.28]
    } else {
        [0.30, 0.55]
    };
    let levels = fractions.map(|fraction| (min + (max - min) * fraction) as f32);
    ensure(levels[0] < levels[1], "benchmark levels must differ")?;
    let schedule = views(grid.dimensions(), levels, WARMUP + samples);
    let initial = &schedule[0][0];
    let (mut fixed, start_ray) = start(rt, &grid, size)?;
    let first_ray = draw(rt, &mut fixed, initial, VolumeStyle::RayMarch)?;
    let ray_plan = fixed.plan().clone();
    let base_bytes = ray_plan.texture_bytes + ray_plan.uniform_bytes + ray_plan.color_bytes;
    ensure(
        fixed.surface_bytes() == 0 && ray_plan.automatic_readback_bytes == 0,
        "ray mode allocated a mesh or introduced automatic readback",
    )?;

    let mut ray = [Vec::with_capacity(samples), Vec::with_capacity(samples)];
    for (index, pair) in schedule.iter().enumerate() {
        for lane in [index % 2, (index + 1) % 2] {
            let elapsed = draw(rt, &mut fixed, &pair[lane], VolumeStyle::RayMarch)?;
            if index >= WARMUP {
                ray[lane].push(elapsed);
            }
        }
    }
    ensure(
        fixed.render_submissions() as usize == 1 + (WARMUP + samples) * 2
            && fixed.view_upload_bytes() == ray_plan.uniform_bytes * fixed.render_submissions(),
        "ray submissions or settings uploads differ from the scheduled frames",
    )?;

    let first_surface = draw(rt, &mut fixed, initial, VolumeStyle::Surface)?;
    let surface_plan = fixed.plan().clone();
    let detail = surface_plan
        .surface
        .as_ref()
        .ok_or("surface plan omitted its extraction recipe")?;
    let (mut varying, start_peer) = start(rt, &grid, size)?;
    let first_peer = draw(rt, &mut varying, initial, VolumeStyle::Surface)?;
    let mesh_bytes =
        detail.point_bytes + detail.edge_bytes + detail.indirect_bytes + detail.depth_bytes;
    let [x, y, z] = grid.dimensions().map(u64::from);
    let edge_capacity = (x - 1) * y * z + x * (y - 1) * z + x * y * (z - 1);
    ensure(
        ray_plan.texture_bytes == x * y * z * 4
            && ray_plan.uniform_bytes == 64
            && surface_plan.texture_bytes == ray_plan.texture_bytes
            && surface_plan.uniform_bytes == ray_plan.uniform_bytes
            && surface_plan.color_bytes == ray_plan.color_bytes
            && surface_plan.automatic_readback_bytes == 0
            && detail.point_bytes == (x + 1) * (y + 1) * (z + 1) * 32
            && detail.edge_bytes == edge_capacity * 4
            && detail.depth_bytes == surface_plan.color_bytes
            && detail.indirect_bytes == 16
            && fixed.surface_bytes() == mesh_bytes
            && varying.surface_bytes() == mesh_bytes,
        "surface allocations or automatic readback differ from the checked logical budget",
    )?;
    let mut surface = [Vec::with_capacity(samples), Vec::with_capacity(samples)];
    for (index, pair) in schedule.iter().enumerate() {
        for lane in [index % 2, (index + 1) % 2] {
            let resident = if lane == 0 { &mut fixed } else { &mut varying };
            let elapsed = draw(rt, resident, &pair[lane], VolumeStyle::Surface)?;
            if index >= WARMUP {
                surface[lane].push(elapsed);
            }
        }
    }
    let surface_draws = (1 + WARMUP + samples) as u64;
    ensure(
        fixed.surface_extractions() == 1
            && varying.surface_extractions() == surface_draws
            && fixed.surface_draws() == surface_draws
            && varying.surface_draws() == surface_draws
            && varying.render_submissions() == surface_draws
            && fixed.view_upload_bytes() == ray_plan.uniform_bytes * fixed.render_submissions()
            && varying.view_upload_bytes() == ray_plan.uniform_bytes * varying.render_submissions(),
        "resident surface refreshes did not match the fixed and changing-level schedules",
    )?;

    let warm = [[&ray[0], &ray[1]], [&surface[0], &surface[1]]].map(|modes| {
        json!({
            "fixed_level":distribution(modes[0]),"changing_level":distribution(modes[1]),
        })
    });
    let inspection = checked_inspection(rt, &mut fixed, &grid, initial, levels, pixels)?;
    let field_id = (dataset == "plume").then_some(THERMAL_FIELD_ID);
    let workload_id = hash(&(
        "viz-volume-benchmark-workload@1",
        dataset,
        grid.id(),
        field_id,
        size,
        WARMUP,
        samples,
        &schedule,
        &ray_plan.shader_hash,
        &surface_plan.shader_hash,
    ));
    Ok(json!({
        "dataset":dataset,"grid_id":grid.id(),"dimensions":grid.dimensions(),"metadata":grid.metadata(),
        "field_id":field_id,"viewport":size,"levels":levels,"level_bits":levels.map(|level|format!("{:08x}",level.to_bits())),
        "workload_id":workload_id,"alternate_first_lane":true,"warmup_frames_per_lane":WARMUP,
        "view_schedule":schedule,
        "setup_ms":{"checked_grid":ingest_ms,"ray_start_and_upload_queue_complete":start_ray,
            "first_ray_draw_queue_complete":first_ray,"first_surface_allocation_extraction_and_draw_queue_complete":first_surface,
            "second_resident_start_and_upload_queue_complete":start_peer,
            "second_resident_first_surface_allocation_extraction_and_draw_queue_complete":first_peer},
        "ray":{"plan":ray_plan,"logical_resident_bytes":base_bytes,"warm":warm[0]},
        "surface":{"plan":surface_plan,"logical_resident_bytes_per_instance":base_bytes+mesh_bytes,
            "two_instance_logical_resident_bytes":2*(base_bytes+mesh_bytes),
            "warm":warm[1],"extractions_before_inspection":{"fixed":1,"changing":surface_draws},
            "draws_before_inspection_per_lane":surface_draws},
        "transfers":{"initial_samples_bytes_per_resident":ray_plan.texture_bytes,"residents_uploaded":2,
            "uniform_bytes_per_frame":ray_plan.uniform_bytes,"automatic_readback_bytes":0,
            "geometry_upload_bytes":0,"warm_timed_sample_readback_bytes":0},
        "correctness_and_budget":"passed","explicit_inspection":inspection,
    }))
}

fn run() -> Result<Value> {
    let mut args = env::args().skip(1);
    let datasets = args.next().unwrap_or_else(|| "both".into());
    let samples = args.next().as_deref().unwrap_or("31").parse::<usize>()?;
    let width = args.next().as_deref().unwrap_or("512").parse::<u32>()?;
    let height = args.next().as_deref().unwrap_or("384").parse::<u32>()?;
    let pixels = match args.next().as_deref() {
        Some("--pixels") => true,
        None => false,
        _ => return Err("unexpected trailing option; expected --pixels".into()),
    };
    let datasets = match datasets.as_str() {
        "plume" => &["plume"][..],
        "strata" => &["strata"][..],
        "both" => &["plume", "strata"][..],
        _ => {
            return Err(
                "usage: bench_volume [plume|strata|both] [samples] [width] [height] [--pixels]"
                    .into(),
            );
        }
    };
    ensure(
        (2..=1000).contains(&samples) && args.next().is_none(),
        "expected 2–1000 samples per lane and no extra arguments",
    )?;
    let started = Instant::now();
    let rt = pollster::block_on(Runtime::new())?;
    rt.wait()?;
    let adapter_ms = ms(started);
    let studies = datasets
        .iter()
        .map(|dataset| bench(&rt, dataset, samples, [width, height], pixels))
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({
        "format":"viz-lang:volume-benchmark@1","checker":&*CHECKER,"debug_assertions":cfg!(debug_assertions),
        "clock":"host monotonic until native GPU queue complete", "adapter_and_device_ms":adapter_ms,
        "device":{"name":rt.adapter.name,"backend":format!("{:?}",rt.adapter.backend),
            "type":format!("{:?}",rt.adapter.device_type),"driver":rt.adapter.driver,"driver_info":rt.adapter.driver_info},
        "host":{"os":env::consts::OS,"arch":env::consts::ARCH},
        "studies":studies,
    }))
}

fn main() -> Result<()> {
    println!("{}", serde_json::to_string(&run()?)?);
    Ok(())
}
