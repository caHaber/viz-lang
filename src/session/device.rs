//! Opt-in, process-local checked WebGPU session. No implicit device startup,
//! reference fallback, output download or queue wait.
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    hash::{BuildHasher, RandomState},
    rc::Rc,
};
use viz_gpu::{Resident, Runtime, Uploaded};
use viz_lang_compiler::{
    Body, Diagnostic, Missing, Param, Precision, Stage, VizResult, prove::ProofReport,
};
use viz_runtime::{
    input::Frame,
    session::{Module, ProgramEntry},
};

const MAX_BUFFERS: usize = 8;
const MAX_STORAGE: u64 = 16 * 1024 * 1024;
const MAX_INSPECT: usize = 1024;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum DeviceRequest {
    Open,
    Upload {
        device: String,
        program: String,
        name: String,
        rows: Vec<Value>,
    },
    Dispatch {
        device: String,
        buffer: u32,
        program: String,
        name: String,
    },
    Wait {
        device: String,
    },
    Inspect {
        device: String,
        buffer: u32,
        revision: u32,
        start: usize,
        count: usize,
    },
    Release {
        device: String,
        buffer: u32,
    },
    Close {
        device: String,
    },
}

impl DeviceRequest {
    pub(crate) fn program(&self) -> Option<&str> {
        match self {
            Self::Upload { program, .. } | Self::Dispatch { program, .. } => Some(program),
            _ => None,
        }
    }

    fn device(&self) -> Option<&str> {
        match self {
            Self::Open => None,
            Self::Upload { device, .. }
            | Self::Dispatch { device, .. }
            | Self::Wait { device }
            | Self::Inspect { device, .. }
            | Self::Release { device, .. }
            | Self::Close { device } => Some(device),
        }
    }
}

#[derive(Default)]
pub(crate) struct DeviceSession {
    device: Option<Device>,
}

struct Device {
    id: String,
    runtime: Runtime,
    buffers: BTreeMap<u32, Buffer>,
    next: u32,
    submitted: u64,
    completed: u64,
}

struct Buffer {
    input: Uploaded,
    output: Option<Resident>,
    schema: Schema,
    revision: u32,
    submission: u64,
    output_budget: u64,
}

#[derive(PartialEq, Eq)]
struct Schema {
    columns: Vec<Param>,
    stage: Stage,
    precision: Precision,
    marks: usize,
}

fn error(message: &str) -> Diagnostic {
    Diagnostic::new("E_SESSION_DEVICE", message)
}

type Accepted<'a> = (&'a ProgramEntry, &'a ProofReport);

fn checked<'a>(
    accepted: Option<Accepted<'a>>,
    name: &str,
) -> VizResult<(Schema, Rc<Module>, &'a viz_lang_compiler::Def)> {
    let (entry, proofs) = accepted.ok_or_else(|| error("an active checked program is required"))?;
    let def = entry
        .program
        .get(name)
        .ok_or_else(|| error("unknown checked definition").at(name))?;
    match &def.body {
        Body::Kernel(_) => {}
        Body::Chart(plot)
            if plot.gpu
                && plot.missing == Missing::Reject
                && plot.summary.is_none()
                && plot.links.is_none()
                && plot.performance.is_none()
                && plot.sampling.is_none()
                && plot.facet.is_none()
                && plot.uncertainty.is_none()
                && plot.interaction.is_none() => {}
        _ => {
            return Err(error(
                "GPU session requires a checked dense map or plain projection with missing reject",
            )
            .at(name));
        }
    }
    let (module, _) = entry.module(name)?;
    let kernel = &module.kernel;
    if !matches!(kernel.stage, Stage::Map | Stage::Project) || kernel.columns != def.params.len() {
        return Err(error("GPU session requires a checked dense map or projection ABI").at(name));
    }
    // Receipt construction rechecks all reachable obligation bindings. The
    // client cannot inject a receipt, skip the gate, or access raw WGSL.
    kernel.receipt(&entry.program, &entry.report.facts, proofs)?;
    Ok((
        Schema {
            columns: def.params.clone(),
            stage: kernel.stage,
            precision: kernel.precision,
            marks: kernel.marks,
        },
        module,
        def,
    ))
}

fn transfer(upload: u64, readback: u64, submissions: u64, waits: u64, maps: u64) -> Value {
    json!({"upload_bytes":upload,"automatic_readback_bytes":0,"inspection_readback_bytes":readback,
        "queue_submissions":submissions,"queue_waits":waits,"inspection_maps":maps})
}

