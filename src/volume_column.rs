//! Inspect a checked volume column plan or render it from a native resident texture.
use super::{device::to_png, io_error, json_error, volume::read_checked};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs::File, io::Write, path::Path, time::Instant};
use viz_gpu::Runtime;
use viz_lang_compiler::{
    CHECKER, Diagnostic, VizResult, VolumeColumnPlan, VolumeColumnRequest, VolumeColumnSelection,
    VolumeGrid, parse,
};
use viz_runtime::volume::{MAX_VOLUME_FILE_BYTES, THERMAL_FIELD_ID, embedded_grid, thermal_grid};

const DEFAULT_VIEWPORT: [u32; 2] = [480, 260];
const SETTINGS_BYTES: u64 = 176;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Study {
    axis: u32,
    voxel: [u32; 3],
    #[serde(default = "viewport")]
    viewport: [u32; 2],
    expected_grid: Option<String>,
    expected_identity: Option<String>,
}

fn viewport() -> [u32; 2] {
    DEFAULT_VIEWPORT
}

enum Inspection {
    Column,
    Slot(u32),
}

#[derive(Default)]
struct Options<'a> {
    inspection: Option<Inspection>,
    png: Option<&'a Path>,
}

impl<'a> Options<'a> {
    fn parse(mut args: &[&'a str]) -> VizResult<Self> {
        let mut options = Self::default();
        while !args.is_empty() {
            args = match args {
                ["--inspect", rest @ ..] if options.inspection.is_none() => {
                    if let Some((&index, remainder)) = rest.split_first()
                        && !index.starts_with("--")
                    {
                        let index = index
                            .parse::<u32>()
                            .map_err(|_| usage("--inspect requires a zero-based sample index"))?;
                        options.inspection = Some(Inspection::Slot(index));
                        remainder
                    } else {
                        options.inspection = Some(Inspection::Column);
                        rest
                    }
                }
                ["--png", path, rest @ ..]
                    if options.png.is_none() && !path.starts_with("--") && *path != "-" =>
                {
                    options.png = Some(Path::new(*path));
                    rest
                }
                _ => {
                    return Err(usage(
                        "expected unique --inspect [INDEX] or --png PATH options",
                    ));
                }
            };
        }
        Ok(options)
    }
}

fn usage(message: &str) -> Diagnostic {
    Diagnostic::new("E_USAGE", message)
}

fn elapsed(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

struct Input {
    grid: VolumeGrid,
    scene: &'static str,
    field_id: Option<&'static str>,
    bytes: usize,
    chart: &'static str,
    chart_source: String,
}

fn input(scene: &str) -> VizResult<Input> {
    let (grid, scene, field_id, bytes, chart, stock) = match scene {
        "plume" => (
            thermal_grid()?,
            "plume",
            Some(THERMAL_FIELD_ID),
            0,
            "plume_profile",
            Some(include_str!("../viz/examples/plume_profile.viz")),
        ),
        "strata" => {
            let fixture = include_bytes!("../viz/examples/volume/strata.json");
            (
                embedded_grid(fixture)?,
                "strata",
                None,
                fixture.len(),
                "shelf_profile",
                Some(include_str!("../viz/examples/shelf_profile.viz")),
            )
        }
        path => {
            let file = read_checked(path, MAX_VOLUME_FILE_BYTES)?;
            let size = file.len();
            (
                embedded_grid(&file)?,
                "local",
                None,
                size,
                "voxel_profile",
                None,
            )
        }
    };
    let chart_source =
        stock.map_or_else(|| grid.column_source().local_chart_source(), str::to_owned);
    Ok(Input {
        grid,
        scene,
        field_id,
        bytes,
        chart,
        chart_source,
    })
}

fn lookup(
    gpu: &Runtime,
    column: &mut viz_gpu::ResidentVolumeColumn,
    grid: &VolumeGrid,
    selection: &VolumeColumnSelection,
    slot: Option<u32>,
) -> VizResult<Value> {
    let observed = gpu.inspect_volume_column(column, Some(&selection.id), slot)?;
    if observed.status != 0 {
        return Err(
            Diagnostic::new("E_GPU_GUARD", "device rejected the checked volume column").details(
                json!({"status":observed.status,"readback_bytes":observed.readback_bytes}),
            ),
        );
    }
    let axis = selection.axis as usize;
    let mut voxel = selection.voxel;
    let mut samples = Vec::with_capacity(observed.words.len());
    for (offset, bits) in observed.words.into_iter().enumerate() {
        let row = observed.start_row + offset as u32;
        voxel[axis] = row;
        let expected = grid.voxel(voxel)?.to_bits();
        if expected != bits {
            return Err(Diagnostic::new(
                "E_GPU_GUARD",
                "column sample differs from the admitted grid",
            )
            .details(
                json!({"index":row,"voxel":voxel,"expected_bits":expected,"actual_bits":bits,
                    "readback_bytes":observed.readback_bytes}),
            ));
        }
        samples.push(json!({
            "index":row,"voxel":voxel,"position":grid.coordinates(voxel)?[axis],
            "value":f32::from_bits(bits),"bits":bits
        }));
    }
    Ok(json!({
        "mode": if slot.is_some() { "sample" } else { "column" },
        "identity":observed.identity,"status":observed.status,
        "input_bits_verified":true,"samples":samples,"readback_bytes":observed.readback_bytes
    }))
}

pub(super) fn run(args: &[&str], execute: bool) -> VizResult<String> {
    let [scene, spec, flags @ ..] = args else {
        return Err(usage("expected a volume scene and column request"));
    };
    if *scene == "-" && *spec == "-" {
        return Err(usage("the scene and request cannot both read stdin"));
    }
    if !execute && !flags.is_empty() {
        return Err(usage("volume-column-plan takes only a scene and request"));
    }
    let options = Options::parse(flags)?;
    let study: Study = serde_json::from_slice(&read_checked(spec, 16_384)?).map_err(json_error)?;
    let [width, height] = study.viewport;
    if width.min(height) < 128 {
        return Err(Diagnostic::new(
            "E_VOLUME_COLUMN",
            "viewport needs at least 128 pixels on both axes",
        ));
    }
    let clock = Instant::now();
    let input = input(scene)?;
    let ingest = elapsed(clock);
    let clock = Instant::now();
    let source = input.grid.column_source();
    let volume_plan = input.grid.plan(study.viewport)?;
    let plan = VolumeColumnPlan::compile(&source, &parse(&input.chart_source)?, input.chart)?;
    let request = VolumeColumnRequest {
        axis: study.axis,
        voxel: study.voxel,
        expected_grid: study.expected_grid,
        expected_identity: study.expected_identity,
    };
    let selection = plan.select(&request)?;
    let slot = match options.inspection {
        Some(Inspection::Slot(index)) if index >= selection.samples => {
            return Err(Diagnostic::new(
                "E_VOLUME_COLUMN",
                "inspection index is outside the checked column",
            ));
        }
        Some(Inspection::Slot(index)) => Some(index),
        _ => None,
    };
    if let Some(path) = options.png {
        match path.symlink_metadata() {
            Ok(_) => {
                return Err(Diagnostic::new(
                    "E_IO",
                    "volume column output already exists",
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(io_error(error)),
        }
    }
    let metadata = input.grid.metadata();
    let additional = plan.axis_bytes
        + plan.selector_bytes
        + plan.range_bytes
        + plan.marks_bytes
        + plan.values_bytes
        + plan.domain_bytes
        + SETTINGS_BYTES
        + volume_plan.color_bytes;
    let producer_bytes =
        volume_plan.texture_bytes + volume_plan.uniform_bytes + volume_plan.color_bytes;
    let padded_pixels = (u64::from(width) * 4).div_ceil(256) * 256 * u64::from(height);
    let mut report = json!({
        "format":"viz-lang:volume-column-review@1","checker":&*CHECKER,"scene":input.scene,
        "grid":input.grid.id(),"field_id":input.field_id,"sample_sha256":input.grid.sample_sha256(),
        "target":"webgpu","executed":false,"metadata":metadata,"plan":plan,"selection":selection,
        "source":input.chart_source,"units":[metadata.spatial_units,metadata.value_units],
        "request":{"axis":selection.axis,"voxel":selection.voxel,"viewport":study.viewport,
            "expected_grid":input.grid.id(),"expected_identity":selection.id},
        "memory":{"producer_texture_bytes":volume_plan.texture_bytes,
            "unused_producer_view_bytes":volume_plan.uniform_bytes+volume_plan.color_bytes,
            "producer_logical_bytes":producer_bytes,"column_logical_bytes":additional,
            "column_settings_bytes":SETTINGS_BYTES,"column_color_bytes":volume_plan.color_bytes,
            "resident_logical_bytes":producer_bytes+additional},
        "passes":[
            {"pass":"admit checked scalar grid and profile definition","placement":"host"},
            {"pass":"upload immutable R32Float texture and axis positions","placement":"host to device"},
            {"pass":VolumeColumnPlan::STAGES[0],"placement":"device"},
            {"pass":VolumeColumnPlan::STAGES[1],"placement":"device"},
        ],
        "precision":{"sample":"original f32 words","physical_positions":"f64 sample centres",
            "projection":"normalized f32","value_axis":"checked global grid range"},
        "input_bytes":input.bytes,"automatic_readback_bytes":0,
        "optional_transfer_bytes":{"inspect_sample":8,"inspect_column":4+4*u64::from(selection.samples),
            "export_rgba":volume_plan.color_bytes,"padded_export_copy":padded_pixels},
        "inspection":null,"export":null,
        "timing_ms":{"ingestion_and_hash":ingest,"check_and_plan":elapsed(clock)}
    });
    if !execute {
        return Ok(format!("{report}\n"));
    }

    let clock = Instant::now();
    let gpu = pollster::block_on(Runtime::new())?;
    report["adapter"] = json!({"name":gpu.adapter.name,"backend":format!("{:?}",gpu.adapter.backend),
        "driver":gpu.adapter.driver,"driver_info":gpu.adapter.driver_info});
    report["timing_ms"]["adapter"] = json!(elapsed(clock));
    let clock = Instant::now();
    let resident = gpu.start_volume(&input.grid, study.viewport)?;
    gpu.wait()?;
    report["timing_ms"]["producer_allocate_upload_queue_complete"] = json!(elapsed(clock));
    let clock = Instant::now();
    let mut column = gpu.start_volume_column(&resident, &plan, study.viewport)?;
    report["timing_ms"]["column_allocate_and_prepare"] = json!(elapsed(clock));
    let clock = Instant::now();
    column.select(&request)?;
    gpu.wait()?;
    report["timing_ms"]["column_sample_draw_queue_complete"] = json!(elapsed(clock));
    if options.inspection.is_some() {
        let clock = Instant::now();
        report["inspection"] = lookup(&gpu, &mut column, &input.grid, &selection, slot)?;
        report["timing_ms"]["explicit_inspection_queue_complete"] = json!(elapsed(clock));
    }
    if let Some(path) = options.png {
        let clock = Instant::now();
        let rgba = gpu.read_volume_column_rgba(&column)?;
        report["timing_ms"]["pixel_export_queue_complete"] = json!(elapsed(clock));
        let clock = Instant::now();
        let png = to_png(&rgba, width, height)?;
        File::create_new(path)
            .map_err(io_error)?
            .write_all(&png)
            .map_err(io_error)?;
        report["timing_ms"]["png_encode_and_write"] = json!(elapsed(clock));
        report["export"] = json!({"format":"png","rgba_readback_bytes":rgba.len(),
            "padded_export_copy_bytes":padded_pixels,"png_bytes":png.len()});
    }
    let activity = column.activity();
    report["executed"] = json!(true);
    report["activity"] = json!(activity);
    report["producer_draws"] = json!(resident.render_submissions());
    report["transfers"] = json!({"texture_upload_bytes":volume_plan.texture_bytes,
        "axis_upload_bytes":activity.axis_upload_bytes,"settings_upload_bytes":activity.settings_upload_bytes,
        "selector_upload_bytes":activity.selector_upload_bytes,"automatic_readback_bytes":0,
        "inspection_bytes":activity.inspection_bytes,
        "export_rgba_bytes":if options.png.is_some() {volume_plan.color_bytes} else {0},
        "export_staging_bytes":if options.png.is_some() {padded_pixels} else {0} });
    Ok(format!("{report}\n"))
}
