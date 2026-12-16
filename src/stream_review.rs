//! Native review of the bounded Arrow and resident linked execution path.
use super::{device::to_png, io_error, result, targets::Unit};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    time::{Duration, Instant},
};
use viz_gpu::{
    CompactionShape, LinkedChartSlot, LinkedCompactionPlan, Runtime, SelectionBox, StreamInput,
};
use viz_lang_compiler::{
    Axis, Def, DensityLine, Diagnostic, GpuKernel, HistogramChart, LinkedDistribution,
    LinkedProgram, LinkedViewOptions, Precision, VizResult, stdlib, webgpu::MAX_GPU_PAIRS,
};
use viz_runtime::input::{Frame, StreamDecoder};

const CHUNK_BYTES: usize = 64 * 1024;
const METADATA_BYTES: usize = 64 * 1024;
const BODY_BYTES: usize = 1024 * 1024;
const STAGING_BYTES: usize = 256 * 1024;
const VIEWPORT: [u32; 2] = [256, 192];
const BRUSH: [f32; 4] = [0.0, 0.0, 0.45, 1.0];
const SLICE: [f32; 2] = [0.0, 1.0];
const FOCUS_BYTES: usize = size_of::<u32>();

struct Options<'a> {
    selection: SelectionBox,
    shape: CompactionShape,
    distribution: LinkedDistribution,
    equal_tail: bool,
    inspect: bool,
    png: Option<&'a str>,
    source_grid: Option<u32>,
    grid_png: Option<&'a str>,
    source_row: Option<usize>,
    focus_row: Option<usize>,
    density: bool,
    density_cell: Option<[u32; 2]>,
    density_line: Option<DensityLine>,
    move_density_line: Option<DensityLine>,
    compare_line: Option<DensityLine>,
    brush_fraction: bool,
    fraction_bin: Option<u32>,
    fraction_counts: bool,
    fraction_png: Option<&'a str>,
    brush_cell: Option<[u32; 2]>,
    brush: Option<[f32; 4]>,
    slice: Option<[f32; 2]>,
}