impl Device {
    fn storage(&self) -> Value {
        json!({"buffers":self.buffers.len(),
            "input_bytes":self.buffers.values().map(|b| b.input.buffer.size()).sum::<u64>(),
            "output_bytes":self.buffers.values().filter_map(|b| b.output.as_ref()).map(|r| r.byte_len).sum::<u64>(),
            "reserved_bytes":self.reserved(),"max_bytes":MAX_STORAGE,"max_buffers":MAX_BUFFERS,
            "scope":"logical_input_and_output_buffers"})
    }

    fn reserved(&self) -> u64 {
        self.buffers
            .values()
            .map(|b| b.input.buffer.size() + b.output_budget)
            .sum()
    }

    fn queue(&self) -> Value {
        json!({"submitted":self.submitted,"completed_through":self.completed})
    }
}

impl DeviceSession {
    pub(crate) fn execute(
        &mut self,
        request: DeviceRequest,
        accepted: Option<Accepted<'_>>,
    ) -> VizResult<Value> {
        let Some(id) = request.device() else {
            if self.device.is_some() {
                return Err(error("close the current device before opening another"));
            }
            let runtime = pollster::block_on(Runtime::new())?;
            let adapter = &runtime.adapter;
            let device_type = format!("{:?}", adapter.device_type);
            let software = device_type == "Cpu"
                || [&adapter.name, &adapter.driver, &adapter.driver_info]
                    .iter()
                    .any(|label| {
                        let label = label.to_ascii_lowercase();
                        ["lavapipe", "llvmpipe", "softpipe", "swiftshader", "swrast"]
                            .iter()
                            .any(|marker| label.contains(marker))
                    });
            // Match the other native commands' wgpu adapter selection.
            // Software adapters are reported explicitly; no reference path is used.
            let id = format!(
                "gpu-{:016x}",
                RandomState::new().hash_one(std::process::id())
            );
            let info = json!({"name":adapter.name,"backend":format!("{:?}", adapter.backend),
                "device_type":device_type,"driver":adapter.driver,"driver_info":adapter.driver_info,
                "software":software});
            let device = Device {
                id,
                runtime,
                buffers: BTreeMap::new(),
                next: 0,
                submitted: 0,
                completed: 0,
            };
            let reply = json!({"device":device.id,"adapter":info,"target":"webgpu",
                "storage":device.storage(),"queue":device.queue(),"transfers":transfer(0,0,0,0,0)});
            self.device = Some(device);
            return Ok(reply);
        };
        let device = self
            .device
            .as_mut()
            .filter(|d| d.id == id)
            .ok_or_else(|| error("unknown or closed device handle"))?;
        let mut reply = match request {
            DeviceRequest::Open => unreachable!(),
            DeviceRequest::Upload { rows, name, .. } => {
                if device.buffers.len() >= MAX_BUFFERS {
                    return Err(error("release a device buffer before uploading another"));
                }
                let (schema, module, def) = checked(accepted, &name)?;
                let frame = Frame::json(def, &rows)?;
                let batch = frame
                    .pack(def, &module.kernel)
                    .map_err(|reason| error(reason).at(&name))?;
                let plan = module.kernel.plan(def, &batch.words, 0, false)?;
                // The checked SMT ranges also apply to every uploaded i32
                // argument. Subsequent compatible kernels must retain them.
                if schema.precision == Precision::I32 {
                    for record in batch.words.chunks_exact(schema.columns.len()) {
                        for (&word, param) in record.iter().zip(&schema.columns) {
                            let value = i64::from(word as i32);
                            if param
                                .range
                                .is_some_and(|(low, high)| value < low || value > high)
                            {
                                return Err(error(
                                    "integer input is outside the declared proof range",
                                )
                                .at(&name));
                            }
                        }
                    }
                }
                let input_bytes = batch.words.len() as u64 * 4;
                let output_budget = plan.rows as u64 * schema.marks as u64 * 16;
                if device.reserved() + input_bytes + output_budget > MAX_STORAGE {
                    return Err(error("device session logical storage budget exceeded"));
                }
                let handle = device
                    .next
                    .checked_add(1)
                    .ok_or_else(|| error("device buffer handle space exhausted"))?;
                let input = device
                    .runtime
                    .upload_session_rows(&batch.words, schema.columns.len())?;
                let abi = module.kernel.abi();
                device.buffers.insert(
                    handle,
                    Buffer {
                        input,
                        output: None,
                        schema,
                        revision: 0,
                        submission: 0,
                        output_budget,
                    },
                );
                device.next = handle;
                json!({"buffer":handle,"input_rows":plan.rows,"abi":abi,"upload_method":"mapped_at_creation",
                    "transfers":transfer(input_bytes,0,0,0,0)})
            }
            DeviceRequest::Dispatch { buffer, name, .. } => {
                let (schema, module, _) = checked(accepted, &name)?;
                let kept = device
                    .buffers
                    .get_mut(&buffer)
                    .ok_or_else(|| error("unknown or released buffer handle"))?;
                if kept.schema != schema {
                    return Err(error(
                        "checked input schema or output ABI changed; upload new rows",
                    ));
                }
                let next = kept
                    .revision
                    .checked_add(1)
                    .ok_or_else(|| error("device output revision exhausted"))?;
                let submission = device
                    .submitted
                    .checked_add(1)
                    .ok_or_else(|| error("device submission counter exhausted"))?;
                let reused = kept.output.is_some();
                if let Err(error) = device.runtime.dispatch_session_rows(
                    &module.kernel,
                    &kept.input,
                    &mut kept.output,
                ) {
                    // A driver failure may invalidate a previously reused
                    // allocation. Never allow inspection under its old ticket.
                    kept.output = None;
                    return Err(error);
                }
                kept.revision = next;
                kept.submission = submission;
                device.submitted = submission;
                let output = kept.output.as_ref().expect("successful dispatch");
                json!({"buffer":buffer,"revision":next,"submission":submission,"kernel":module.kernel.id,
                    "abi":module.kernel.abi(),"output_records":output.rows,"output_reused":reused,"input_reused":true,
                    "compute_dispatches":1,"workgroups":kept.input.rows.div_ceil(module.kernel.workgroup),
                    "transfers":transfer(0,0,1,0,0)})
            }
            DeviceRequest::Wait { .. } => {
                device.runtime.wait()?;
                device.completed = device.submitted;
                json!({"transfers":transfer(0,0,0,1,0)})
            }
            DeviceRequest::Inspect {
                buffer,
                revision,
                start,
                count,
                ..
            } => {
                let kept = device
                    .buffers
                    .get(&buffer)
                    .ok_or_else(|| error("unknown or released buffer handle"))?;
                let output = kept
                    .output
                    .as_ref()
                    .filter(|_| kept.revision == revision)
                    .ok_or_else(|| error("inspection requires the current dispatched revision"))?;
                if !(1..=MAX_INSPECT).contains(&count)
                    || start.checked_add(count).is_none_or(|end| end > output.rows)
                {
                    return Err(error(
                        "inspection range must fit 1 through 1024 retained records",
                    ));
                }
                let submitted = device
                    .submitted
                    .checked_add(1)
                    .ok_or_else(|| error("device submission counter exhausted"))?;
                let rows = device.runtime.inspect_session_rows(output, start, count)?;
                device.submitted = submitted;
                device.completed = submitted;
                json!({"buffer":buffer,"revision":revision,"result_submission":kept.submission,"start":start,
                    "count":count,"precision":output.precision,"words":rows,"staging_bytes":count*16,
                    "transfers":transfer(0,count as u64*16,1,1,1)})
            }
            DeviceRequest::Release { buffer, .. } => {
                let removed = device
                    .buffers
                    .remove(&buffer)
                    .ok_or_else(|| error("unknown or released buffer handle"))?;
                let removed_bytes = removed.input.buffer.size()
                    + removed.output.as_ref().map_or(0, |output| output.byte_len);
                json!({"buffer":buffer,"released_bytes":removed_bytes,"transfers":transfer(0,0,0,0,0)})
            }
            DeviceRequest::Close { .. } => {
                let storage = device.storage();
                let queue = device.queue();
                self.device = None;
                return Ok(
                    json!({"closed":true,"released":storage,"queue_before_close":queue,"transfers":transfer(0,0,0,0,0)}),
                );
            }
        };
        reply["device"] = json!(device.id);
        reply["storage"] = device.storage();
        reply["queue"] = device.queue();
        Ok(reply)
    }
}
