//! A bounded Arrow IPC cursor for the Wasm projection ABI.
use crate::{
    chart_shell,
    input::{Frame, StreamDecoder},
    prepare::render_job,
    session::{self, Module, ProgramEntry},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, rc::Rc};
use viz_lang_compiler::{
    Body, DevicePlan, Diagnostic, Missing, Precision, Stage, Table, VizResult,
};

const CHUNK_BYTES: usize = 64 * 1024;
const METADATA_BYTES: usize = 64 * 1024;
const BODY_BYTES: usize = 1024 * 1024;
const MAX_STREAMS: usize = 4;

fn stream_error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new("E_ARROW_STREAM", message)
}

#[derive(Default)]
pub(crate) struct Streams {
    next: u32,
    entries: BTreeMap<u32, Stream>,
}

impl Streams {
    pub fn open(
        &mut self,
        source: String,
        name: String,
        rows: usize,
        sha256: bool,
    ) -> VizResult<Value> {
        if self.entries.len() == MAX_STREAMS {
            return Err(stream_error("too many active streams"));
        }
        let stream = Stream::open(source, name, rows, sha256)?;
        loop {
            self.next = self.next.wrapping_add(1).max(1);
            if !self.entries.contains_key(&self.next) {
                break;
            }
        }
        let id = self.next;
        let reply = json!({
            "id": id,
            "rows": rows,
            "uploadBytes": stream.plan.transfers.upload,
            "outputBytes": stream.plan.rows * stream.module.kernel.marks * 16,
            "maxChunkBytes": CHUNK_BYTES,
            "maxMetadataBytes": METADATA_BYTES,
            "maxBatchBodyBytes": BODY_BYTES
        });
        self.entries.insert(id, stream);
        Ok(reply)
    }

    pub fn reserve(&mut self, id: u32, bytes: usize) -> usize {
        let Some(stream) = self.entries.get_mut(&id) else {
            return 0;
        };
        if bytes == 0 || bytes > CHUNK_BYTES || stream.sealed || stream.offset != stream.input.len()
        {
            return 0;
        }
        stream.input.resize(bytes, 0);
        stream.offset = 0;
        stream.input.as_mut_ptr() as usize
    }

    pub fn step(&mut self, id: u32) -> VizResult<Value> {
        self.use_stream(id, Stream::step)
    }

    pub fn finish(&mut self, id: u32) -> VizResult<Value> {
        self.use_stream(id, Stream::finish)
    }

    pub fn close(&mut self, id: u32) {
        self.entries.remove(&id);
    }

    fn use_stream(
        &mut self,
        id: u32,
        operate: impl FnOnce(&mut Stream) -> VizResult<Value>,
    ) -> VizResult<Value> {
        let result = operate(
            self.entries
                .get_mut(&id)
                .ok_or_else(|| stream_error("unknown stream"))?,
        );
        if result.is_err() {
            self.close(id);
        }
        result
    }
}

struct Stream {
    entry: Rc<ProgramEntry>,
    module: Rc<Module>,
    name: String,
    plan: DevicePlan,
    program_reused: bool,
    module_reused: bool,
    decoder: StreamDecoder,
    input: Vec<u8>,
    offset: usize,
    packed: Vec<u32>,
    input_metadata: Option<Value>,
    rows: usize,
    batches: usize,
    ipc_bytes: usize,
    sealed: bool,
    digest: Option<Sha256>,
}

impl Stream {
    fn open(source: String, name: String, rows: usize, sha256: bool) -> VizResult<Self> {
        let (entry, program_reused) = session::checked(&source)?;
        let def = entry
            .program
            .get(&name)
            .ok_or_else(|| stream_error("unknown chart").at(&name))?;
        let Body::Chart(plot) = &def.body else {
            return Err(stream_error("expected a chart").at(&name));
        };
        if plot.links.is_none() || plot.missing != Missing::Reject {
            return Err(
                stream_error("streaming requires a linked chart with missing reject").at(&name),
            );
        }
        let (module, module_reused) = entry.module(&name)?;
        let kernel = &module.kernel;
        if kernel.stage != Stage::Project
            || kernel.precision != Precision::F32
            || !kernel.obligations.is_empty()
        {
            return Err(stream_error("streaming requires an eligible f32 projection").at(&name));
        }
        let plan = kernel.plan_linked_rows(def, rows)?;
        Ok(Self {
            entry,
            module,
            name,
            plan,
            program_reused,
            module_reused,
            decoder: StreamDecoder::new(METADATA_BYTES, BODY_BYTES),
            input: Vec::new(),
            offset: 0,
            packed: Vec::new(),
            input_metadata: None,
            rows: 0,
            batches: 0,
            ipc_bytes: 0,
            sealed: false,
            digest: sha256.then(Sha256::new),
        })
    }

