//! Build a portable, offline chart from a checked slice of the program.
use super::{io_error, plot::Input, targets::Unit};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{borrow::Cow, collections::BTreeSet, env, fs, path::PathBuf};
use viz_lang_compiler::*;

/// The distributed CLI carries the browser runtime. Building the bootstrap
/// and refreshing this image are publisher tasks, never export-time tasks.
fn runtime() -> VizResult<Cow<'static, [u8]>> {
    let bytes = if let Some(path) = env::var_os("VIZ_WASM") {
        let override_bytes = fs::read(path).map_err(io_error)?;
        wasmparser::Validator::new()
            .validate_all(&override_bytes)
            .map_err(|e| Diagnostic::new("E_WASM", e.to_string()))?;
        Cow::Owned(override_bytes)
    } else {
        Cow::Borrowed(&include_bytes!("../docs/viz.wasm")[..])
    };
    check_runtime(&bytes)?;
    Ok(bytes)
}

// The marker detects mixed builds. It does not authenticate an override,
// which must come from the same trusted source as the CLI.
fn check_runtime(bytes: &[u8]) -> VizResult<()> {
    let mut found = None;
    let mut exports = BTreeSet::new();
    let malformed = |e: wasmparser::BinaryReaderError| Diagnostic::new("E_WASM", e.to_string());
    for payload in wasmparser::Parser::new(0).parse_all(bytes) {
        match payload.map_err(malformed)? {
            wasmparser::Payload::CustomSection(section) if section.name() == "viz-lang.runtime" => {
                if found.replace(section.data()).is_some() {
                    return Err(Diagnostic::new(
                        "E_WEB_RUNTIME",
                        "Multiple browser runtime identities",
                    ));
                }
            }
            wasmparser::Payload::ExportSection(section) => {
                for item in section {
                    let export = item.map_err(malformed)?;
                    exports.insert(export.name);
                }
            }
            _ => {}
        }
    }
    if found != Some(viz_runtime::BROWSER_RUNTIME_ID.as_bytes())
        || !["memory", "execute", "response_len"]
            .iter()
            .all(|name| exports.contains(*name))
    {
        return Err(Diagnostic::new(
            "E_WEB_RUNTIME",
            "The browser runtime and this viz executable differ",
        )
        .details(json!({"expected":viz_runtime::BROWSER_RUNTIME_ID,
                "found":found.filter(|v|v.len()==64).and_then(|v|std::str::from_utf8(v).ok())}))
        .hint("Use the matching distribution or set VIZ_WASM to the matching trusted runtime."));
    }
    Ok(())
}

fn bundle(payload: &Value, wasm: &[u8]) -> VizResult<String> {
    let mut js = String::new();
    for file in [
        include_str!("../viz/web/engine.js"),
        include_str!("../viz/web/stream.js"),
        include_str!("../viz/web/compact.js"),
        include_str!("../viz/web/histogram-chart.js"),
        include_str!("../viz/web/palettes.js"),
        include_str!("../viz/web/dot-motion.js"),
        include_str!("../viz/web/interaction.js"),
        include_str!("../viz/web/view.js"),
        include_str!("../viz/web/playback.js"),
        include_str!("../viz/web/export.js"),
    ] {
        for line in file.lines().filter(|l| !l.starts_with("import ")) {
            js.push_str(line.strip_prefix("export ").unwrap_or(line));
            js.push('\n');
        }
    }
    // Only a base64 alphabet can reach this script element from user input.
    let packet = serde_json::to_vec(payload).map_err(super::json_error)?;
    if packet.len() > 32 * 1024 * 1024 {
        return Err(Diagnostic::new(
            "E_LIMIT",
            "browser bundle payload exceeds 32 MiB",
        ));
    }
    let js = js
        .replace("/*PAYLOAD*/", &STANDARD.encode(packet))
        .replace("/*WASM*/", &STANDARD.encode(wasm));
    Ok(include_str!("../viz/web/export.html")
        .replace("/*BASE*/", include_str!("../viz/web/base.css"))
        .replace("/*BUNDLE*/", &js))
}

pub fn export(file: &str, name: &str, data: &str, dest: &str) -> VizResult<Value> {
    if (file == "-" && data == "-") || file == dest || data == dest {
        return Err(Diagnostic::new(
            "E_USAGE",
            "choose distinct inputs and an HTML output path",
        ));
    }
    export_unit(Unit::load(file)?, name, data, dest)
}

