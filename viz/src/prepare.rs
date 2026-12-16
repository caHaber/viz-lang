//! Data stays in Wasm until the compiler has chosen a target. The only
//! transfers on an eligible device pass are its storage words and output.
use crate::{input::Frame, *};
use serde_json::json;
use viz_lang_compiler::{Receipt, Table, Type};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Dataset {
    source: String,
    name: Option<String>,
    #[serde(default)]
    rows: Vec<Value>,
    #[serde(default)]
    categories: Vec<String>,
    snapshot: Option<SnapshotInput>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SnapshotInput {
    json: String,
    data_id: String,
}

impl SnapshotInput {
    fn checked_rows(&self) -> VizResult<(Vec<Value>, Vec<String>)> {
        let invalid = |message| Diagnostic::new("E_SNAPSHOT_DATA", message);
        let (format, rows, categories): (String, Vec<Value>, Vec<String>) =
            serde_json::from_str(&self.json)
                .map_err(|_| invalid("expected original Studio JSON input"))?;
        if format != "viz-lang-data-1"
            || expectation::dataset_id(&rows, &categories) != self.data_id
        {
            return Err(invalid("Studio snapshot data differs from its fingerprint"));
        }
        Ok((rows, categories))
    }

    pub(crate) fn editor_data(&self) -> VizResult<Value> {
        #[derive(Serialize)]
        struct EditorData {
            rows: Vec<Value>,
            categories: Vec<String>,
        }
        let (rows, categories) = self.checked_rows()?;
        serde_json::to_string_pretty(&EditorData { rows, categories })
            .map(Value::String)
            .map_err(|e| Diagnostic::new("E_SNAPSHOT_DATA", e.to_string()))
    }
}

fn resolve_chart(p: &viz_lang_compiler::Program, name: Option<String>) -> VizResult<String> {
    let name = match name {
        Some(n) => n,
        None => {
            let mut charts = p.values().filter(|d| matches!(d.body, Body::Chart(_)));
            match (charts.next(), charts.next()) {
                (Some(d), None) => d.name.clone(),
                _ => {
                    return Err(Diagnostic::new(
                        "E_CHART",
                        "Provide exactly one chart in this source file.",
                    ));
                }
            }
        }
    };
    let def = p
        .get(&name)
        .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such chart").at(&name))?;
    let Body::Chart(_) = &def.body else {
        return Err(Diagnostic::new("E_CHART", "expected a chart").at(&name));
    };
    Ok(name)
}

pub(crate) fn prepare(
    data: Dataset,
    receipts: &[Receipt],
    dispatch: bool,
    ipc: Option<&[u8]>,
    words: &mut Vec<u32>,
    retain: bool,
    block: Option<(Block, &mut Dense)>,
) -> VizResult<Value> {
    let Dataset {
        source,
        name,
        rows,
        categories,
        snapshot,
    } = data;
    let (entry, reused) = session::checked(&source)?;
    let p = &entry.program;
    let report = &entry.report;
    let name = resolve_chart(p, name)?;
    let def = &p[&name];
    let Body::Chart(plot) = &def.body else {
        unreachable!()
    };
    if snapshot.is_some()
        && (ipc.is_some() || block.is_some() || !rows.is_empty() || !categories.is_empty())
    {
        return Err(Diagnostic::new(
            "E_SNAPSHOT_DATA",
            "Studio snapshot data cannot be mixed with other inputs",
        ));
    }
    let (rows, categories) = match &snapshot {
        Some(snapshot) => snapshot.checked_rows()?,
        None => (rows, categories),
    };
    if let Some((descriptor, block)) = block {
        if ipc.is_some() || !rows.is_empty() || !categories.is_empty() {
            return Err(Diagnostic::new(
                "E_DENSE",
                "a dense table cannot be mixed with other inputs",
            ));
        }
        return dense_chart(
            &entry,
            &name,
            block,
            descriptor,
            receipts,
            Options {
                dispatch,
                retain,
                reused,
            },
        );
    }
    let frame = if let Some(raw) = ipc {
        Frame::arrow(def, raw)?
    } else {
        let f = Frame::json(def, &rows)?;
        if snapshot.is_none() {
            // Ordinary browser rows arrived via JS Number.
            for (j, param) in def
                .params
                .iter()
                .enumerate()
                .filter(|(_, p)| p.ty == Type::I64)
            {
                for (i, row) in rows.iter().enumerate() {
                    let value = if row.is_object() {
                        &row[&param.name]
                    } else {
                        &row[j]
                    };
                    if value
                        .as_i64()
                        .is_some_and(|v| v.unsigned_abs() > 9_007_199_254_740_991)
                    {
                        return Err(Diagnostic::new(
                            "E_INTEGER",
                            "i64 exceeds the browser's exact JSON integer range",
                        )
                        .at(&name)
                        .details(json!({"row":i,"column":param.name}))
                        .hint("Use an Arrow Int64 column for exact input"));
                    }
                }
            }
        }
        f
    };
    let mut exec = json!({"name":name,"id":report.facts[&name].id,"target":"Wasm",
        "cache":{"program":reused,"module":false},"precision":"reference","rows":frame.count,"retained":frame.table.retained.len(),"input":frame.metadata,
        "dropped":frame.table.dropped,"groups":[],"proved":[],"operations":{
            "filter":plot.marks.iter().any(|m|m.when.is_some()),
            "summary":plot.summary,"missing":plot.missing}});
    if let Some(snapshot) = snapshot {
        exec["snapshot_data_id"] = json!(snapshot.data_id);
    }
    if dispatch {
        match entry.module(&name) {
            Err(e) => exec["reason"] = json!(e.message),
            Ok((compiled, hit)) => {
                let kernel = &compiled.kernel;
                let module = &compiled.bytes;
                exec["cache"]["module"] = json!(hit);
                let receipt = receipts
                    .iter()
                    .find(|r| kernel.accepts(p, &report.facts, r));
                exec["kernel"] = json!(kernel.id);
                if let Some(receipt) = receipt {
                    exec["proved"] = json!(kernel.obligations);
                    exec["solver"] = json!(receipt.solver);
                }
                if !kernel.obligations.is_empty() && receipt.is_none() {
                    exec["reason"] = json!("No matching native proof for the integer transform");
                } else {
                    match frame.pack(def, kernel) {
                        Ok(batch) => {
                            let plan = kernel.plan(
                                def,
                                &batch.words,
                                batch.labels.len(),
                                retain && categories.is_empty(),
                            )?;
                            if !plan.resident
                                && plan.stage != viz_lang_compiler::Stage::Reduce
                                && plan.rows.saturating_mul(kernel.marks)
                                    > viz_lang_compiler::webgpu::MAX_PAIRS
                            {
                                return Err(Diagnostic::new(
                                    "E_LIMIT",
                                    "Large inputs require a resident view or GPU reduction",
                                ));
                            }
                            *words = batch.words;
                            let chart = chart_shell(plot, &frame.table, categories);
                            let mesh = render_job(&plan);
                            exec["plan"] = json!(plan);
                            exec["groups"] = json!(batch.counts);
                            exec["stage"] = json!(kernel.stage);
                            return Ok(
                                json!({"chart":chart,"execution":exec,"labels":batch.labels,"mesh":mesh,
                                "module":[module.as_ptr() as usize,module.len()],
                                "packed":[words.as_ptr() as usize,words.len()]}),
                            );
                        }
                        Err(reason) => exec["reason"] = json!(reason),
                    }
                }
            }
        }
    }
    if plot.performance.is_some() || plot.links.is_some() {
        return Err(Diagnostic::new(
            "E_PERFORMANCE",
            exec["reason"]
                .as_str()
                .unwrap_or("GPU execution required by chart performance contract"),
        )
        .at(&name));
    }
    let table = frame.reference(def)?;
    exec["groups"] = json!(table.counts);
    let helpers = viz_lang_compiler::stdlib::reference_data_helpers(plot)?;
    if !helpers.is_empty() {
        exec["data_helpers"] = json!(helpers);
    }
    let (chart, sampling) = bind_table_with_sampling(p, &name, &table, categories)?;
    if let Some(sampling) = sampling {
        exec["sampling"] = json!(sampling);
    }
    Ok(json!({"chart":chart,"execution":exec}))
}

/// Only reduced values return across this boundary. Sorting and channel
/// expressions run on groups, never on the original observations again.
pub(crate) fn finish(
    source: &str,
    name: &str,
    labels: Vec<String>,
    counts: Vec<usize>,
    results: &[u32],
) -> VizResult<Value> {
    let (entry, _) = session::checked(source)?;
    let p = &entry.program;
    let Some(Body::Chart(plot)) = p.get(name).map(|d| &d.body) else {
        return Err(Diagnostic::new("E_CHART", "expected a chart"));
    };
    let plan = plot
        .summary
        .as_ref()
        .ok_or_else(|| Diagnostic::new("E_SUMMARY", "no reduction in this chart"))?;
    // Consume only the same reduction stage that prepare can dispatch.
    // A CPU fallback can be laid out directly from its reference chart.
    let unsupported =
        || Diagnostic::new("E_SUMMARY", "chart has no eligible device reduction").at(name);
    let (module, _) = entry
        .module(name)
        .map_err(|error| unsupported().details(json!({"reason":error.code})))?;
    if module.kernel.stage != viz_lang_compiler::Stage::Reduce {
        return Err(unsupported());
    }
    let stride = plan.aggregates.len() * 4;
    if counts.len() != labels.len() || results.len() != stride * labels.len() {
        return Err(Diagnostic::new(
            "E_SUMMARY",
            "reduction result size differs from the expected group count",
        ));
    }
    let mut summary = Vec::with_capacity(counts.len());
    for ((label, size), row) in labels
        .into_iter()
        .zip(counts)
        .zip(results.chunks_exact(stride))
    {
        let mut values = vec![0.0];
        for v in row.as_chunks::<4>().0 {
            if f32::from_bits(v[3]) != 1.0 {
                return Err(Diagnostic::new("E_SUMMARY", "device guard failed"));
            }
            values.push(f32::from_bits(v[0]) as f64);
        }
        summary.push((label, values, size));
    }
    let mut table = Table::default();
    table.finish_summary(plan, summary)?;
    let chart = bind_table(p, name, &table, vec![])?;
    Ok(json!({"chart":chart,"groups":table.counts}))
}

pub(crate) fn render_job(plan: &viz_lang_compiler::DevicePlan) -> Option<Value> {
    use viz_lang_compiler::*;
    let bounds = bounds_shader(plan.precision);
    let tiles = plan.bounds_workgroups;
    let labels = plan.transfers.metadata > 0;
    if let Some(links) = &plan.links {
        Some(
            json!({"links":links,"tiles":tiles,"labels":false,"bounds":bounds,"drawing":plan.linked_program.as_ref()?.wgsl(),
              "grid":{"points":plan.rows,"triangles":links.bins*4},
              "linkedMarks":LinkedProgram::mark_recipe(plan.rows),
              "linkedHistogram":plan.linked_histogram.as_ref(),
              "cumulative":LinkedProgram::CUMULATIVE,
              "equalTail":plan.linked_program.as_ref()?.equal_tail_recipe(),
              "projectionDensity":plan.linked_program.as_ref()?.density_recipe(false),
              "uniforms":links.uniforms(),"spatial":true,"histogram_bytes":links.words()*4}),
        )
    } else if let Some(grid) = &plan.grid {
        Some(
            json!({"grid":grid,"tiles":tiles,"labels":labels,"bounds":bounds,"drawing":SURFACE_WGSL,
            "uniforms":[grid.width,grid.height,grid.wire_step,0],"spatial":true}),
        )
    } else {
        plan.trace.as_ref().map(|trace| {
            if !trace.line && !trace.spatial && !labels && plan.precision==Precision::F32 && trace.points>=8192{
                return json!({"grid":{"points":trace.points,"triangles":0},"tiles":tiles,"labels":false,"bounds":bounds,
                 "density":true,"drawing":DENSITY_WGSL,"uniforms":trace.uniforms(),"spatial":false});
            }
            json!({
            "grid":{"points":trace.points,"triangles":trace.points*2},
            "tiles":tiles,"labels":labels,"bounds":bounds,"drawing":trace_shader(plan.precision),
            "uniforms":trace.uniforms(),"spatial":trace.spatial})
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub id: u32,
    pub(crate) columns: Vec<String>,
    pub(crate) precision: viz_lang_compiler::Precision,
}
#[derive(Default)]
pub struct Dense {
    pub words: Vec<u32>,
    validated: Option<String>,
}
struct Options {
    dispatch: bool,
    retain: bool,
    reused: bool,
}
fn dense_chart(
    entry: &session::ProgramEntry,
    name: &str,
    block: &mut Dense,
    desc: Block,
    receipts: &[Receipt],
    options: Options,
) -> VizResult<Value> {
    use viz_lang_compiler::{Stage, hash, webgpu::MAX_PAIRS};
    let def = &entry.program[name];
    let Body::Chart(plot) = &def.body else {
        unreachable!()
    };
    let words = &block.words;
    let count = words.len() / def.params.len().max(1);
    let mut execution = dense_execution(entry, name, &desc, count, options.reused);
    if options.dispatch {
        match entry.module(name) {
            Err(e) => execution["reason"] = json!(e.message),
            Ok((compiled, reused)) => {
                let k = &compiled.kernel;
                let receipt = receipts
                    .iter()
                    .find(|r| k.accepts(&entry.program, &entry.report.facts, r));
                if !k.obligations.is_empty() && receipt.is_none() {
                    execution["reason"] =
                        json!("No matching native proof for the integer transform");
                } else {
                    let schema = hash(&(
                        &def.params,
                        &desc.columns,
                        desc.precision,
                        k.precision,
                        k.stage,
                        k.columns,
                        k.marks,
                    ));
                    let hit = block.validated.as_ref() == Some(&schema);
                    if !hit {
                        dense::validate(def, k, words, desc.precision, &desc.columns)?;
                        block.validated = Some(schema);
                    }
                    if k.stage == Stage::Reduce {
                        return Err(Diagnostic::new("E_DENSE", "use Arrow for grouped data"));
                    }
                    let plan = k.plan(def, words, 0, options.retain)?;
                    if !plan.resident && count.saturating_mul(k.marks) > MAX_PAIRS {
                        return Err(Diagnostic::new(
                            "E_LIMIT",
                            "select a resident line, scatter or surface for large buffers",
                        ));
                    }
                    execution["cache"]["input"] = json!(hit);
                    execution["cache"]["module"] = json!(reused);
                    execution["kernel"] = json!(k.id);
                    execution["stage"] = json!(k.stage);
                    execution["plan"] = json!(plan);
                    if let Some(r) = receipt {
                        execution["proved"] = json!(k.obligations);
                        execution["solver"] = json!(r.solver);
                    }
                    let chart = chart_shell(plot, &Table::default(), vec![]);
                    return Ok(
                        json!({"chart":chart,"execution":execution,"labels":[],"mesh":render_job(&plan),
                        "module":[compiled.bytes.as_ptr() as usize,compiled.bytes.len()],
                        "packed":[words.as_ptr() as usize,words.len()]}),
                    );
                }
            }
        }
    }
    let (chart, execution) = dense_reference(entry, name, words, &desc, execution)?;
    Ok(json!({"chart":chart,"execution":execution}))
}

fn dense_execution(
    entry: &session::ProgramEntry,
    name: &str,
    desc: &Block,
    count: usize,
    reused: bool,
) -> Value {
    let Body::Chart(plot) = &entry.program[name].body else {
        unreachable!()
    };
    json!({"name":name,"id":entry.report.facts[name].id,"target":"Wasm",
        "cache":{"program":reused,"module":false,"input":false},
        "precision":"reference","rows":count,"retained":count,
        "input":{"format":"Typed buffer","columns":desc.columns,"rows":count,"precision":desc.precision,"bytes":count*entry.program[name].params.len()*4},
        "dropped":0,"groups":[],"proved":[],"units":plot.units,"operations":{"filter":plot.marks.iter().any(|m|m.when.is_some()),
            "summary":plot.summary,"missing":plot.missing}})
}

// Keep the checked reference chart inside this Wasm instance. This path is
// explicit and must never silently bypass a device or residency contract.
pub(crate) fn reference_table(
    source: &str,
    name: Option<String>,
    block: &Dense,
    desc: &Block,
) -> VizResult<(Chart, Value)> {
    let (entry, reused) = session::checked(source)?;
    let name = resolve_chart(&entry.program, name)?;
    let count = block.words.len() / entry.program[&name].params.len().max(1);
    let execution = dense_execution(&entry, &name, desc, count, reused);
    dense_reference(&entry, &name, &block.words, desc, execution)
}

fn dense_reference(
    entry: &session::ProgramEntry,
    name: &str,
    words: &[u32],
    desc: &Block,
    mut execution: Value,
) -> VizResult<(Chart, Value)> {
    let def = &entry.program[name];
    let Body::Chart(plot) = &def.body else {
        unreachable!()
    };
    if plot.performance.is_some() || plot.links.is_some() {
        return Err(Diagnostic::new(
            "E_PERFORMANCE",
            execution["reason"]
                .as_str()
                .unwrap_or("GPU execution required by chart performance contract"),
        )
        .at(name));
    }
    let mut table = dense::reference(def, words, desc.precision, &desc.columns)?;
    summarize_table(def, &mut table)?;
    let (chart, sampling) = bind_table_with_sampling(&entry.program, name, &table, vec![])?;
    if let Some(sampling) = sampling {
        execution["sampling"] = json!(sampling);
    }
    execution["groups"] = json!(table.counts);
    let helpers = viz_lang_compiler::stdlib::reference_data_helpers(plot)?;
    if !helpers.is_empty() {
        execution["data_helpers"] = json!(helpers);
    }
    Ok((chart, execution))
}
