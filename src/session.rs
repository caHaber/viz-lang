//! A bounded, process-local JSON lines interface for agents. Only successful
//! checks receive handles. A failed edit never replaces an accepted program.
mod device;
mod disk;
mod preview;

use super::{io_error, json_error};
use crate::native;
use base64::{Engine, engine::general_purpose::STANDARD};
use disk::DiskCache;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    io::{self, BufRead, Read, Write},
    path::Path,
    rc::Rc,
};
use viz_lang_compiler::{self as compiler, CHECKER, Diagnostic, VizResult, hash, prove};
use viz_runtime::session::{self, Module, ProgramEntry};

const MAX_LINE: usize = 4 * 1024 * 1024;
const PROGRAMS: usize = 8;
const ARTIFACTS: usize = 24;
const CACHE_BYTES: usize = 8 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Capabilities {},
    Device {
        request: device::DeviceRequest,
    },
    TestStd {
        #[serde(default)]
        details: bool,
    },
    Check {
        source: String,
        #[serde(default)]
        canonical: bool,
    },
    Preview {
        program: String,
        name: String,
        changes: Vec<compiler::editor::FieldEdit>,
    },
    ReviewArrow {
        #[serde(deserialize_with = "viz_runtime::arrow_revision::deserialize_arrow_snapshot")]
        before: viz_runtime::arrow_revision::ArrowSnapshotInput,
        #[serde(deserialize_with = "viz_runtime::arrow_revision::deserialize_arrow_snapshot")]
        after: viz_runtime::arrow_revision::ArrowSnapshotInput,
        #[serde(
            default,
            deserialize_with = "viz_runtime::arrow_revision::deserialize_review_key"
        )]
        key: Option<String>,
    },
    AlignTime {
        program: String,
        request: viz_runtime::time_alignment::TimeAlignmentRequest,
    },
    ReviewData {
        before: viz_runtime::data_revision::SnapshotInput,
        after: viz_runtime::data_revision::SnapshotInput,
    },
    Run {
        program: String,
        name: String,
        args: Vec<Value>,
    },
    Fields {
        program: String,
        name: String,
    },
    Jit {
        program: String,
        name: String,
        backend: native::Backend,
        args: Vec<f64>,
    },
    Object {
        program: String,
        name: String,
        backend: native::Backend,
        target: String,
    },
    Ir {
        program: String,
        name: String,
        #[serde(default)]
        flow: bool,
        #[serde(default)]
        trace: bool,
        args: Option<Vec<f64>>,
    },
    Graph {
        program: String,
        name: String,
    },
    Flow {
        program: String,
        name: String,
        focus: Option<String>,
    },
    Compile {
        program: String,
        name: String,
        target: Target,
    },
}

#[derive(Clone, Copy, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Target {
    Wasm,
    Webgpu,
}

struct Accepted {
    id: String,
    entry: Rc<ProgramEntry>,
    proofs: prove::ProofReport,
}

#[derive(Clone)]
enum Artifact {
    Scalar(Rc<[u8]>),
    Gpu(Rc<Module>),
}
impl Artifact {
    fn bytes(&self) -> &[u8] {
        match self {
            Self::Scalar(bytes) => bytes,
            Self::Gpu(module) => &module.bytes,
        }
    }
    fn size(&self) -> usize {
        self.bytes().len()
            + match self {
                Self::Scalar(_) => 0,
                Self::Gpu(module) => module.kernel.wgsl.len(),
            }
    }
}

#[derive(Default)]
struct Session {
    programs: VecDeque<Rc<Accepted>>,
    native: native::Cache,
    device: device::DeviceSession,
    // This second cache allows unrelated source edits to reuse a closure.
    // It owns no solver receipts, inputs, queue state or live GPU resources.
    artifacts: VecDeque<(String, Artifact)>,
    disk: Option<DiskCache>,
}

// Only a proof established by this process can satisfy a new obligation.
// chart_gate rebuilds the key from the current solver, model and graph.
impl compiler::Evidence for Session {
    fn contains(&self, key: &str) -> VizResult<bool> {
        Ok(self
            .programs
            .iter()
            .any(|p| p.proofs.proved.values().any(|evidence| evidence.key == key)))
    }
}

impl Session {
    fn check(&mut self, source: &str, canonical: bool) -> VizResult<Value> {
        let previous = self.programs.iter().map(|p| Rc::clone(&p.entry)).collect();
        let (entry, hit) = session::check_against(source, &previous)?;
        if entry.program.is_empty() {
            return Err(Diagnostic::new("E_EMPTY", "no definitions"));
        }
        let facts = &entry.report.facts;
        // Never infer a solver proof from the incremental type-check cache.
        let proofs = prove::chart_gate(&entry.program, facts, self)?;
        let id = self.program_id(&entry);
        let defs: BTreeMap<_, _> = facts
            .iter()
            .map(|(k, f)| {
                (
                    k,
                    json!({
                        "id":f.id,"kind":entry.program[k].kind(),"signature":f.signature
                    }),
                )
            })
            .collect();
        let mut laws = entry.report.laws.clone();
        if hit {
            for law in laws.values_mut() {
                law.reused = true;
            }
        }
        let mut report = json!({"program":id,"checker":&*CHECKER,"definitions":defs,
            "cache":{"program":hit},"proofs":proofs,"laws":laws,
            "checked":if hit {&[][..]} else {entry.report.checked.as_slice()},
            "reused_types":if hit {entry.program.len()} else {entry.report.reused.len()}});
        // Keep exact boundaries for the next incremental parse.
        let text = entry.canonical();
        if canonical {
            report["canonical"] = json!(text);
        }
        self.remember(Accepted { id, entry, proofs });
        Ok(report)
    }