pub fn export_unit(unit: Unit, name: &str, data: &str, dest: &str) -> VizResult<Value> {
    if data == dest {
        return Err(Diagnostic::new("E_USAGE", "output must differ from input"));
    }

    let raw = Input::load(data)?;
    let def = unit
        .program
        .get(name)
        .ok_or_else(|| Diagnostic::new("E_UNKNOWN", "no such chart").at(name))?;
    let frame = raw.frame(def)?;
    let count = frame.count;
    let categories = raw.categories();
    let table = frame.reference(def)?;
    viz_runtime::bind_table(&unit.program, name, &table, categories.clone())?.layout(960., 560.)?;
    let mut used = BTreeSet::new();
    let mut pending = vec![name];
    while let Some(n) = pending.pop() {
        if used.insert(n) {
            pending.extend(unit.report.facts[n].calls.iter().map(String::as_str));
        }
    }
    let program = unit
        .program
        .iter()
        .filter(|(n, _)| used.contains(n.as_str()))
        .map(|(n, d)| (n.clone(), d.clone()))
        .collect();
    let source = render(&program);
    if parse(&source)? != program {
        return Err(
            Diagnostic::new("E_ROUNDTRIP", "chart did not survive canonical rendering").at(name),
        );
    }
    let id = &unit.report.facts[name].id;
    let mut packet = json!({"source":source,"name":name,"categories":categories,
        "id":id,"build":{"revision":unit.revision,"cache":unit.cache_status(),"checker":&*CHECKER,"data":raw.identity(&categories)}});
    match raw {
        Input::Json(d) => packet["rows"] = Value::Array(d.rows),
        Input::Arrow(bytes) => packet["ipc"] = Value::String(STANDARD.encode(bytes)),
    }
    let target = match unit.kernel(name) {
        Ok((kernel, receipt)) => {
            let binary = unit.module(&kernel)?;
            packet["gpu_module"] = Value::String(STANDARD.encode(&binary));
            packet["kernel"] = json!(&kernel.wgsl);
            packet["receipt"] = json!(receipt);
            packet["abi"] = json!(kernel.abi());
            packet["build"]["module_hash"] = json!(hash(&binary));
            "wasm32-webgpu"
        }
        Err(e)
            if matches!(
                e.code.as_str(),
                "E_GPU_SUBSET" | "E_GPU_PRECISION" | "E_GPU_LIMIT"
            ) =>
        {
            "wasm32"
        }
        Err(e) => return Err(e),
    };
    let html = bundle(&packet, &runtime()?)?;
    let path = PathBuf::from(dest);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io_error)?;
    }
    fs::write(path, html.as_bytes()).map_err(io_error)?;
    Ok(
        json!({"name":name,"output":dest,"id":id,"bytes":html.len(),"rows":count,
        "target":target,"runtime_id":viz_runtime::BROWSER_RUNTIME_ID,"proved":packet["receipt"]["proved"].as_object().map(|m|m.keys().collect::<Vec<_>>()).unwrap_or_default()}),
    )
}

/// A local interchange file. Only the requested chart's dependency closure
/// leaves the store, with data supplied explicitly by the caller.
pub fn studio(snapshot: &viz_lang::Snapshot, name: &str, data: &str) -> VizResult<Value> {
    let program = stdlib::closure(&snapshot.program, name)?;
    let def = &program[name];
    if !matches!(def.body, Body::Chart(_)) {
        return Err(Diagnostic::new("E_CHART", "Studio expects a chart").at(name));
    }
    let raw = Input::load(data)?;
    let categories = raw.categories();
    let frame = raw.frame(def)?;
    let table = frame.reference(def)?;
    viz_runtime::bind_table(&program, name, &table, categories.clone())?.layout(960., 560.)?;
    let source = render(&program);
    if parse(&source)? != program || snapshot.checker != *CHECKER {
        return Err(
            Diagnostic::new("E_STALE", "refresh this snapshot with the current compiler").at(name),
        );
    }
    let outside_callers: std::collections::BTreeMap<_, _> = program
        .keys()
        .filter_map(|n| {
            let count = snapshot
                .callers(n, true)
                .iter()
                .filter(|c| !program.contains_key(*c))
                .count();
            (count > 0).then_some((n, count))
        })
        .collect();
    let data_id = raw.identity(&categories);
    let mut packet = json!({
        "outside_callers":outside_callers,
        "format":"viz-studio-1","source":source,"name":name,"revision":snapshot.revision,
        "id":snapshot.facts[name].id,"checker":snapshot.checker,
        "rules":snapshot.chart_rules_id(name),"data_id":data_id
    });
    if let Some(review) = viz_lang::fixture_review(
        &snapshot.rules,
        name,
        &data_id,
        matches!(&raw, Input::Json(_)),
    ) {
        packet["fixture_review_json"] =
            Value::String(serde_json::to_string(&review).map_err(super::json_error)?);
    }
    match raw {
        // Preserve the exact byte representation used by Input::identity.
        // Browser JSON numbers can spell 1.0 as 1 after parsing.
        Input::Json(d) => {
            packet["json"] = Value::String(
                serde_json::to_string(&("viz-lang-data-1", &d.rows, &categories))
                    .map_err(super::json_error)?,
            )
        }
        Input::Arrow(bytes) => packet["ipc"] = Value::String(STANDARD.encode(bytes)),
    }
    Ok(packet)
}
