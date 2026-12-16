//! Native queries and wgpu execution consume the same plan used by Wasm.
use super::{io_error, plot::Input, targets::Unit};
use serde_json::{Value, json};
use std::{fs, path::Path};
use viz_lang_compiler::*;

pub fn histogram_plan(
    producer: &Unit,
    producer_name: &str,
    rows: &str,
    consumer: &Unit,
    chart: &str,
    counted: bool,
    density_line: bool,
) -> VizResult<Value> {
    let rows = rows
        .parse::<usize>()
        .ok()
        .filter(|rows| (1..=webgpu::MAX_GPU_PAIRS).contains(rows))
        .ok_or_else(|| {
            Diagnostic::new(
                "E_GPU_LIMIT",
                format!("ROWS must be between 1 and {}", webgpu::MAX_GPU_PAIRS),
            )
        })?;
    let (producer_kernel, producer_receipt) = producer.kernel(producer_name)?;
    let plan = producer_kernel.plan_linked_rows(&producer.program[producer_name], rows)?;
    let recipe = if density_line {
        HistogramChart::compile_density_line(&plan, counted, &consumer.program, chart)?
    } else {
        HistogramChart::compile(&plan, counted, &consumer.program, chart)?
    };
    let (_, consumer_receipt) = consumer.kernel(chart)?;
    let mut report = recipe.description();
    report["producer"] = json!(producer_name);
    report["producerReceipt"] = json!(producer_receipt);
    report["consumerReceipt"] = json!(consumer_receipt);
    report["executed"] = json!(false);
    Ok(report)
}

pub(crate) fn to_png(pixels: &[u8], width: u32, height: u32) -> VizResult<Vec<u8>> {
    let mut bytes = vec![];
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let err = |e: png::EncodingError| Diagnostic::new("E_PNG", e.to_string());
    let mut writer = encoder.write_header().map_err(err)?;
    writer.write_image_data(pixels).map_err(err)?;
    writer.finish().map_err(err)?;
    Ok(bytes)
}

fn decode(kernel: &GpuKernel, bytes: Vec<[u32; 4]>) -> VizResult<Vec<Value>> {
    let mut output = Vec::with_capacity(bytes.len());
    for (i, words) in bytes.into_iter().enumerate() {
        let values = match kernel.precision {
            Precision::F32 => words.map(|v| f32::from_bits(v) as f64),
            Precision::I32 => words.map(|v| v as i32 as f64),
        };
        let fields = if kernel.stage == Stage::Project { 3 } else { 1 };
        if values[3] == 0. && kernel.stage == Stage::Project {
            output.push(Value::Null);
            continue;
        }
        if values[3] != 1. || values.iter().any(|v| !v.is_finite()) {
            return Err(Diagnostic::new(
                "E_GPU_GUARD",
                "batch failed its arithmetic or contract guard",
            )
            .details(json!({"row":i/kernel.marks,"mark":i%kernel.marks}))
            .hint("Use viz plot for reference arithmetic and row diagnostics"));
        }
        let scalar = |v: f64| {
            if kernel.precision == Precision::I32 {
                json!(v as i32)
            } else {
                json!(v)
            }
        };
        if fields == 1 {
            output.push(scalar(values[0]))
        } else {
            output.push(Value::Array(
                values[..fields].iter().copied().map(scalar).collect(),
            ))
        }
    }
    Ok(output)
}

