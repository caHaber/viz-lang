//! Linear memory ABI. Buffers are owned by this module. No raw pointer is
//! dereferenced by Rust. JavaScript copies the output before the next call.
use crate::*;
use serde_json::json;
use std::cell::RefCell;

#[derive(Default)]
struct Exchange {
    input: Vec<u8>,
    metadata: Vec<u8>,
    scene: Scene,
    words: Vec<u32>,
    cpu: Vec<u8>,
    blocks: std::collections::BTreeMap<u32, prepare::Dense>,
    streams: std::collections::BTreeMap<u32, Vec<u8>>,
    next: u32,
}
thread_local! {static BUFFERS:RefCell<Exchange>=RefCell::default();}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Analyze {
        source: String,
    },
    Catalog,
    Planet,
    Orbit {
        day: f64,
        elements: Option<orbit::OrbitElements>,
        path: Option<usize>,
    },
    LinkLayout {
        width: f32,
        height: f32,
    },
    Sphere {
        points: Vec<[f64; 2]>,
    },
    DecodeGltf {
        ipc: u32,
    },
    Fields {
        source: String,
        name: String,
    },
    Preview {
        source: String,
        name: String,
        fields: Vec<viz_lang_compiler::editor::FieldEdit>,
    },
    Emit {
        source: String,
        name: String,
        target: String,
        #[serde(default)]
        receipts: Vec<viz_lang_compiler::Receipt>,
    },
    Compile {
        source: String,
        name: String,
        gpu: bool,
        receipts: Vec<viz_lang_compiler::Receipt>,
    },
    Inspect {
        ipc: u32,
    },
    Graph {
        source: String,
        name: String,
    },
    Match {
        request: Value,
    },
    Finish {
        source: String,
        name: String,
        labels: Vec<String>,
        counts: Vec<usize>,
    },
    Prepare {
        ipc: Option<u32>,
        block: Option<prepare::Block>,
        data: prepare::Dataset,
        receipts: Vec<viz_lang_compiler::Receipt>,
        dispatch: bool,
        #[serde(default)]
        retain: bool,
    },
    Layout {
        ranges: Option<[[f64; 2]; 3]>,
        chart: Chart,
        width: f32,
        height: f32,
    },
}

#[unsafe(no_mangle)]
pub extern "C" fn reserve(n: usize) -> usize {
    BUFFERS.with_borrow_mut(|b| {
        b.input.resize(n, 0);
        b.input.as_mut_ptr() as usize
    })
}

