//! Reproduce a bounded planar trajectory study from the checked kernel pair.
use super::{device::to_png, io_error, json_error, read};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, io::Write, time::Instant};
use viz_gpu::Runtime;
use viz_lang_compiler::{Diagnostic, FlowField, Program, VizResult, hash};
use viz_runtime::flow_seed::FlowSeedRecipe;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Study {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    grid: Option<[u32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    seed: Option<FlowSeedRecipe>,
    history: u32,
    viewport: [u32; 2],
    steps: u32,
    start_s: f64,
    dt_s: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    selected_seed: Option<u32>,
    #[serde(default, skip_serializing)]
    expected_seed_sha256: Option<String>,
    // Bind execution to an inspected plan without including the guard in its own hash.
    #[serde(default, skip_serializing)]
    expected_identity: Option<String>,
}

impl Study {
    fn recipe(&self) -> VizResult<FlowSeedRecipe> {
        match (self.grid, self.seed) {
            (Some(grid), None) => Ok(FlowSeedRecipe::Grid { grid }),
            (None, Some(seed)) => Ok(seed),
            _ => Err(Diagnostic::new("E_FLOW", "supply either grid or seed")),
        }
    }

    // Keep this independent midpoint formula for the explicit device
    // comparison, rather than sharing the checked production advance.
    fn scalar_endpoint(
        &self,
        program: &Program,
        names: [&str; 2],
        seed: [f32; 2],
    ) -> VizResult<([f64; 2], f64)> {
        let velocity = |point: [f64; 2], time: f64| -> VizResult<[f64; 2]> {
            let [x, y] = point;
            let component = |name| {
                viz_lang_compiler::run(program, name, vec![json!(x), json!(y), json!(time)])?
                    .as_f64()
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| Diagnostic::new("E_FLOW", "invalid scalar flow velocity"))
            };
            Ok([component(names[0])?, component(names[1])?])
        };
        let move_point = |[x, y]: [f64; 2], [u, v]: [f64; 2], dt: f64| {
            [(x + dt * u).clamp(0.0, 2.0), (y + dt * v).clamp(0.0, 1.0)]
        };
        let mut point = seed.map(f64::from);
        let mut speed = 0.0;
        let half = self.dt_s * 0.5;
        for index in 0..self.steps {
            let t = self.start_s + f64::from(index) * self.dt_s;
            let midpoint = move_point(point, velocity(point, t)?, half);
            let [u, v] = velocity(midpoint, t + half)?;
            point = move_point(point, [u, v], self.dt_s);
            speed = u.hypot(v);
        }
        Ok((point, speed))
    }
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.
}