    fn step(&mut self) -> VizResult<Value> {
        if self.sealed || self.offset == self.input.len() {
            return Err(stream_error("stream has no pending Arrow bytes"));
        }
        let (consumed, batch) = self
            .decoder
            .push(&self.input[self.offset..])
            .map_err(stream_error)?;
        // Feed each accepted byte exactly once, including padding and
        // framing. One chunk can end several record batches.
        if let Some(hash) = &mut self.digest {
            hash.update(&self.input[self.offset..self.offset + consumed]);
        }
        self.offset += consumed;
        self.ipc_bytes = self
            .ipc_bytes
            .checked_add(consumed)
            .ok_or_else(|| stream_error("Arrow stream byte count overflow"))?;
        let mut packed = None;
        if let Some(batch) = batch {
            let rows = self
                .rows
                .checked_add(batch.rows)
                .filter(|&rows| rows <= self.plan.rows)
                .ok_or_else(|| stream_error("stream exceeds its declared row count"))?;
            let def = &self.entry.program[&self.name];
            let frame = Frame::arrow_batch(def, batch)?;
            if frame.count != 0 {
                let words = frame
                    .pack(def, &self.module.kernel)
                    .map_err(stream_error)?
                    .words;
                self.packed = words;
                packed = Some([self.packed.as_ptr() as usize, self.packed.len()]);
            }
            self.rows = rows;
            self.batches += 1;
            self.input_metadata.get_or_insert(frame.metadata);
        }
        Ok(
            json!({"consumed": consumed, "chunkDone": self.offset == self.input.len(), "packed": packed}),
        )
    }

    fn finish(&mut self) -> VizResult<Value> {
        if self.sealed || self.offset != self.input.len() {
            return Err(stream_error("stream has unfinished Arrow bytes"));
        }
        self.decoder.finish().map_err(stream_error)?;
        if self.rows != self.plan.rows {
            return Err(stream_error("stream ended before its declared row count"));
        }
        self.sealed = true;
        let kernel = &self.module.kernel;
        let def = &self.entry.program[&self.name];
        let Body::Chart(plot) = &def.body else {
            unreachable!("stream retains its checked chart")
        };
        let mut input = self.input_metadata.take().unwrap_or_default();
        input["format"] = json!("Arrow IPC stream");
        input["rows"] = json!(self.rows);
        input["bytes"] = json!(self.ipc_bytes);
        input["batches"] = json!(self.batches);
        if let Some(hash) = self.digest.take() {
            input["ipc_sha256"] = json!(format!("{:x}", hash.finalize()));
        }
        let chart = chart_shell(plot, &Table::default(), Vec::new());
        let mesh = render_job(&self.plan)
            .ok_or_else(|| stream_error("missing resident rendering plan"))?;
        let execution = json!({
            "name":self.name,"id":self.entry.report.facts[&self.name].id,"target":"WebGPU compute",
            "cache":{"program":self.program_reused,"module":self.module_reused,"input":false},
            "precision":kernel.precision,"rows":self.rows,"retained":self.rows,"input":input,
            "dropped":0,"groups":[],"proved":[],"kernel":kernel.id,"stage":kernel.stage,
            "plan":self.plan,"operations":{"filter":plot.marks.iter().any(|m|m.when.is_some()),
            "summary":plot.summary,"missing":plot.missing}
        });
        Ok(json!({
            "chart": chart, "execution": execution, "mesh": mesh,
            "module":[self.module.bytes.as_ptr() as usize,self.module.bytes.len()]
        }))
    }
}
