//! Guarded native execution of the gallery's checked WebGPU volume study.
use super::{device::to_png, io_error, json_error};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, Read, Write},
    time::Instant,
};
use viz_gpu::Runtime;
use viz_lang_compiler::{CHECKER, Diagnostic, VizResult, VolumeGrid, VolumeStyle, VolumeView};
use viz_runtime::volume::{
    MAX_VOLUME_FILE_BYTES, THERMAL_FIELD_ID, embedded_grid, study_identity, thermal_grid,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Study {
    viewport: [u32; 2],
    view: Option<VolumeView>,
    inspect: Option<[u32; 3]>,
    #[serde(default)]
    style: VolumeStyle,
    #[serde(default)]
    inspect_surface: bool,
    expected_identity: Option<String>,
}

pub(super) fn read_checked(path: &str, limit: usize) -> VizResult<Vec<u8>> {
    let input: Box<dyn Read> = if path == "-" {
        Box::new(io::stdin())
    } else {
        Box::new(File::open(path).map_err(io_error)?)
    };
    let mut bytes = Vec::new();
    input
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() > limit {
        return Err(Diagnostic::new("E_VOLUME", "input exceeds the byte budget")
            .details(json!({"limit":limit})));
    }
    Ok(bytes)
}

pub(super) fn profile(data: &str, request: &str) -> VizResult<Value> {
    let spec = serde_json::from_slice(&read_checked(request, 16_384)?).map_err(json_error)?;
    match data {
        "plume" | "strata" => viz_runtime::volume_profile::public_profile(data, spec),
        _ => {
            let grid = embedded_grid(&read_checked(data, MAX_VOLUME_FILE_BYTES)?)?;
            viz_runtime::volume_profile::local_profile(&grid, spec)
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ContourRequest {
    axis: u32,
    index: u32,
    level: f64,
    expected_grid: Option<String>,
    expected_identity: Option<String>,
}

/// Extract the same X-fastest physical plane as the browser. The transport
/// carries just this plane into the portable contour evaluator.
pub(super) fn contours(data: &str, request: &str) -> VizResult<Value> {
    let ContourRequest {
        axis,
        index,
        level,
        expected_grid,
        expected_identity,
    } = serde_json::from_slice(&read_checked(request, 16_384)?).map_err(json_error)?;
    let (u, v) = match axis {
        0 => (1, 2),
        1 => (0, 2),
        2 => (0, 1),
        _ => {
            return Err(Diagnostic::new(
                "E_CONTOUR",
                "choose axis 0 (X), 1 (Y) or 2 (Z)",
            ));
        }
    };
    let grid = match data {
        "plume" => thermal_grid()?,
        "strata" => embedded_grid(include_bytes!("../viz/examples/volume/strata.json"))?,
        _ => embedded_grid(&read_checked(data, MAX_VOLUME_FILE_BYTES)?)?,
    };
    if let Some(expected) = expected_grid
        && expected != grid.id()
    {
        return Err(Diagnostic::new("E_STALE", "the scalar grid changed")
            .details(json!({"expected":expected,"actual":grid.id()})));
    }
    let info = grid.metadata();
    let normal = axis as usize;
    if index >= info.dimensions[normal] {
        return Err(Diagnostic::new(
            "E_CONTOUR",
            "slice index outside the checked grid",
        ));
    }
    let spec = viz_runtime::contour::ContourSpec {
        dimensions: [info.dimensions[u], info.dimensions[v]],
        origin: [info.origin[u], info.origin[v]],
        spacing: [info.spacing[u], info.spacing[v]],
        spatial_units: info.spatial_units.clone(),
        value_units: info.value_units.clone(),
        level,
    };
    let mut at = [0; 3];
    at[normal] = index;
    let coordinate = grid.coordinates(at)?[normal];
    let [width, height] = spec.dimensions;
    let mut plane = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        at[v] = y;
        for x in 0..width {
            at[u] = x;
            plane.push(grid.voxel(at)?);
        }
    }
    let result = viz_runtime::contour::contours(&spec, &plane)?;
    let profile = "viz-lang:volume-contours@1";
    let identity = viz_lang_compiler::hash(&(profile, grid.id(), axis, index, &result["identity"]));
    if let Some(expected) = expected_identity
        && expected != identity
    {
        return Err(Diagnostic::new(
            "E_STALE",
            "the contour plane, level or implementation changed",
        )
        .details(json!({"expected":expected,"actual":identity})));
    }
    Ok(json!({
        "profile":profile,"identity":identity,"grid":grid.id(),
        "axis":axis,"index":index,"coordinate":coordinate,"plane_axes":[u,v],
        "frame":info.frame,"data_kind":info.data_kind,"provenance":info.provenance,
        "plane":result
    }))
}

fn default_view(grid: &VolumeGrid, generated: bool) -> VolumeView {
    let [lo, hi] = grid.range().map(f64::from);
    VolumeView {
        yaw: 0.5,
        pitch: 0.28,
        zoom: 1.85,
        threshold: (lo + (hi - lo) * if generated { 0.16 } else { 0.30 }) as f32,
        opacity: 0.8,
        clip: None,
    }
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.
}

pub(super) fn run(data: &str, request: &str, output: Option<&str>) -> VizResult<Value> {
    let study: Study =
        serde_json::from_slice(&read_checked(request, 16_384)?).map_err(json_error)?;
    if study.inspect_surface && study.style != VolumeStyle::Surface {
        return Err(Diagnostic::new(
            "E_VOLUME",
            "inspect_surface requires surface style",
        ));
    }
    let start = Instant::now();
    let (grid, field_id, input_bytes) = if data == "plume" {
        (thermal_grid()?, Some(THERMAL_FIELD_ID), 0)
    } else {
        let bytes = read_checked(data, MAX_VOLUME_FILE_BYTES)?;
        (embedded_grid(&bytes)?, None, bytes.len())
    };
    let ingest_ms = ms(start);
    let start = Instant::now();
    let view = study
        .view
        .unwrap_or_else(|| default_view(&grid, field_id.is_some()));
    let plan = grid.plan(study.viewport)?.for_style(study.style)?;
    let uniforms = plan.uniforms(&view)?;
    let identity = study_identity(&plan, &view, study.inspect, field_id)?;
    if let Some(expected) = study.expected_identity
        && expected != identity
    {
        return Err(Diagnostic::new(
            "E_STALE",
            "the volume, checker or requested view has changed",
        )
        .details(json!({"expected":expected,"actual":identity})));
    }
    let mut replay = json!({"viewport":study.viewport,"view":view,"inspect":study.inspect,"expected_identity":identity});
    if study.style == VolumeStyle::Surface {
        replay["style"] = json!(study.style);
        if study.inspect_surface {
            replay["inspect_surface"] = json!(true);
        }
    }
    let mut report = json!({
        "profile":"viz-lang:volume-study@1","identity":identity, "checker":&*CHECKER,
        "target":"webgpu", "executed":false,
        "source":if field_id.is_some() {"std::geometry::thermal_plume"} else {"embedded_float32"},
        "field_id":field_id,"metadata":grid.metadata(),"plan":plan,"request":replay,
        "uniforms":uniforms,"input_bytes":input_bytes,
        "checks":["metadata","finite_float32_samples","viewport","view","naga_wgsl"],
        "timing_ms":{"ingestion_and_hash":ingest_ms,"shader_and_plan":ms(start)},
    });
    if let Some(surface) = &plan.surface {
        report["surface_memory"] = json!({
            "point_bytes":surface.point_bytes,"edge_bytes":surface.edge_bytes,
            "indirect_bytes":surface.indirect_bytes,"depth_bytes":surface.depth_bytes,
            "additional_logical_bytes":surface.point_bytes+surface.edge_bytes+surface.indirect_bytes+surface.depth_bytes,
            "shared_logical_bytes":plan.texture_bytes+plan.uniform_bytes+plan.color_bytes,
        });
        report["surface_inspection"] = Value::Null;
    }
    if let Some(index) = study.inspect {
        let value = grid.voxel(index)?;
        report["voxel"] = json!({"index":index,"coordinates":grid.coordinates(index)?,
            "value":value,"bits":value.to_bits(),"device_checked":false});
    }
    let Some(path) = output else {
        return Ok(report);
    };
    if std::path::Path::new(path).try_exists().map_err(io_error)? {
        return Err(
            Diagnostic::new("E_IO", "volume output already exists").hint("Choose a new PNG path")
        );
    }
    let start = Instant::now();
    let gpu = pollster::block_on(Runtime::new())?;
    report["adapter"] = json!({"name":gpu.adapter.name,
        "backend":format!("{:?}",gpu.adapter.backend),"driver":gpu.adapter.driver});
    report["timing_ms"]["adapter"] = json!(ms(start));
    if plan.surface.is_some() {
        let limits = gpu.device.limits();
        report["adapter"]["surface_limits"] = json!({
            "max_buffer_size":limits.max_buffer_size,
            "max_storage_buffer_binding_size":limits.max_storage_buffer_binding_size,
            "max_storage_buffers_per_shader_stage":limits.max_storage_buffers_per_shader_stage,
            "max_compute_workgroups_per_dimension":limits.max_compute_workgroups_per_dimension,
            "max_compute_invocations_per_workgroup":limits.max_compute_invocations_per_workgroup,
        });
    }
    let start = Instant::now();
    let mut scene = gpu.start_volume(&grid, study.viewport)?;
    gpu.wait()?;
    report["timing_ms"]["compile_pipeline_allocate_upload_wait"] = json!(ms(start));
    let start = Instant::now();
    scene.draw_style(&view, study.style)?;
    gpu.wait()?;
    report["timing_ms"]["draw_wait"] = json!(ms(start));
    if let Some(index) = study.inspect {
        let start = Instant::now();
        let device = gpu.volume_voxel(&scene, index)?;
        report["timing_ms"]["voxel_inspection"] = json!(ms(start));
        let expected = grid.voxel(index)?.to_bits();
        if device.to_bits() != expected {
            return Err(
                Diagnostic::new("E_GPU_GUARD", "volume texture disagrees with the input").details(
                    json!({"index":index,"expected_bits":expected,"actual_bits":device.to_bits()}),
                ),
            );
        }
        report["voxel"]["device_checked"] = json!(true);
    }
    if study.inspect_surface {
        let start = Instant::now();
        let quads = gpu.inspect_volume_surface(&scene)?;
        report["timing_ms"]["surface_inspection"] = json!(ms(start));
        report["surface_inspection"] = json!({"quad_count":quads,"readback_bytes":4});
    }
    let start = Instant::now();
    let rgba = gpu.read_volume_rgba(&scene)?;
    report["timing_ms"]["pixel_export"] = json!(ms(start));
    let [w, h] = study.viewport;
    let start = Instant::now();
    let png = to_png(&rgba, w, h)?;
    let mut file = File::create_new(path).map_err(io_error)?;
    file.write_all(&png).map_err(io_error)?;
    report["timing_ms"]["encode_and_write"] = json!(ms(start));
    report["executed"] = json!(true);
    report["render_submissions"] = json!(scene.render_submissions());
    report["transfers"] = json!({
        "texture_upload":plan.texture_bytes,"view_upload":scene.view_upload_bytes(),
        "automatic_readback":0,"voxel_inspection":if study.inspect.is_some() {4} else {0},
        "pixel_export":rgba.len(),"padded_export_copy":u64::from((w*4).div_ceil(256))*256*u64::from(h),
        "png_bytes":png.len()
    });
    if plan.surface.is_some() {
        report["surface_execution"] = json!({
            "extractions":scene.surface_extractions(),"draws":scene.surface_draws(),
            "allocated_logical_bytes":scene.surface_bytes(),
        });
        report["transfers"]["surface_inspection"] =
            json!(if study.inspect_surface { 4 } else { 0 });
    }
    Ok(report)
}