pub(super) fn run(
    program: &Program,
    names: [&str; 2],
    request: &str,
    output: Option<&str>,
) -> VizResult<Value> {
    let spec = read(request)?;
    let study: Study = serde_json::from_str(&spec).map_err(json_error)?;
    let start = Instant::now();
    let clock = FlowField::clock(study.start_s, study.dt_s, study.steps)?;
    let clock_ms = ms(start);
    let recipe = study.recipe()?;
    let count = recipe.count()?;
    if study
        .selected_seed
        .is_some_and(|seed| seed as usize >= count)
    {
        return Err(
            Diagnostic::new("E_FLOW", "selected_seed is outside the seed recipe")
                .details(json!({"selected_seed":study.selected_seed,"count":count})),
        );
    }
    let start = Instant::now();
    let field = FlowField::compile(program, names)?;
    let plan = field.plan(count, study.history, study.viewport)?;
    let compile_ms = ms(start);
    let start = Instant::now();
    let seeds = recipe.seeds()?;
    let seed_ms = ms(start);
    if let Some(expected) = &study.expected_seed_sha256
        && expected != &seeds.sha256
    {
        return Err(
            Diagnostic::new("E_FLOW_SEED_STALE", "the flow seed words changed")
                .details(json!({"expected":expected,"actual":seeds.sha256})),
        );
    }
    let identity = match (study.seed, study.selected_seed) {
        (None, None) => hash(&(
            "viz-lang:flow-study@1",
            field.id(),
            &plan.shader_hash,
            &study,
        )),
        _ => hash(&(
            "viz-lang:flow-study@2",
            field.id(),
            &plan.shader_hash,
            &study,
            &seeds.sha256,
        )),
    };
    if let Some(expected) = &study.expected_identity
        && expected != &identity
    {
        return Err(
            Diagnostic::new("E_STALE", "the flow study or its checked field has changed")
                .details(json!({"expected":expected, "actual":identity})),
        );
    }
    let mut description = json!(field);
    description.as_object_mut().unwrap().remove("wgsl");
    let [epoch, dt] = clock.steps[0];
    let mut report = json!({"target":"webgpu", "field":description,"plan":plan,"executed":false,
        "workload":study,
        "seed":{"recipe":recipe,"sha256":seeds.sha256,"xy_f32_bytes":count * 8},
        "clock_f32":{"start_s":epoch, "dt_s":dt, "last_start_s":clock.steps[clock.steps.len()-1][0],
            "start_rounded":clock.start_rounded, "dt_rounded":clock.dt_rounded,
            "conversion":"Each step start is computed in f64, then sent as an explicit f32 clock."},
        "provenance":"synthetic seeds, local +X right, +Y up, metres and seconds",
        "identity":identity, "timing_ms":{"field_and_plan":compile_ms,"seed_generation":seed_ms,"clock_build":clock_ms}});
    let selected_reference = study.selected_seed.and_then(|index| {
        let seed = seeds.points[index as usize];
        let start = Instant::now();
        let reference = study.scalar_endpoint(program, names, seed);
        report["timing_ms"]["selected_reference"] = json!(ms(start));
        let receipt = match &reference {
            Ok((position, midpoint_speed)) => {
                json!({"precision":"f64","method":"independent midpoint arithmetic with checked velocity components",
                    "position":position,"midpoint_speed":midpoint_speed})
            }
            Err(error) => json!({"precision":"f64","error":error}),
        };
        report["selected"] = json!({
            "index":index,"seed":seed,"reference":receipt,"device":null
        });
        reference.ok()
    });
    let Some(path) = output else {
        return Ok(report);
    };
    if std::path::Path::new(path).try_exists().map_err(io_error)? {
        return Err(
            Diagnostic::new("E_IO", "flow output already exists").hint("Choose a new PNG path")
        );
    }
    let start = Instant::now();
    let gpu = pollster::block_on(Runtime::new())?;
    report["adapter"] = json!({"name":gpu.adapter.name,"backend":format!("{:?}",gpu.adapter.backend),"driver":gpu.adapter.driver});
    report["timing_ms"]["adapter"] = json!(ms(start));
    let start = Instant::now();
    let mut simulation = gpu.start_flow(&field, &seeds.points, study.history, study.viewport)?;
    // Flush the initial staging write before measuring the first dispatch.
    gpu.queue.submit([]);
    gpu.wait()?;
    report["timing_ms"]["compile_pipeline_allocate_upload_wait"] = json!(ms(start));
    let start = Instant::now();
    let mut batches = 0_u64;
    for batch in clock.steps.chunks(plan.batch_steps as usize) {
        simulation.advance_batch(batch)?;
        batches += 1;
    }
    simulation.draw()?;
    gpu.wait()?;
    report["timing_ms"]["steps_draw_wait"] = json!(ms(start));
    let start = Instant::now();
    let failed = gpu.flow_failures(&simulation)?;
    if failed != 0 {
        return Err(Diagnostic::new(
            "E_GPU_GUARD",
            "one or more trajectories failed the arithmetic guard",
        )
        .details(json!({"failed_particles":failed,"guard_inspection_bytes":4})));
    }
    report["timing_ms"]["guard_inspection"] = json!(ms(start));
    let mut selected_inspection = 0;
    if let Some(index) = study.selected_seed {
        let start = Instant::now();
        let [x, y, midpoint_speed, valid] = gpu.flow_particle(&simulation, index, 0)?;
        selected_inspection = 16;
        report["timing_ms"]["selected_inspection"] = json!(ms(start));
        let error = selected_reference.map(|(reference, reference_speed)| {
            (
                [
                    (f64::from(x) - reference[0]).abs(),
                    (f64::from(y) - reference[1]).abs(),
                ],
                (f64::from(midpoint_speed) - reference_speed).abs(),
            )
        });
        report["selected"]["device"] = json!({"precision":"f32","position":[x,y],
            "midpoint_speed":midpoint_speed, "valid":valid == 1.0,
            "absolute_position_error":error.map(|(position, _)| position),
            "absolute_midpoint_speed_error":error.map(|(_, speed)| speed)});
    }
    let start = Instant::now();
    let pixels = gpu.read_flow_rgba(&simulation)?;
    report["timing_ms"]["pixel_export"] = json!(ms(start));
    let [w, h] = study.viewport;
    let start = Instant::now();
    let encoded = to_png(&pixels, w, h)?;
    let mut file = fs::File::create_new(path).map_err(io_error)?;
    file.write_all(&encoded).map_err(io_error)?;
    report["timing_ms"]["encode_and_write"] = json!(ms(start));
    report["executed"] = json!(true);
    report["guard_failures"] = json!(failed);
    let clock_upload = plan.clock_step_bytes * u64::from(study.steps);
    let settings_upload = plan.settings_bytes * batches;
    report["dispatches"] = json!({"advance_batches":batches,"steps":study.steps,"draws":1});
    report["transfers"] = json!({"seed_upload":plan.seed_upload_bytes,"step_upload":clock_upload + settings_upload,
        "clock_upload":clock_upload,"step_settings_upload":settings_upload,
        "automatic_readback":0,"guard_inspection":4,"selected_inspection":selected_inspection,"pixel_export":pixels.len(),
        "padded_export_copy":u64::from((w*4).div_ceil(256))*256*u64::from(h),"png_bytes":encoded.len()});
    Ok(report)
}