pub enum Action<'a> {
    Plan,
    Compute,
    Render(&'a str),
}
pub fn run(unit: &Unit, name: &str, path: &str, action: Action<'_>) -> VizResult<Value> {
    let def = unit
        .program
        .get(name)
        .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such chart or kernel").at(name))?;
    let raw = Input::load(path)?;
    let frame = raw.frame(def)?;
    let mut report = json!({"name":name,"id":unit.report.facts[name].id,"input":frame.metadata,
         "retained":frame.table.retained.len(),"dropped":frame.table.dropped,"checker":&*CHECKER,
         "cache":unit.cache_status(),"revision":unit.revision});
    let plan_only = matches!(action, Action::Plan);
    let reject = |mut report: Value, e: Diagnostic| -> VizResult<Value> {
        if matches!(&def.body, Body::Chart(plot) if plot.performance.is_some()) {
            return Err(Diagnostic::new("E_PERFORMANCE", e.to_string()).at(name));
        }
        if !plan_only
            || !matches!(def.body, Body::Chart(_))
            || !matches!(
                e.code.as_str(),
                "E_GPU_PRECISION" | "E_GPU_SUBSET" | "E_GPU_INPUT" | "E_GPU_LIMIT"
            )
        {
            return Err(e.at(name));
        }
        let table = raw.frame(def)?.reference(def)?;
        let (bound, sampling) =
            viz_runtime::bind_table_with_sampling(&unit.program, name, &table, raw.categories())?;
        bound.layout(960., 560.)?;
        report["target"] = json!("reference");
        report["reason"] = json!(e);
        let mut passes = vec!["reference"];
        if let Some(sampling) = sampling {
            passes.push("sampling");
            report["sampling"] = json!(sampling);
        }
        if bound.uncertainty.is_some() {
            passes.push("uncertainty");
        }
        if !bound.facets.is_empty() {
            passes.push("facet");
        }
        passes.push("layout");
        report["plan"] =
            json!({"resident":false,"passes":passes,"transfers":{"upload":0,"readback":0}});
        report["executed"] = json!(false);
        Ok(report)
    };
    let (kernel, receipt) = match unit.kernel(name) {
        Ok(r) => r,
        Err(e) => return reject(report, e),
    };
    let batch = match frame.pack(def, &kernel) {
        Ok(batch) => batch,
        Err(why) => return reject(report, Diagnostic::new("E_GPU_INPUT", why)),
    };
    let groups = batch.labels.len();
    let plan = match kernel.plan(
        def,
        &batch.words,
        groups,
        !matches!(action, Action::Compute) && raw.categories().is_empty(),
    ) {
        Ok(plan) => plan,
        Err(e) => return reject(report, e),
    };
    report["plan"] = json!(plan);
    if plan.resident
        && let Some(recipe) = plan
            .linked_program
            .as_ref()
            .and_then(|program| program.density_recipe(false))
    {
        report["optional_projection_density"] = recipe.description();
    }
    report["target"] = json!("webgpu");
    report["abi"] = json!(kernel.abi());
    report["proved"] = json!(
        receipt
            .as_ref()
            .map(|r| r.proved.keys().collect::<Vec<_>>())
            .unwrap_or_default()
    );
    report["groups"] = json!({"labels":batch.labels,"counts":batch.counts});
    if plan_only {
        report["executed"] = json!(false);
        return Ok(report);
    }
    if let Action::Render(dest) = action {
        if path == dest {
            return Err(Diagnostic::new(
                "E_USAGE",
                "output must differ from the input",
            ));
        }
        if !plan.resident {
            return Err(Diagnostic::new(
                "E_RESIDENCY",
                "native PNG export requires a resident surface, line or scatter chart",
            )
            .hint("Use viz web for general interactive charts")
            .details(json!({"plan":plan})));
        }
    }
    let mut rt = pollster::block_on(viz_gpu::Runtime::new())?;
    report["adapter"] =
        json!({"name":rt.adapter.name,"backend":format!("{:?}",rt.adapter.backend),"api":"wgpu"});
    let resident = rt.dispatch(
        &kernel,
        &batch.words,
        (kernel.stage == Stage::Reduce).then_some(groups),
    )?;
    if let Action::Render(dest) = action {
        let (w, h) = (1152, 768);
        let rgba = if plan.links.is_some() {
            let surface = rt.render_linked_plan(&resident, &plan, [w, h], [0.72, 0.53])?;
            rt.read_linked_rgba(&surface)?
        } else {
            let surface = rt.render_plan(&resident, &plan, [w, h], [0.72, 0.53])?;
            rt.read_rgba(&surface)?
        };
        let png = to_png(&rgba, w, h)?;
        if let Some(parent) = Path::new(dest).parent() {
            fs::create_dir_all(parent).map_err(io_error)?;
        }
        fs::write(dest, &png).map_err(io_error)?;
        report["image"] = json!({"file":dest,"width":w,"height":h,"png_bytes":png.len(),"pixel_readback":rgba.len()});
    } else {
        report["values"] = json!(decode(&kernel, rt.read(&resident)?)?);
        report["order"] = json!("row-major, one result per mark or aggregate");
    }
    report["executed"] = json!(true);
    Ok(report)
}