    fn program_id(&self, entry: &Rc<ProgramEntry>) -> String {
        self.programs
            .iter()
            .find(|p| Rc::ptr_eq(&p.entry, entry))
            .map(|p| p.id.clone())
            .unwrap_or_else(|| hash(&("viz-lang:session@1", &*CHECKER, &entry.program)))
    }

    fn remember(&mut self, accepted: Accepted) {
        self.programs.retain(|p| p.id != accepted.id);
        self.programs.truncate(PROGRAMS - 1);
        self.programs.push_front(Rc::new(accepted));
    }

    fn program_index(&self, id: &str) -> VizResult<usize> {
        self.programs
            .iter()
            .position(|program| program.id == id)
            .ok_or_else(|| {
                Diagnostic::new("E_SESSION", "No active program with this handle")
                    .hint("Check the source again in this session.")
            })
    }
    fn lookup(&mut self, id: &str) -> VizResult<Rc<Accepted>> {
        let i = self.program_index(id)?;
        let accepted = self
            .programs
            .remove(i)
            .expect("position belongs to this session");
        self.programs.push_front(Rc::clone(&accepted));
        Ok(accepted)
    }
    fn compile(&mut self, program: &str, name: &str, target: Target) -> VizResult<Value> {
        let accepted = self.lookup(program)?;
        let entry = &accepted.entry;
        let id = &entry
            .report
            .facts
            .get(name)
            .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such definition").at(name))?
            .id;
        // Semantic IDs alone omit names. Export names, helper order and the
        // named call sites are significant in the generated binary.
        let closure = compiler::stdlib::closure(&entry.program, name)?;
        let helpers = match target {
            Target::Webgpu => {
                let mut helpers = compiler::stdlib::device_reduction_helpers(&entry.program[name])?;
                helpers.insert(
                    "std::compiler::gpu_lowering".into(),
                    compiler::gpu_lowering_policy_id()?.to_owned(),
                );
                helpers
            }
            Target::Wasm => compiler::numeric_guard_dependency(&closure)?
                .into_iter()
                .map(|id| ("std::compiler::numeric_guard".into(), id.to_owned()))
                .collect(),
        };
        let key = hash(&(
            "viz-lang:session-artifact@1",
            helpers,
            &*CHECKER,
            compiler::webgpu::HOST_MODULE,
            target,
            name,
            id,
            &closure,
        ));
        let (artifact, layer) = if let Some(i) = self.artifacts.iter().position(|(k, _)| *k == key)
        {
            (self.artifacts.remove(i).unwrap().1, "memory")
        } else {
            match target {
                Target::Wasm => {
                    if let Some(bytes) = self
                        .disk
                        .as_ref()
                        .and_then(|disk| disk.load(&key, name, &closure))
                    {
                        (Artifact::Scalar(bytes.into()), "disk")
                    } else {
                        let (bytes, hit) = entry.scalar(name)?;
                        if let Some(disk) = &self.disk {
                            disk.store(&key, &bytes);
                        }
                        (
                            Artifact::Scalar(bytes),
                            if hit { "memory" } else { "compiled" },
                        )
                    }
                }
                Target::Webgpu => {
                    let (gpu, hit) = entry.module(name)?;
                    (Artifact::Gpu(gpu), if hit { "memory" } else { "compiled" })
                }
            }
        };
        let bytes = artifact.bytes();
        let mut result = json!({"name":name,"id":id,"program":program,"target":target,
            "cache":{"module":layer!="compiled","key":key},"module_hash":hash(&bytes),
            "bytes":bytes.len(),"binary":STANDARD.encode(bytes)});
        if self.disk.is_some() && matches!(target, Target::Wasm) {
            result["cache"]["layer"] = json!(layer);
        }
        if let Artifact::Gpu(module) = &artifact {
            let kernel = &module.kernel;
            let receipt = kernel.receipt(&entry.program, &entry.report.facts, &accepted.proofs)?;
            result["receipt"] = json!(receipt);
            result["abi"] = json!(kernel.abi());
            result["wgsl"] = json!(kernel.wgsl);
        }
        if artifact.size() <= CACHE_BYTES {
            while self.artifacts.len() >= ARTIFACTS
                || self.artifacts.iter().map(|(_, a)| a.size()).sum::<usize>() + artifact.size()
                    > CACHE_BYTES
            {
                self.artifacts.pop_back();
            }
            self.artifacts.push_front((key, artifact));
        }
        Ok(result)
    }
    fn reply(&mut self, line: &[u8]) -> VizResult<Value> {
        let req = serde_json::from_slice(line)
            .map_err(|e| Diagnostic::new("E_REQUEST", e.to_string()))?;
        match req {
            Request::Capabilities {} => crate::capabilities::report(),
            Request::Device { request } => {
                let accepted = request.program().map(|id| self.lookup(id)).transpose()?;
                self.device.execute(
                    request,
                    accepted.as_ref().map(|a| (a.entry.as_ref(), &a.proofs)),
                )
            }
            Request::TestStd { details } => crate::library_test::test(details),
            Request::Check { source, canonical } => self.check(&source, canonical),
            Request::Preview {
                program,
                name,
                changes,
            } => self.preview(&program, &name, &changes),
            Request::ReviewArrow { before, after, key } => Ok(json!(
                viz_runtime::arrow_revision::review_arrow_snapshots_with_key(
                    &before,
                    &after,
                    key.as_deref()
                )?
            )),
            Request::AlignTime { program, request } => {
                let accepted = self.lookup(&program)?;
                Ok(json!(viz_runtime::time_alignment::align_checked(
                    &accepted.entry,
                    &request
                )?))
            }
            Request::ReviewData { before, after } => Ok(json!(
                viz_runtime::data_revision::review_data(&before, &after)?
            )),
            Request::Run {
                program,
                name,
                args,
            } => {
                let entry = &self.lookup(&program)?.entry;
                let value = compiler::run(&entry.program, &name, args)?;
                Ok(
                    json!({"value":value,"id":entry.report.facts[&name].id,"execution":"interpreter"}),
                )
            }
            Request::Fields { program, name } => {
                let entry = &self.lookup(&program)?.entry;
                Ok(json!(compiler::editor::fields(
                    &entry.program,
                    &entry.report.facts,
                    &name
                )?))
            }
            Request::Jit {
                program,
                name,
                backend,
                args,
            } => {
                let accepted = self.lookup(&program)?;
                self.native.run(&accepted.entry, &name, backend, &args)
            }
            Request::Object {
                program,
                name,
                backend,
                target,
            } => {
                let accepted = self.lookup(&program)?;
                let (bytes, mut report) =
                    self.native
                        .object(&accepted.entry, &name, backend, &target)?;
                report["object_base64"] = json!(STANDARD.encode(bytes));
                Ok(report)
            }
            Request::Ir {
                program,
                name,
                flow,
                trace,
                args,
            } => {
                let entry = &self.lookup(&program)?.entry;
                let plan = entry.numeric_plan(&name)?;
                match (flow, trace, args) {
                    (false, false, None) => Ok(json!(plan)),
                    (true, false, None) => Ok(json!(viz_runtime::numeric_flow(&plan)?)),
                    (false, false, Some(values)) => Ok(json!(plan.evaluate(&values)?)),
                    (false, true, Some(values)) => Ok(json!(plan.trace(&values)?)),
                    _ => Err(Diagnostic::new(
                        "E_REQUEST",
                        "choose flow, or pass args for execution or a trace",
                    )),
                }
            }
            Request::Graph { program, name } => {
                let entry = &self.lookup(&program)?.entry;
                Ok(json!(compiler::visual_graph(
                    &entry.program,
                    &entry.report.facts,
                    &name
                )?))
            }
            Request::Flow {
                program,
                name,
                focus,
            } => {
                let entry = &self.lookup(&program)?.entry;
                let graph = compiler::visual_graph(&entry.program, &entry.report.facts, &name)?;
                Ok(json!(viz_runtime::graph_flow(&graph, focus.as_deref())?))
            }
            Request::Compile {
                program,
                name,
                target,
            } => self.compile(&program, &name, target),
        }
    }
}

pub fn serve(cache_dir: Option<&Path>) -> VizResult<String> {
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut state = Session {
        disk: cache_dir.map(DiskCache::open).transpose()?,
        ..Session::default()
    };
    let mut line = Vec::new();
    loop {
        line.clear();
        let size = input
            .by_ref()
            .take((MAX_LINE + 1) as u64)
            .read_until(b'\n', &mut line)
            .map_err(io_error)?;
        if size == 0 {
            break;
        }
        let reply = if size > MAX_LINE {
            if !line.ends_with(b"\n") {
                input.skip_until(b'\n').map_err(io_error)?;
            }
            Err(Diagnostic::new("E_LIMIT", "Session request exceeds 4 MiB"))
        } else {
            state.reply(&line)
        };
        let value = match reply {
            Ok(v) => json!({"ok":v}),
            Err(e) => json!({"error":e}),
        };
        serde_json::to_writer(&mut output, &value).map_err(json_error)?;
        output
            .write_all(b"\n")
            .and_then(|_| output.flush())
            .map_err(io_error)?;
    }
    Ok(String::new())
}