fn compute(b: &mut Exchange) -> VizResult<Value> {
    let request: Request = serde_json::from_slice(&b.input)
        .map_err(|e| Diagnostic::new("E_REQUEST", e.to_string()))?;
    match request {
        Request::LinkLayout { width, height } => {
            Ok(json!(viz_lang_compiler::link_layout(width, height)?))
        }
        Request::Planet => Ok(
            json!({"wgsl":viz_lang_compiler::PLANET_WGSL,"uniform_bytes":160,"texture_coordinates":"longitude east, latitude north","frame":"right handed, +Z north"}),
        ),
        Request::Orbit {
            day,
            elements,
            path,
        } => {
            let bad = |e: orbit::OrbitError| Diagnostic::new("E_ORBIT", e.to_string());
            let orbit = if let Some(e) = elements {
                orbit::Orbit::new(e).map_err(bad)?
            } else {
                orbit::Orbit::moon()
            };
            let state = orbit.sample(day).map_err(bad)?;
            let mut v = json!(state);
            if let Some(n) = path {
                v["path"] = json!(orbit.sample_path(n).map_err(bad)?);
                v["elements"] = json!(orbit.elements());
            }
            Ok(v)
        }
        Request::Catalog => viz_lang_compiler::stdlib::catalog(),
        Request::Sphere { points } => {
            if points.len() > 1_048_576 {
                return Err(Diagnostic::new("E_LIMIT", "too many coordinates"));
            }
            let vectors = points
                .into_iter()
                .map(|[lon_deg, lat_deg]| {
                    coordinates::lon_lat_to_unit_sphere(coordinates::LonLat { lon_deg, lat_deg })
                })
                .collect::<VizResult<Vec<_>>>()?;
            Ok(json!(vectors))
        }
        Request::DecodeGltf { ipc } => {
            let bytes = b
                .streams
                .get(&ipc)
                .ok_or_else(|| Diagnostic::new("E_GLTF", "unknown mesh stream"))?;
            Ok(json!(gltf::decode(bytes)?))
        }
        Request::Fields { source, name } => {
            let (entry, _) = session::checked(&source)?;
            Ok(json!(viz_lang_compiler::editor::fields(
                &entry.program,
                &entry.report.facts,
                &name
            )?))
        }
        Request::Preview {
            source,
            name,
            fields,
        } => {
            let (base, _) = session::checked(&source)?;
            let p =
                viz_lang_compiler::editor::edit(&base.program, &base.report.facts, &name, &fields)?;
            let candidate = viz_lang_compiler::render(&p);
            let (new, _) = session::checked(&candidate)?;
            if new.program != p {
                return Err(Diagnostic::new(
                    "E_PROJECTION",
                    "edit cannot round-trip through source",
                )
                .at(&name));
            }
            let before = viz_lang_compiler::visual_graph(&base.program, &base.report.facts, &name)?;
            let after = viz_lang_compiler::visual_graph(&p, &new.report.facts, &name)?;
            let changes = viz_lang_compiler::classify_changes(&before, &after)
                .into_iter()
                .filter(|c| c.change != viz_lang_compiler::ChangeKind::Unchanged)
                .collect::<Vec<_>>();
            let affected = new
                .report
                .facts
                .iter()
                .filter_map(|(n, f)| (f.id != base.report.facts[n].id).then_some(n))
                .collect::<Vec<_>>();
            Ok(
                json!({"name":name,"source":candidate,"before":before.root,"after":after.root,
                "changes":changes,"affected":affected,"fields":viz_lang_compiler::editor::fields(&p,&new.report.facts,&name)?,
                "calls":new.report.facts[&name].calls,"laws":new.report.laws}),
            )
        }
        Request::Analyze { source } => {
            let (entry, reused) = session::checked(&source)?;
            let p = &entry.program;
            let report = &entry.report;
            let definitions:std::collections::BTreeMap<_,_>=p.iter().map(|(n,d)|{
                let fact=&report.facts[n];
                (n,json!({"id":fact.id,"kind":d.kind(),"public":d.public,"signature":fact.signature,
                    "calls":fact.calls,"needs":d.needs,"parameters":d.params,"returns":d.ret,
                    "requires":d.requires.len(),"ensures":d.ensures.len()}))
            }).collect();
            Ok(
                json!({"checker":&*viz_lang_compiler::CHECKER,"definitions":definitions,
                "canonical":viz_lang_compiler::render(p),"laws":report.laws,"cache_hit":reused,
                "checked":if reused{&[][..]}else{report.checked.as_slice()},"reused_types":if reused{p.len()}else{report.reused.len()},
                "checks":["types","effects","bounded_laws"],"solver":"external"}),
            )
        }
        Request::Emit {
            source,
            name,
            target,
            receipts,
        } => {
            let (entry, reused) = session::checked(&source)?;
            let def = entry
                .program
                .get(&name)
                .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such definition").at(&name))?;
            let mut result = json!({"name":name,"id":entry.report.facts[&name].id,
                "cache":{"program":reused},"parameters":def.params,"returns":def.ret});
            let gpu = match target.as_str() {
                "auto" => matches!(def.body, Body::Chart(_)),
                "webgpu" => true,
                "wasm" => false,
                _ => return Err(Diagnostic::new("E_TARGET", "expected auto, wasm or webgpu")),
            };
            if gpu {
                let (compiled, hit) = entry.module(&name)?;
                let k = &compiled.kernel;
                let proof = receipts
                    .iter()
                    .find(|r| k.accepts(&entry.program, &entry.report.facts, r));
                result["target"] = json!("webgpu");
                result["wgsl"] = json!(k.wgsl);
                result["abi"] = json!(k.abi());
                result["proof_required"] = json!(k.obligations);
                result["dispatch_eligible"] = json!(proof.is_some() || k.obligations.is_empty());
                result["cache"]["module"] = json!(hit);
                result["binary"] = json!([compiled.bytes.as_ptr() as usize, compiled.bytes.len()]);
            } else {
                b.cpu = viz_lang_compiler::emit_scalar_wasm(
                    &entry.program,
                    std::slice::from_ref(&name),
                )?;
                result["target"] = json!("wasm");
                result["binary"] = json!([b.cpu.as_ptr() as usize, b.cpu.len()]);
            }
            Ok(result)
        }
        Request::Compile {
            source,
            name,
            gpu,
            receipts,
        } => {
            use viz_lang_compiler::emit_scalar_wasm;
            let (entry, _) = session::checked(&source)?;
            let p = &entry.program;
            let report = &entry.report;
            let def = p
                .get(&name)
                .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such function").at(&name))?;
            if gpu && !matches!(def.body, Body::Kernel(_)) {
                return Err(Diagnostic::new(
                    "E_KERNEL",
                    "GPU column mapping expects a declared kernel",
                )
                .at(&name));
            }
            b.cpu = emit_scalar_wasm(p, std::slice::from_ref(&name))?;
            let mut meta = json!({"name":name,"id":report.facts[&name].id,"parameters":def.params,
                                 "result":def.ret,"cpu":[b.cpu.as_ptr() as usize,b.cpu.len()]});
            if gpu {
                let (compiled, _) = entry.module(&name)?;
                let k = &compiled.kernel;
                let proof = receipts.iter().find(|r| k.accepts(p, &report.facts, r));
                meta["abi"] = json!(k.abi());
                meta["proof"] = json!(proof);
                if k.obligations.is_empty() || proof.is_some() {
                    meta["module"] =
                        json!([compiled.bytes.as_ptr() as usize, compiled.bytes.len()]);
                }
            }
            Ok(meta)
        }
        Request::Inspect { ipc } => input::inspect_arrow(
            b.streams
                .get(&ipc)
                .ok_or_else(|| Diagnostic::new("E_ARROW", "unknown stream"))?,
        ),
        Request::Graph { source, name } => {
            let (entry, _) = session::checked(&source)?;
            Ok(json!(viz_lang_compiler::visual_graph(
                &entry.program,
                &entry.report.facts,
                &name
            )?))
        }
        Request::Match { request } => matching::match_data(&request),
        Request::Finish {
            source,
            name,
            labels,
            counts,
        } => prepare::finish(&source, &name, labels, counts, &b.words),
        Request::Prepare {
            ipc,
            block,
            data,
            receipts,
            dispatch,
            retain,
        } => prepare::prepare(
            data,
            &receipts,
            dispatch,
            ipc.map(|id| {
                b.streams
                    .get(&id)
                    .map(Vec::as_slice)
                    .ok_or_else(|| Diagnostic::new("E_ARROW", "unknown stream"))
            })
            .transpose()?,
            &mut b.words,
            retain,
            block
                .map(|desc| {
                    let dense = b.blocks.get_mut(&desc.id).ok_or_else(|| {
                        Diagnostic::new("E_DENSE", "unknown or closed dense input")
                    })?;
                    Ok::<_, Diagnostic>((desc, dense))
                })
                .transpose()?,
        ),
        Request::Layout {
            ranges,
            chart,
            width,
            height,
        } => {
            b.scene = if let Some(r) = ranges {
                if chart.kind.spatial() {
                    space::axes_only(&chart, r)
                } else {
                    trace_axes::axes(&chart, width, height, r)
                }
            } else {
                chart.layout(width, height)?
            };
            let buffer = |v: &[f32]| json!([v.as_ptr() as usize, v.len()]);
            Ok(
                json!({"scene":b.scene,"triangles":buffer(&b.scene.triangles),"lines":buffer(&b.scene.lines),"dots":buffer(&b.scene.dots)}),
            )
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn execute() -> usize {
    BUFFERS.with_borrow_mut(|b| {
        let result = match compute(b) {
            Ok(v) => json!({"ok":v}),
            Err(e) => json!({"error":e}),
        };
        b.metadata = serde_json::to_vec(&result).unwrap();
        b.metadata.as_ptr() as usize
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn response_len() -> usize {
    BUFFERS.with_borrow(|b| b.metadata.len())
}

// Stream handles keep concurrent async GPU submissions independent. A caller
// writes directly to the returned range before making any other Wasm call.
const IPC_LIMIT: usize = 128 * 1024 * 1024;
#[unsafe(no_mangle)]
pub extern "C" fn ipc_open() -> u32 {
    BUFFERS.with_borrow_mut(|b| {
        if b.streams.len() >= 32 {
            return 0;
        }
        b.next = b.next.wrapping_add(1).max(1);
        b.streams.insert(b.next, Vec::new());
        b.next
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn ipc_append(id: u32, n: usize) -> usize {
    BUFFERS.with_borrow_mut(|b| {
        if n.saturating_add(b.streams.values().map(Vec::len).sum()) > IPC_LIMIT {
            return 0;
        }
        let Some(bytes) = b.streams.get_mut(&id) else {
            return 0;
        };
        let pos = bytes.len();
        if bytes.try_reserve(n).is_err() {
            return 0;
        }
        bytes.resize(pos + n, 0);
        bytes[pos..].as_mut_ptr() as usize
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn ipc_close(id: u32) {
    BUFFERS.with_borrow_mut(|b| {
        b.streams.remove(&id);
    });
}
#[unsafe(no_mangle)]
pub extern "C" fn result_words(n: usize) -> usize {
    BUFFERS.with_borrow_mut(|b| {
        if n > viz_lang_compiler::webgpu::MAX_PAIRS * 16 * 4 {
            return 0;
        }
        b.words.resize(n, 0);
        b.words.as_mut_ptr() as usize
    })
}

/// Dense rows are copied once into stable Wasm-owned typed storage. A
/// separate handle per table keeps overlapping requests independent.
#[unsafe(no_mangle)]
pub extern "C" fn dense_open(n: usize) -> u32 {
    BUFFERS.with_borrow_mut(|b| {
        let total = b.blocks.values().map(|v| v.words.len()).sum::<usize>();
        if n == 0 || b.blocks.len() >= 32 || total.saturating_add(n) > IPC_LIMIT / 4 {
            return 0;
        }
        let mut block = prepare::Dense::default();
        if block.words.try_reserve_exact(n).is_err() {
            return 0;
        }
        block.words.resize(n, 0);
        b.next = b.next.wrapping_add(1).max(1);
        b.blocks.insert(b.next, block);
        b.next
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn dense_ptr(id: u32) -> usize {
    BUFFERS.with_borrow_mut(|b| {
        b.blocks
            .get_mut(&id)
            .map(|x| x.words.as_mut_ptr() as usize)
            .unwrap_or(0)
    })
}
#[unsafe(no_mangle)]
pub extern "C" fn dense_close(id: u32) {
    BUFFERS.with_borrow_mut(|b| {
        b.blocks.remove(&id);
    })
}