impl<'a> Options<'a> {
    fn parse(mut args: &[&'a str]) -> VizResult<Self> {
        let mut box_given = false;
        let mut options = Self {
            selection: SelectionBox {
                min: [f32::MIN; 3],
                max: [f32::MAX; 3],
            },
            shape: CompactionShape::Box,
            distribution: LinkedDistribution::Histogram,
            equal_tail: false,
            inspect: false,
            png: None,
            source_grid: None,
            grid_png: None,
            source_row: None,
            focus_row: None,
            density: false,
            density_cell: None,
            density_line: None,
            move_density_line: None,
            compare_line: None,
            brush_fraction: false,
            fraction_bin: None,
            fraction_counts: false,
            fraction_png: None,
            brush_cell: None,
            brush: None,
            slice: None,
        };
        while !args.is_empty() {
            match args {
                ["--ellipse", rest @ ..] if options.shape == CompactionShape::Box => {
                    options.shape = CompactionShape::Ellipse;
                    args = rest;
                }
                ["--cumulative", rest @ ..]
                    if options.distribution == LinkedDistribution::Histogram =>
                {
                    options.distribution = LinkedDistribution::Cumulative;
                    args = rest;
                }
                ["--inspect", rest @ ..] if !options.inspect => {
                    options.inspect = true;
                    args = rest;
                }
                ["--equal-tail", rest @ ..] if !options.equal_tail => {
                    options.equal_tail = true;
                    args = rest;
                }
                ["--png", path, rest @ ..] if options.png.is_none() && !path.starts_with('-') => {
                    options.png = Some(path);
                    args = rest;
                }
                ["--source-grid", columns, rest @ ..] if options.source_grid.is_none() => {
                    options.source_grid = Some(
                        columns
                            .parse::<u32>()
                            .ok()
                            .filter(|n| *n != 0)
                            .ok_or_else(|| {
                                usage("--source-grid requires a positive integer column count")
                            })?,
                    );
                    args = rest;
                }
                ["--grid-png", path, rest @ ..]
                    if options.grid_png.is_none() && !path.starts_with('-') =>
                {
                    options.grid_png = Some(path);
                    args = rest;
                }
                ["--source-row", ordinal, rest @ ..] if options.source_row.is_none() => {
                    options.source_row = Some(ordinal.parse::<usize>().map_err(|_| {
                        usage("--source-row requires a zero-based integer ordinal")
                    })?);
                    args = rest;
                }
                ["--focus-row", ordinal, rest @ ..] if options.focus_row.is_none() => {
                    options.focus_row =
                        Some(ordinal.parse::<usize>().map_err(|_| {
                            usage("--focus-row requires a zero-based integer ordinal")
                        })?);
                    args = rest;
                }
                ["--brush-fraction", rest @ ..] if !options.brush_fraction => {
                    options.brush_fraction = true;
                    args = rest;
                }
                ["--fraction-counts", rest @ ..] if !options.fraction_counts => {
                    options.fraction_counts = true;
                    args = rest;
                }
                ["--fraction-png", path, rest @ ..]
                    if options.fraction_png.is_none() && !path.starts_with('-') =>
                {
                    options.fraction_png = Some(path);
                    args = rest;
                }
                ["--fraction-bin", bin, rest @ ..] if options.fraction_bin.is_none() => {
                    options.fraction_bin =
                        Some(bin.parse::<u32>().map_err(|_| {
                            usage("--fraction-bin requires a zero-based integer bin")
                        })?);
                    args = rest;
                }
                ["--density", rest @ ..] if !options.density => {
                    options.density = true;
                    args = rest;
                }
                ["--density-cell", column, row, rest @ ..] if options.density_cell.is_none() => {
                    options.density_cell = Some(cell_coordinates(column, row, "--density-cell")?);
                    args = rest;
                }
                ["--density-line", direction, index, rest @ ..]
                    if options.density_line.is_none() =>
                {
                    options.density_line = Some(density_line(direction, index, "--density-line")?);
                    args = rest;
                }
                ["--compare-line", direction, index, rest @ ..]
                    if options.compare_line.is_none() =>
                {
                    options.compare_line = Some(density_line(direction, index, "--compare-line")?);
                    args = rest;
                }
                ["--move-density-line", direction, index, rest @ ..]
                    if options.move_density_line.is_none() =>
                {
                    options.move_density_line =
                        Some(density_line(direction, index, "--move-density-line")?);
                    args = rest;
                }
                ["--brush-cell", column, row, rest @ ..] if options.brush_cell.is_none() => {
                    options.brush_cell = Some(cell_coordinates(column, row, "--brush-cell")?);
                    args = rest;
                }
                ["--brush", left, bottom, right, top, rest @ ..] if options.brush.is_none() => {
                    let brush = normalized_edges([left, bottom, right, top], "--brush")?;
                    if brush[0] > brush[2] || brush[1] > brush[3] {
                        return Err(usage(
                            "--brush minima must not exceed the corresponding maxima",
                        ));
                    }
                    options.brush = Some(brush);
                    args = rest;
                }
                ["--slice", low, high, rest @ ..] if options.slice.is_none() => {
                    let slice = normalized_edges([low, high], "--slice")?;
                    if slice[0] > slice[1] {
                        return Err(usage("--slice minimum must not exceed its maximum"));
                    }
                    options.slice = Some(slice);
                    args = rest;
                }
                ["--box", x0, y0, z0, x1, y1, z1, rest @ ..] if !box_given => {
                    let mut edges = [0_f32; 6];
                    for (target, raw) in edges.iter_mut().zip([x0, y0, z0, x1, y1, z1]) {
                        *target = raw
                            .parse::<f32>()
                            .ok()
                            .filter(|v| v.is_finite())
                            .ok_or_else(|| usage("box coordinates must be finite f32 values"))?;
                    }
                    if (0..3).any(|axis| edges[axis] > edges[axis + 3]) {
                        return Err(usage("box minima must not exceed the corresponding maxima"));
                    }
                    options.selection = SelectionBox {
                        min: [edges[0], edges[1], edges[2]],
                        max: [edges[3], edges[4], edges[5]],
                    };
                    box_given = true;
                    args = rest;
                }
                _ => {
                    return Err(usage(
                        "expected unique --box, --ellipse, --cumulative, --equal-tail, --inspect, --png, --source-grid, --grid-png, --source-row, --focus-row, --density, --density-cell, --density-line, --compare-line, --move-density-line, --brush, --brush-cell, --slice, --brush-fraction, --fraction-bin, --fraction-counts or --fraction-png options",
                    ));
                }
            }
        }
        if options.shape == CompactionShape::Ellipse && !box_given {
            return Err(usage("--ellipse requires finite --box bounds"));
        }
        if options.source_grid.is_none()
            && (options.grid_png.is_some() || options.source_row.is_some())
        {
            return Err(usage("--grid-png and --source-row require --source-grid"));
        }
        if options.source_grid.is_none() && options.focus_row.is_some() {
            return Err(usage("--focus-row requires --source-grid"));
        }
        if options.brush_cell.is_some() {
            if options.brush.is_some() {
                return Err(usage("--brush-cell and --brush are mutually exclusive"));
            }
            options.density = true;
        }
        if options.density_line.is_some() {
            options.density = true;
            options.brush_fraction = true;
        }
        if options.compare_line.is_some() {
            if !options.brush_fraction {
                return Err(usage(
                    "--compare-line requires --density-line or --brush-fraction",
                ));
            }
            options.density = true;
        }
        if let Some(next) = options.move_density_line {
            let first = options
                .density_line
                .ok_or_else(|| usage("--move-density-line requires --density-line"))?;
            if first == next {
                return Err(usage("--move-density-line must change the row or column"));
            }
        }
        if options.density_cell.is_some() && !options.density {
            return Err(usage("--density-cell requires --density"));
        }
        if options.fraction_counts && options.fraction_bin.is_none() {
            return Err(usage("--fraction-counts requires --fraction-bin"));
        }
        if options.fraction_png.is_some() && !options.brush_fraction {
            return Err(usage(
                "--fraction-png requires --brush-fraction or --density-line",
            ));
        }
        if options.fraction_bin.is_some() && !options.brush_fraction {
            return Err(usage(
                "--fraction-bin requires --brush-fraction or --density-line",
            ));
        }
        Ok(options)
    }
}

fn density_line(direction: &str, raw: &str, flag: &str) -> VizResult<DensityLine> {
    let index = raw
        .parse::<u32>()
        .ok()
        .filter(|n| *n < DensityLine::SIDE)
        .ok_or_else(|| usage(format!("{flag} requires an index in 0..=31")))?;
    match direction {
        "row" => Ok(DensityLine::Row(index)),
        "column" => Ok(DensityLine::Column(index)),
        _ => Err(usage(format!("{flag} requires row or column"))),
    }
}

fn line_description(line: DensityLine, axes: [Axis; 2]) -> VizResult<Value> {
    let [varying, fixed] = match line {
        DensityLine::Row(_) => axes,
        DensityLine::Column(_) => [axes[1], axes[0]],
    };
    let interval = line.interval()?;
    Ok(json!({
        "selector":line,"fixed_axis":fixed,"varying_axis":varying,
        "fixed_normalized_interval":interval,"upper_inclusive":interval[1] == 1.0
    }))
}

fn cell_coordinates(column: &str, row: &str, flag: &str) -> VizResult<[u32; 2]> {
    let coordinate = |raw: &str| {
        raw.parse::<u32>()
            .ok()
            .filter(|n| *n < DensityLine::SIDE)
            .ok_or_else(|| usage(format!("{flag} requires COLUMN and ROW in 0..=31")))
    };
    Ok([coordinate(column)?, coordinate(row)?])
}

fn normalized_edges<const N: usize>(values: [&str; N], flag: &str) -> VizResult<[f32; N]> {
    let mut edges = [0.0; N];
    for (edge, raw) in edges.iter_mut().zip(values) {
        *edge = raw
            .parse::<f32>()
            .ok()
            .filter(|value| (0.0..=1.0).contains(value))
            .ok_or_else(|| {
                usage(format!(
                    "{flag} coordinates must be finite normalized values in 0..=1"
                ))
            })?;
    }
    Ok(edges)
}

fn usage(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_USAGE", message)
}

fn arrow(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_ARROW", message)
}

fn millis(elapsed: Duration) -> f64 {
    elapsed.as_secs_f64() * 1000.0
}

fn queue_complete<T>(
    rt: &Runtime,
    operation: impl FnOnce() -> VizResult<T>,
) -> VizResult<(T, f64)> {
    let started = Instant::now();
    let value = operation()?;
    rt.wait()?;
    Ok((value, millis(started.elapsed())))
}

#[derive(Default)]
struct Ingest {
    ipc_bytes: usize,
    ipc_consumed_bytes: usize,
    ipc_sha256: String,
    batches: usize,
    source_rows: usize,
    retained_rows: usize,
    uploaded_bytes: usize,
    first_upload_bytes: usize,
    first_upload_intake_bytes: usize,
    first_upload_consumed_bytes: usize,
    max_packed_batch_bytes: usize,
    uploads: usize,
    input_description: Value,
    decode: Duration,
    hash: Duration,
    pack: Duration,
    first_upload: Duration,
    other_uploads: Duration,
}

impl Ingest {
    fn upload(
        &mut self,
        runtime: &Runtime,
        stream: &mut StreamInput,
        staging: &mut Vec<u32>,
    ) -> VizResult<()> {
        if staging.is_empty() {
            return Ok(());
        }
        let started = Instant::now();
        runtime.write_stream_input(stream, staging)?;
        runtime.flush_stream_input()?;
        let bytes = staging.len() * 4;
        if self.uploads == 0 {
            self.first_upload = started.elapsed();
            self.first_upload_bytes = bytes;
            self.first_upload_intake_bytes = self.ipc_bytes;
            self.first_upload_consumed_bytes = self.ipc_consumed_bytes;
        } else {
            self.other_uploads += started.elapsed();
        }
        self.uploads += 1;
        self.uploaded_bytes += bytes;
        staging.clear();
        Ok(())
    }
}

fn ingest(
    runtime: &Runtime,
    stream: &mut StreamInput,
    mut input: impl Read,
    def: &Def,
    kernel: &GpuKernel,
    rows: usize,
) -> VizResult<Ingest> {
    let mut accounting = Ingest::default();
    let mut chunk = vec![0; CHUNK_BYTES];
    let mut digest = Sha256::new();
    let mut decoder = StreamDecoder::new(METADATA_BYTES, BODY_BYTES);
    let upload_words = (STAGING_BYTES / 4 / kernel.columns) * kernel.columns;
    if upload_words == 0 {
        return Err(arrow("packed row exceeds upload staging capacity"));
    }
    let mut staging = Vec::with_capacity(upload_words);
    loop {
        let size = input.read(&mut chunk).map_err(io_error)?;
        if size == 0 {
            break;
        }
        accounting.ipc_bytes += size;
        let started = Instant::now();
        digest.update(&chunk[..size]);
        accounting.hash += started.elapsed();
        let mut bytes = &chunk[..size];
        while !bytes.is_empty() {
            let started = Instant::now();
            let (used, batch) = decoder.push(bytes).map_err(arrow)?;
            accounting.decode += started.elapsed();
            bytes = &bytes[used..];
            accounting.ipc_consumed_bytes += used;
            let Some(batch) = batch else { continue };
            let started = Instant::now();
            let frame = Frame::arrow_batch(def, batch).map_err(|mut err| {
                let input_error = err.details.take();
                err.details(json!({"record_batch":accounting.batches + 1,
                    "source_row_offset":accounting.source_rows,"batch_error":input_error}))
            })?;
            accounting.batches += 1;
            accounting.source_rows += frame.count;
            if accounting.batches == 1 {
                accounting.input_description = frame.metadata.clone();
            }
            accounting.retained_rows += frame.table.retained.len();
            if accounting.retained_rows > rows {
                return Err(arrow(format!(
                    "stream exceeds declared {rows} retained rows"
                )));
            }
            if frame.table.retained.is_empty() {
                accounting.pack += started.elapsed();
                continue;
            }
            let packed = frame.pack(def, kernel).map_err(|message| {
                arrow(message).details(json!({"record_batch":accounting.batches,
                    "source_row_offset":accounting.source_rows-frame.count,
                    "source_rows":frame.count,"target_precision":kernel.precision}))
            })?;
            accounting.max_packed_batch_bytes = accounting
                .max_packed_batch_bytes
                .max(packed.words.len() * 4);
            accounting.pack += started.elapsed();
            let mut words = packed.words.as_slice();
            while !words.is_empty() {
                let count = (upload_words - staging.len()).min(words.len());
                staging.extend_from_slice(&words[..count]);
                words = &words[count..];
                if staging.len() == upload_words || accounting.uploads == 0 {
                    accounting.upload(runtime, stream, &mut staging)?;
                }
            }
        }
    }
    decoder.finish().map_err(arrow)?;
    if accounting.retained_rows != rows {
        return Err(arrow(format!(
            "stream supplied {} retained rows, expected {rows}",
            accounting.retained_rows,
        )));
    }
    accounting.upload(runtime, stream, &mut staging)?;
    accounting.ipc_sha256 = format!("{:x}", digest.finalize());
    Ok(accounting)
}

fn graph_resources(p: &LinkedCompactionPlan) -> Value {
    let c = p.compaction;
    let mut resources = json!({
        "projected_xyzw":c.input_bytes,
        "compacted_xyzw_capacity":c.output_capacity_bytes,
        "block_counts_and_offsets":c.block_offset_bytes,
        "selected_count":c.count_bytes, "projection_guard":c.guard_bytes,
        "indirect_bounds_arguments":c.indirect_dispatch_bytes, "bounds":c.bounds_bytes,
        "selection_settings":c.selection_upload_bytes, "linked_domain":p.domain_bytes,
        "linked_indirect_arguments":p.indirect_arguments_bytes, "view_settings":p.view_settings_bytes,
        "histogram":p.histogram_bytes, "cumulative":p.cumulative_bytes, "equal_tail":p.equal_tail_bytes, "color_texture":p.color_bytes
    });
    if let Some(grid) = &p.source_grid {
        resources["source_index"] = json!(c.source_index_bytes);
        resources["source_grid_settings"] = json!(grid.settings_bytes);
        resources["source_grid_color_texture"] = json!(grid.color_bytes);
    }
    if p.density_bytes > 0 {
        resources["projection_density"] = json!(p.density_bytes);
    }
    for (key, chart) in [
        ("histogram_chart", p.histogram_chart),
        ("comparison_chart", p.secondary_chart),
    ] {
        let Some(chart) = chart else { continue };
        if chart.selector_bytes > 0 {
            resources[format!("{key}_selector")] = json!(chart.selector_bytes);
        }
        resources[format!("{key}_packed_rows")] = json!(chart.packed_bytes);
        resources[format!("{key}_projected_marks")] = json!(chart.marks_bytes);
        resources[format!("{key}_domain")] = json!(chart.domain_bytes);
        resources[format!("{key}_settings")] = json!(chart.settings_bytes);
        resources[format!("{key}_color_texture")] = json!(chart.color_bytes);
    }
    resources
}

fn passes(options: &Options<'_>, plan: &LinkedCompactionPlan) -> Vec<Value> {
    let mut stages = vec![
        json!({"pass":"read, decode and type-check Arrow record batch","placement":"host","lifetime":"bounded chunk and one batch"}),
        json!({"pass":"pack typed chart input","placement":"host","lifetime":"one batch"}),
        json!({"pass":"stream packed rows","placement":"host → device","lifetime":"one flushed staging chunk"}),
        json!({"pass":"project rows","placement":"device","dispatch":"direct","phase":"initial"}),
    ];
    if let Some(grid) = &plan.source_grid {
        stages.push(json!({"pass":"upload source grid settings","placement":"host → device","phase":"initial","bytes":grid.settings_bytes}));
    }
    if let Some(chart) = plan.histogram_chart {
        stages.push(json!({"pass":"initialize histogram chart draw settings","placement":"host → device","phase":"initial","bytes":chart.settings_bytes}));
        if chart.selector_bytes > 0 {
            stages.push(json!({"pass":"initialize density line selector","placement":"host → device","phase":"initial","bytes":chart.selector_bytes}));
        }
    }
    if let Some(chart) = plan.secondary_chart {
        stages.push(json!({"pass":"initialize comparison draw settings","placement":"host → device","phase":"initial","bytes":chart.settings_bytes}));
        stages.push(json!({"pass":"initialize comparison line selector","placement":"host → device","phase":"initial","bytes":chart.selector_bytes}));
    }
    for phase in ["initial and reselect", "brush"] {
        if phase == "brush" {
            stages.push(
                json!({"pass":"update normalized brush","placement":"host → device","phase":phase}),
            );
        }
        let brush = phase == "brush";
        let stages_for_phase = plan
            .stages()
            .filter(|_| !brush)
            .chain(plan.brush_stages().filter(|_| brush));
        // Each producer phase appends primary and secondary work in slot
        // order. Resolve the pass from that slot's plan, including the
        // mixed case where the first consumer reads the raw histogram.
        let mut consumers = [
            (LinkedChartSlot::Primary, plan.histogram_chart),
            (LinkedChartSlot::Secondary, plan.secondary_chart),
        ]
        .into_iter()
        .filter_map(|(slot, chart)| chart.map(|chart| (slot, chart)))
        .flat_map(|(slot, chart)| chart.stages().map(|pass| (slot, pass)))
        .peekable();
        for pass in stages_for_phase {
            let dispatch = match pass {
                "reduce compacted bounds indirectly"
                | "dispatch linked histogram indirectly"
                | "dispatch linked selected histogram indirectly" => "indirect",
                "draw linked panels" if plan.density_bytes > 0 && plan.equal_tail_bytes > 0 => {
                    "indirect orbit points, direct density cells, bars and rank markers"
                }
                "draw linked panels" if plan.density_bytes > 0 => {
                    "indirect orbit points, direct density cells and bars"
                }
                "draw linked panels" if plan.equal_tail_bytes > 0 => {
                    "indirect points, direct bars and rank markers"
                }
                "draw linked panels" => "indirect points, direct bars",
                _ => "direct",
            };
            let mut entry =
                json!({"pass":pass,"placement":"device","dispatch":dispatch,"phase":phase});
            if let Some(&(slot, expected)) = consumers.peek()
                && pass == expected
            {
                entry["slot"] = json!(slot);
                consumers.next();
            }
            stages.push(entry);
        }
        debug_assert!(consumers.next().is_none());
    }
    if options.move_density_line.is_some() {
        let chart = plan.histogram_chart.expect("density line chart");
        stages.push(json!({"pass":"move density line selector","placement":"host → device","phase":"move density line","bytes":chart.selector_bytes}));
        for pass in chart.stages() {
            stages.push(json!({"pass":pass,"slot":LinkedChartSlot::Primary,"placement":"device","phase":"move density line","dispatch":"direct"}));
        }
    }
    if options.focus_row.is_some() {
        stages.extend([
            json!({"pass":"upload source focus ordinal","placement":"host → device","phase":"source focus","bytes":FOCUS_BYTES}),
            json!({"pass":"redraw linked panels with source focus","placement":"device","phase":"source focus",
                "dispatch":if plan.density_bytes > 0 {
                    "indirect orbit points, direct density cells, bars and focus markers"
                } else {"indirect points, direct bars and focus markers"},
                "marker_vertices":LinkedProgram::SOURCE_FOCUS_VERTICES,"marker_instances":LinkedProgram::SOURCE_FOCUS_INSTANCES}),
        ]);
    }
    if options.inspect {
        stages.push(json!({"pass":"inspect count, guard, bounds and histogram","placement":"device → host","phase":"optional inspection"}));
        if plan.cumulative_bytes > 0 {
            stages.push(json!({"pass":"inspect cumulative counts","placement":"device → host","phase":"optional inspection"}));
        }
        if plan.equal_tail_bytes > 0 {
            stages.push(json!({"pass":"inspect equal-tail rank bins","placement":"device → host","phase":"optional inspection"}));
        }
    }
    if options.png.is_some() {
        stages.extend([
            json!({"pass":"read rendered RGBA","placement":"device → host","phase":"optional PNG export"}),
            json!({"pass":"encode and write PNG","placement":"host","phase":"optional PNG export"}),
        ]);
    }
    if options.source_row.is_some() {
        stages.push(json!({"pass":"inspect source ordinal inverse map","placement":"device → host","phase":"optional inspection"}));
    }
    if options.density_cell.is_some() {
        stages.push(json!({"pass":"inspect density cell guard and counts","placement":"device → host","phase":"optional inspection"}));
    }
    if options.fraction_bin.is_some() {
        stages.push(json!({"pass":"inspect histogram chart domain and one projected bin","placement":"device → host","phase":"optional inspection","counts":options.fraction_counts}));
    }
    if options.fraction_bin.is_some() && options.compare_line.is_some() {
        stages.push(json!({"pass":"inspect comparison chart domain and one projected bin","placement":"device → host","phase":"optional inspection","counts":options.fraction_counts}));
    }
    if options.fraction_png.is_some() {
        stages.extend([
            json!({"pass":"read selected fraction RGBA","placement":"device → host","phase":"optional chart PNG export"}),
            json!({"pass":"encode and write chart PNG","placement":"host","phase":"optional chart PNG export"}),
        ]);
    }
    if options.grid_png.is_some() {
        stages.extend([
            json!({"pass":"read source grid RGBA","placement":"device → host","phase":"optional grid PNG export"}),
            json!({"pass":"encode and write source grid PNG","placement":"host","phase":"optional grid PNG export"}),
        ]);
    }
    stages
}

fn same_output(first: &str, second: &str) -> bool {
    use std::path::Path;
    let first = Path::new(first);
    let second = Path::new(second);
    if first == second {
        return true;
    }
    let canonical_parent = |path: &Path| {
        let parent = path.parent()?;
        let parent = if parent.as_os_str().is_empty() {
            Path::new(".")
        } else {
            parent
        };
        std::fs::canonicalize(parent).ok()
    };
    first.file_name() == second.file_name()
        && canonical_parent(first).is_some_and(|parent| Some(parent) == canonical_parent(second))
}

fn png_export(
    path: &str,
    [width, height]: [u32; 2],
    read: impl FnOnce() -> VizResult<Vec<u8>>,
) -> VizResult<(Value, usize)> {
    let started = Instant::now();
    let rgba = read()?;
    let readback_time = millis(started.elapsed());
    let started = Instant::now();
    let png = to_png(&rgba, width, height)?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(io_error)?
        .write_all(&png)
        .map_err(io_error)?;
    let report = json!({"path":path,"device_readback_bytes":rgba.len(),"file_bytes":png.len(),
        "readback_queue_complete_ms":readback_time,"encode_and_write_ms":millis(started.elapsed())});
    Ok((report, rgba.len()))
}

pub fn run(unit: &Unit, name: &str, data: &str, rows: &str, args: &[&str]) -> VizResult<String> {
    let rows = rows
        .parse::<usize>()
        .ok()
        .filter(|n| (1..=MAX_GPU_PAIRS).contains(n))
        .ok_or_else(|| usage(format!("ROWS must be between 1 and {MAX_GPU_PAIRS}")))?;
    let options = Options::parse(args)?;
    if let Some(columns) = options.source_grid
        && !rows.is_multiple_of(columns as usize)
    {
        return Err(usage("--source-grid columns must exactly divide ROWS"));
    }
    if options.source_row.is_some_and(|ordinal| ordinal >= rows) {
        return Err(usage("--source-row ordinal must be less than ROWS"));
    }
    if options.focus_row.is_some_and(|ordinal| ordinal >= rows) {
        return Err(usage("--focus-row ordinal must be less than ROWS"));
    }
    // create_new also protects existing outputs and symlinks at write time.
    for path in [options.png, options.grid_png, options.fraction_png]
        .into_iter()
        .flatten()
    {
        if std::fs::symlink_metadata(path).is_ok() {
            return Err(usage("PNG output must be a new path"));
        }
    }
    if let (Some(primary), Some(grid)) = (options.png, options.grid_png)
        && same_output(primary, grid)
    {
        return Err(usage("--png and --grid-png require distinct output paths"));
    }
    if let Some(chart) = options.fraction_png
        && [options.png, options.grid_png]
            .into_iter()
            .flatten()
            .any(|path| same_output(path, chart))
    {
        return Err(usage("--fraction-png requires a distinct output path"));
    }
    let (kernel, receipt) = unit.kernel(name)?;
    let def = &unit.program[name];
    let plan = kernel.plan_linked_rows(def, rows)?;
    if !plan.resident
        || kernel.precision != Precision::F32
        || kernel.marks != 1
        || !kernel.obligations.is_empty()
    {
        return Err(Diagnostic::new(
            "E_GPU_PLAN",
            "stream review requires one checked resident f32 linked projection",
        )
        .at(name));
    }
    let axes = plan.links.as_ref().expect("checked linked plan").projection;
    LinkedProgram::validate_compaction_shape(
        options.selection.min,
        options.selection.max,
        options.shape,
        axes,
    )?;
    if options.equal_tail
        && plan
            .linked_program
            .as_ref()
            .and_then(LinkedProgram::equal_tail_recipe)
            .is_none()
    {
        return Err(Diagnostic::new(
            "E_LINK",
            "equal-tail bins require the canonical checked linked_bin definition",
        )
        .at(name));
    }
    let recipe = if options.density {
        Some(plan.linked_program.as_ref().and_then(|program| program.density_recipe(true))
            .ok_or_else(|| Diagnostic::new(
                "E_LINK",
                "projection density requires canonical checked linked_bin and linked_selected definitions",
            ).at(name))?)
    } else {
        None
    };
    let fraction = if options.brush_fraction {
        let bins = if options.density_line.is_some() {
            DensityLine::SIDE
        } else {
            plan.links.as_ref().expect("checked linked plan").bins
        };
        // A single explicit bin request is applied to both consumers. Its
        // coordinate means bin centre in each port's own normalized range.
        let bins = if options.compare_line.is_some() {
            bins.min(DensityLine::SIDE)
        } else {
            bins
        };
        if options.fraction_bin.is_some_and(|bin| bin >= bins) {
            return Err(usage(format!(
                "--fraction-bin must be between 0 and {}",
                bins - 1
            )));
        }
        let chart = "brush_fraction";
        let program = stdlib::linked("charts", chart)?;
        Some(if options.density_line.is_some() {
            HistogramChart::compile_density_line(&plan, true, &program, chart)?
        } else {
            HistogramChart::compile(&plan, true, &program, chart)?
        })
    } else {
        None
    };
    // A histogram and a line can share the checked chart and producer, but
    // each input port has its own binding, bounds and packing pipeline.
    let mixed = if options.compare_line.is_some() && options.density_line.is_none() {
        let program = stdlib::linked("charts", "brush_fraction")?;
        Some(HistogramChart::compile_density_line(
            &plan,
            true,
            &program,
            "brush_fraction",
        )?)
    } else {
        None
    };
    let comparison = options.compare_line.map(|_| {
        mixed
            .as_ref()
            .or(fraction.as_ref())
            .expect("checked comparison chart")
    });
    let brush = if let Some([column, row]) = options.brush_cell {
        recipe
            .as_ref()
            .and_then(|recipe| recipe.cell_brush(column, row))
            .ok_or_else(|| usage("--brush-cell is outside the checked density grid"))?
    } else {
        options.brush.unwrap_or(BRUSH)
    };
    let slice = options.slice.unwrap_or(SLICE);
    let input: Box<dyn Read> = if data == "-" {
        Box::new(io::stdin().lock())
    } else {
        Box::new(File::open(data).map_err(io_error)?)
    };
    let started = Instant::now();
    let mut rt = pollster::block_on(Runtime::new()).map_err(|err| {
        err.hint("stream review requires a native GPU backend with indirect execution")
    })?;
    let device_setup = millis(started.elapsed());
    let started = Instant::now();
    let mut stream = rt.allocate_stream_input(rows, kernel.columns)?;
    let allocate_input = millis(started.elapsed());
    let started = Instant::now();
    let read = ingest(&rt, &mut stream, input, def, &kernel, rows)?;
    let ingest_total = millis(started.elapsed());

    let started = Instant::now();
    let projection = rt.dispatch_stream_linked_projection(&kernel, &plan, stream)?;
    rt.wait()?;
    let project = millis(started.elapsed());
    let started = Instant::now();
    let view_options = LinkedViewOptions {
        distribution: options.distribution,
        equal_tail: options.equal_tail,
    };
    let mut graph = match (options.density, options.source_grid) {
        (true, columns) => rt.prepare_linked_compaction_with_density(
            &projection,
            VIEWPORT,
            [0.7, 0.5],
            view_options,
            columns,
        )?,
        (false, Some(columns)) => rt.prepare_linked_compaction_with_source_grid(
            &projection,
            VIEWPORT,
            [0.7, 0.5],
            view_options,
            columns,
        )?,
        (false, None) => rt.prepare_linked_compaction_with_options(
            &projection,
            VIEWPORT,
            [0.7, 0.5],
            view_options,
        )?,
    };
    let prepare = millis(started.elapsed());
    let fraction_attach = fraction
        .as_ref()
        .map(|chart| {
            let started = Instant::now();
            if let Some(line) = options.density_line {
                rt.attach_compacted_density_line_chart(&mut graph, chart, line, VIEWPORT)?;
            } else {
                rt.attach_compacted_histogram_chart(&mut graph, chart, VIEWPORT)?;
            }
            Ok::<f64, Diagnostic>(millis(started.elapsed()))
        })
        .transpose()?;
    let comparison_attach = if let (Some(line), Some(chart)) = (options.compare_line, comparison) {
        let started = Instant::now();
        rt.attach_compacted_density_line_chart_at(
            &mut graph,
            LinkedChartSlot::Secondary,
            chart,
            line,
            VIEWPORT,
        )?;
        Some(millis(started.elapsed()))
    } else {
        None
    };
    let graph_plan = graph.plan();
    let (_, select) = queue_complete(&rt, || {
        rt.select_linked_predicate(&mut graph, options.selection, options.shape)
    })?;
    let (_, reselect) = queue_complete(&rt, || {
        rt.select_linked_predicate(&mut graph, options.selection, options.shape)
    })?;
    let surface = graph.surface().expect("selection completed");
    let (_, brush_time) = queue_complete(&rt, || rt.set_linked_selection(surface, brush, slice))?;
    let line_time = options
        .move_density_line
        .map(|line| {
            queue_complete(&rt, || rt.set_density_line_chart(surface, line)).map(|(_, ms)| ms)
        })
        .transpose()?;
    let focus_time = options
        .focus_row
        .map(|ordinal| queue_complete(&rt, || rt.set_linked_source_focus(surface, Some(ordinal))))
        .transpose()?
        .map(|(_, elapsed)| elapsed);

    let mut inspected = Value::Null;
    let mut inspection_bytes = 0;
    let mut inspection_time = None;
    let mut guard_status = "uninspected";
    if options.inspect {
        let started = Instant::now();
        let counts = rt.inspect_linked_compaction(&graph)?;
        let bounds = rt.inspect_linked_compaction_bounds(&graph)?;
        let histogram = rt.linked_histogram(surface)?;
        let cumulative = (options.distribution == LinkedDistribution::Cumulative)
            .then(|| rt.linked_cumulative(surface))
            .transpose()?;
        let equal_tail = options
            .equal_tail
            .then(|| rt.inspect_linked_equal_tail(surface))
            .transpose()?;
        inspection_time = Some(millis(started.elapsed()));
        let count_bytes = graph_plan.compaction.count_bytes + graph_plan.compaction.guard_bytes;
        let bounds_bytes = graph_plan.compaction.count_bytes
            + if bounds.is_some() {
                graph_plan.compaction.bounds_bytes
            } else {
                0
            };
        let histogram_bytes = histogram.len() as u64 * 4;
        let cumulative_bytes = cumulative
            .as_ref()
            .map_or(0, |words| words.len() as u64 * 4);
        let equal_tail_bytes = if equal_tail.is_some() {
            graph_plan.equal_tail_bytes
        } else {
            0
        };
        inspection_bytes =
            count_bytes + bounds_bytes + histogram_bytes + cumulative_bytes + equal_tail_bytes;
        guard_status = if counts.projection_errors == 0 {
            "passed"
        } else {
            "failed"
        };
        inspected = json!({
            "compacted_rows":counts.rows, "projection_errors":counts.projection_errors,
            "projection_guard":guard_status,
            "linked_data_available":counts.projection_errors==0,
            "bounds":bounds.map(|b|json!({"min":b.min,"max":b.max})),
            "histogram":{"total":histogram[0],"selected":histogram[1],
                "all_bins":&histogram[4..4+(histogram.len()-4)/2],
                "brushed_bins":&histogram[4+(histogram.len()-4)/2..]},
            "cumulative":cumulative.as_ref().map(|words| {
                let split = 4+(words.len()-4)/2;
                json!({"denominator":words[2],"all_through_bin":&words[4..split],"brushed_through_bin":&words[split..]})
            }),
            "equal_tail":equal_tail,
            "readback_bytes":{"count_and_guard":count_bytes,"bounds_with_count":bounds_bytes,
                "histogram":histogram_bytes,"cumulative":cumulative_bytes,"equal_tail":equal_tail_bytes}
        });
    }

    let mut source_row = Value::Null;
    if let Some(ordinal) = options.source_row {
        let started = Instant::now();
        let slot = rt.inspect_linked_source_row(&graph, ordinal)?;
        inspection_bytes += 4;
        source_row = json!({"ordinal":ordinal,"retained_slot":slot,"readback_bytes":4,
            "readback_queue_complete_ms":millis(started.elapsed())});
    }

    let mut density_cell = Value::Null;
    if let Some(cell) = options.density_cell {
        let started = Instant::now();
        let observed = rt.inspect_linked_density_cell(surface, cell, None)?;
        inspection_bytes += observed.bytes;
        density_cell = json!({
            "column":observed.column, "row":observed.row,
            "total":observed.all, "selected":observed.selected,
            "normalized_min":observed.normalized_min,"normalized_max":observed.normalized_max,
            "revision":observed.revision,"readback_bytes":observed.bytes,
            "readback_queue_complete_ms":millis(started.elapsed()),
        });
    }

    let mut inspect_fraction = |slot| {
        options
            .fraction_bin
            .map(|bin| {
                let started = Instant::now();
                let revision = surface
                    .histogram_chart_activity_at(slot)
                    .and_then(|activity| activity.revision)
                    .expect("attached chart drawn with final brush");
                let observed = if options.fraction_counts {
                    rt.inspect_histogram_chart_counts_at(surface, slot, Some(revision), bin)?
                } else {
                    rt.inspect_histogram_chart_at(surface, slot, Some(revision), Some(bin))?
                };
                inspection_bytes += observed.readback_bytes;
                let mut reading = json!({
                    "bin":bin,"revision":observed.revision,"guard_code":observed.guard,
                    "plotted":observed.plotted,"mark":observed.marks.first(),
                    "readback_bytes":observed.readback_bytes,
                    "readback_queue_complete_ms":millis(started.elapsed()),
                });
                if let Some([total, selected]) = observed.counts {
                    reading["total"] = json!(total);
                    reading["selected"] = json!(selected);
                }
                Ok::<_, Diagnostic>(reading)
            })
            .transpose()
    };

    let fraction_inspection = inspect_fraction(LinkedChartSlot::Primary)?;
    let comparison_inspection = if options.compare_line.is_some() {
        inspect_fraction(LinkedChartSlot::Secondary)?
    } else {
        None
    };

    let mut exported = Value::Null;
    let mut export_bytes = 0;
    if let Some(path) = options.png {
        let (report, bytes) = png_export(path, VIEWPORT, || rt.read_linked_rgba(surface))?;
        exported = report;
        export_bytes += bytes;
    }
    let mut fraction_export = Value::Null;
    if let Some(path) = options.fraction_png {
        let (report, bytes) = png_export(path, VIEWPORT, || rt.read_histogram_chart_rgba(surface))?;
        fraction_export = report;
        export_bytes += bytes;
    }
    let mut grid_export = Value::Null;
    if let Some(path) = options.grid_png {
        let grid = graph_plan
            .source_grid
            .as_ref()
            .expect("requested source grid");
        let (mut report, bytes) =
            png_export(path, grid.size, || rt.read_linked_source_grid_rgba(&graph))?;
        let row_bytes = u64::from(grid.size[0]) * 4;
        let staging_row_bytes = row_bytes.div_ceil(256) * 256;
        report["staging_bytes_per_row"] = json!(staging_row_bytes);
        report["staging_bytes"] = json!(staging_row_bytes * u64::from(grid.size[1]));
        grid_export = report;
        export_bytes += bytes;
    }
    let limits = rt.device.limits();
    let projection_peak = read.uploaded_bytes as u64 + projection.resident().byte_len;
    let staging_bytes = (STAGING_BYTES / 4 / kernel.columns) * kernel.columns * 4;
    let mut report = json!({
        "chart":name, "kernel":kernel.id, "receipt":receipt, "placement":"host ingestion and native wgpu",
        "fallback":{"used":false,"policy":"reject if native resident GPU execution is unavailable"},
        "workload":{"rows":rows,"raw_rows":read.source_rows,"dropped_rows":read.source_rows-rows,
            "record_batches":read.batches,"ipc_sha256":read.ipc_sha256,"first_batch_descriptor":read.input_description,
            "precision":plan.precision,"input_precision_policy":"f64 values narrow to normal finite f32 or zero",
            "viewport":VIEWPORT,"linked_marks":graph_plan.linked_marks,"box":{"min":options.selection.min,"max":options.selection.max},
            "selection":{"shape":options.shape,"projection_axes":graph_plan.projection_axes,
                "precision":if options.shape==CompactionShape::Ellipse {
                    json!({"coordinate":"finite f32 then truncate to multiples of 1/1024 projected units",
                        "bound_limit":LinkedProgram::ELLIPSE_AXIS_LIMIT,
                        "normalized_radius_ticks":LinkedProgram::ELLIPSE_RADIUS,
                        "definition":LinkedProgram::ELLIPSE_DEFINITION,
                        "definition_id":graph_plan.ellipse_definition_id})
                } else {json!("closed IEEE-754 f32 box")}},
            "brush":brush, "distribution":graph_plan.distribution,"equal_tail":surface.equal_tail_recipe(),
            "linked_histogram":graph.histogram_recipe()},
        "device":{"name":rt.adapter.name,"backend":format!("{:?}",rt.adapter.backend),
            "type":format!("{:?}",rt.adapter.device_type),"driver":rt.adapter.driver,"driver_info":rt.adapter.driver_info,
            "limits":{"max_buffer_size":limits.max_buffer_size,"max_storage_buffer_binding_size":limits.max_storage_buffer_binding_size,
                "max_storage_buffers_per_shader_stage":limits.max_storage_buffers_per_shader_stage,
                "max_compute_workgroups_per_dimension":limits.max_compute_workgroups_per_dimension,
                "max_compute_invocations_per_workgroup":limits.max_compute_invocations_per_workgroup,
                "max_compute_workgroup_size_x":limits.max_compute_workgroup_size_x,
                "max_compute_workgroup_storage_size":limits.max_compute_workgroup_storage_size,
                "max_texture_dimension_2d":limits.max_texture_dimension_2d,"indirect_execution":true}},
        "passes":passes(&options,&graph_plan),
        "memory":{"scope":"logical device payloads, excluding driver allocations and opt-in readback staging",
            "peak_resident_bytes":projection_peak.max(graph_plan.peak_resident_bytes),
            "input_and_projection_bytes":projection_peak,"resident_graph_bytes":graph_plan.peak_resident_bytes,
            "resident_graph_resources":graph_resources(&graph_plan),
            "bounded_ingestion":{"chunk_bytes":CHUNK_BYTES,"ipc_metadata_per_message_bytes":METADATA_BYTES,
                "ipc_body_per_message_bytes":BODY_BYTES,"max_packed_batch_payload_bytes":read.max_packed_batch_bytes,
                "max_upload_staging_payload_bytes":staging_bytes,"upload_queue_flushes":read.uploads}},
        "transfers":{"ipc_input_bytes":read.ipc_bytes,"initial":{"packed_input_bytes":read.uploaded_bytes,
            "first_upload_bytes":read.first_upload_bytes,
            "first_upload_ipc_intake_bytes":read.first_upload_intake_bytes,
            "first_upload_ipc_consumed_bytes":read.first_upload_consumed_bytes,
            "subsequent_upload_bytes":read.uploaded_bytes-read.first_upload_bytes,
            "view_settings_bytes":graph_plan.view_settings_bytes,"selection_settings_bytes":graph_plan.compaction.selection_upload_bytes},
            "reuse":{"packed_input_bytes":0,"projected_coordinate_upload_bytes":0,
                "selection_settings_bytes":graph_plan.compaction.selection_upload_bytes,"brush_settings_bytes":24},
            "automatic_readback_bytes":graph_plan.automatic_readback_bytes,
            "explicit_inspection_bytes":inspection_bytes,"explicit_export_bytes":export_bytes},
        "timings_ms":{"clock":"host monotonic with queue completion where specified",
            "adapter_and_device":device_setup,"allocate_stream_input":allocate_input,"ingestion_total":ingest_total,
            "decode":millis(read.decode),"validate_and_pack":millis(read.pack),"hash_ipc":millis(read.hash),
            "first_upload_queue_complete":millis(read.first_upload),"additional_uploads_queue_complete":millis(read.other_uploads),
            "projection_queue_complete":project,"prepare_graph":prepare,"first_selection_and_draw_queue_complete":select,
            "reselect_and_draw_queue_complete":reselect,"brush_and_draw_queue_complete":brush_time,
            "inspection_queue_complete":inspection_time},
        "inspection":inspected, "export":exported,
        "chart_contract":{"scope":"source chart plan, before native compaction extension",
            "base_plan_logical_allocations":plan.allocations,"base_plan_readback_bytes":plan.transfers.readback},
        "projection_guard_status":guard_status
    });
    if options.brush_cell.is_some() || options.slice.is_some() {
        report["workload"]["slice"] = json!(slice);
    }
    if let Some(cell) = options.brush_cell {
        report["workload"]["brush_cell"] = json!(cell);
    }
    if let Some(grid) = &graph_plan.source_grid {
        report["workload"]["source_grid"] = json!({
            "size":grid.size,"recipe":surface.source_grid_recipe(),
            "source_index":LinkedProgram::source_index_recipe()?,
        });
        report["transfers"]["initial"]["source_grid_settings_bytes"] = json!(grid.settings_bytes);
        report["source_row_inspection"] = source_row;
        report["source_grid_export"] = grid_export;
    }
    if let Some(recipe) = surface.density_recipe() {
        let activity = surface
            .density_activity()
            .expect("requested density activity");
        let groups = (rows as u32)
            .div_ceil(recipe.workgroup_rows)
            .clamp(1, recipe.max_groups);
        report["workload"]["projection_density"] = json!({
            "recipe":recipe, "projection_axes":graph_plan.projection_axes,
            "rows_increase":"bottom_to_top", "columns_increase":"left_to_right",
            "direct_workgroups_per_dispatch":groups,
        });
        report["projection_density"] = json!({
            "revision":activity.revision,"full_dispatches":activity.full_dispatches,
            "brush_dispatches":activity.brush_dispatches,"draws":activity.draws,
            "device_clear_bytes":activity.clear_bytes,
            "resident_bytes":graph_plan.density_bytes,"settings_upload_bytes":0,
            "automatic_readback_bytes":activity.automatic_readback_bytes,
            "explicit_inspection_bytes":activity.inspection_bytes,
            "cell_inspection":density_cell,
        });
    }
    if let (Some(chart), Some(plan)) = (fraction.as_ref(), graph_plan.histogram_chart) {
        let activity = surface
            .histogram_chart_activity()
            .expect("requested histogram chart activity");
        report["workload"]["brush_fraction"] = chart.description();
        report["brush_fraction"] = json!({
            "plan":plan,"activity":activity,"bin_inspection":fraction_inspection,"export":fraction_export,
            "source": if options.density_line.is_some() { "projection density counters and producer domain" }
                else { "raw linked histogram counters and producer domain" },
        });
        report["transfers"]["initial"]["brush_fraction_settings_bytes"] =
            json!(plan.settings_bytes);
        if let Some(first) = options.density_line {
            let final_line = options.move_density_line.unwrap_or(first);
            let axes = graph_plan.projection_axes;
            report["workload"]["density_line"] = line_description(first, axes)?;
            report["brush_fraction"]["density_line"] = line_description(final_line, axes)?;
            report["transfers"]["initial"]["density_line_selector_bytes"] =
                json!(plan.selector_bytes);
            report["transfers"]["reuse"]["density_line_selector_bytes"] =
                json!(activity.selector_upload_bytes);
            if let Some(ms) = line_time {
                report["timings_ms"]["move_density_line_and_draw_queue_complete"] = json!(ms);
            }
        }
        report["transfers"]["reuse"]["brush_fraction_upload_bytes"] =
            json!(plan.update_upload_bytes);
        report["timings_ms"]["attach_brush_fraction"] = json!(fraction_attach);
    }
    if let (Some(line), Some(plan), Some(chart)) =
        (options.compare_line, graph_plan.secondary_chart, comparison)
    {
        report["workload"]["comparison_fraction"] = chart.description();
        let activity = surface
            .histogram_chart_activity_at(LinkedChartSlot::Secondary)
            .expect("comparison activity");
        let description = line_description(line, graph_plan.projection_axes)?;
        report["workload"]["comparison_line"] = description.clone();
        report["comparison_fraction"] = json!({
            "plan":plan, "activity":activity,"density_line":description,
            "bin_inspection":comparison_inspection,
            "source":"projection density counters and producer domain",
        });
        report["chart_resources"] = json!(surface.histogram_charts());
        report["transfers"]["initial"]["comparison_settings_bytes"] = json!(plan.settings_bytes);
        report["transfers"]["initial"]["comparison_selector_bytes"] = json!(plan.selector_bytes);
        report["transfers"]["reuse"]["comparison_selector_bytes"] =
            json!(activity.selector_upload_bytes);
        report["timings_ms"]["attach_comparison"] = json!(comparison_attach);
    }
    if let Some(ordinal) = options.focus_row {
        report["source_focus"] = json!({
            "ordinal":ordinal,"settings_buffer_offset":LinkedProgram::SOURCE_FOCUS_OFFSET,
            "settings_upload_bytes":FOCUS_BYTES,"new_resident_bytes":0,"readback_bytes":0,
            "draw_submissions":1,"source_grid_redraws":0,"histogram_dispatches":0,
            "marker_vertices":LinkedProgram::SOURCE_FOCUS_VERTICES,
            "marker_instances":LinkedProgram::SOURCE_FOCUS_INSTANCES,
        });
        if options.density {
            report["source_focus"]["density_dispatches"] = json!(0);
        }
        if options.brush_fraction {
            report["source_focus"]["brush_fraction_dispatches"] = json!(0);
        }
        report["transfers"]["reuse"]["source_focus_settings_bytes"] = json!(FOCUS_BYTES);
        report["timings_ms"]["source_focus_and_draw_queue_complete"] = json!(focus_time);
    }
    Ok(result(report))
}
