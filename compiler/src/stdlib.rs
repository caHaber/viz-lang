//! Definition-level linking. Every imported chart and its transitive closure
//! uses the ordinary parser, checker, graph, policy and target compiler.
use crate::*;

pub const MODULES: [(&str, &str); 4] = [
    ("stats", include_str!("../std/stats.viz")),
    ("viz", include_str!("../std/viz.viz")),
    ("geometry", include_str!("../std/geometry.viz")),
    ("charts", include_str!("../std/charts.viz")),
];

fn module_program(module: &str) -> VizResult<Program> {
    let (_, source) = MODULES.iter().find(|(m, _)| m == &module).ok_or_else(|| {
        Diagnostic::new(
            "E_IMPORT",
            format!("unknown standard library module std::{module}"),
        )
    })?;
    parse(source)
}

pub fn linked(module: &str, name: &str) -> VizResult<Program> {
    let p = module_program(module)?;
    // Dependencies imported by charts belong to their own namespace.
    if module == "charts"
        && !p
            .get(name)
            .is_some_and(|d| matches!(d.body, Body::Chart(_)))
    {
        return Err(Diagnostic::new(
            "E_IMPORT",
            format!("unknown standard chart std::{module}::{name}"),
        ));
    }
    closure(&p, name)
}

pub fn closure(p: &Program, name: &str) -> VizResult<Program> {
    let mut todo = vec![name.to_owned()];
    let mut linked = Program::new();
    while let Some(n) = todo.pop() {
        if linked.contains_key(&n) {
            continue;
        }
        let d = p
            .get(&n)
            .ok_or_else(|| Diagnostic::new("E_IMPORT", format!("unknown definition {n}")))?;
        todo.extend(d.calls());
        linked.insert(n, d.clone());
    }
    Ok(linked)
}

pub fn resolve(module: &str, name: &str) -> VizResult<Def> {
    Ok(linked(module, name)?
        .remove(name)
        .expect("requested definition was linked"))
}

pub fn program() -> VizResult<Program> {
    let mut p = Program::new();
    for (name, _) in MODULES {
        for (n, d) in module_program(name)? {
            if let Some(other) = p.insert(n.clone(), d.clone())
                && other != d
            {
                return Err(Diagnostic::new(
                    "E_IMPORT",
                    format!("conflicting standard definitions of {n}"),
                ));
            }
        }
    }
    Ok(p)
}

pub fn catalog() -> VizResult<serde_json::Value> {
    use serde_json::json;
    let p = program()?;
    let report = verify(&p)?;
    let mut entries = Vec::new();
    for (module, _) in MODULES {
        for (n, d) in module_program(module)? {
            if module == "charts" && !matches!(d.body, Body::Chart(_)) {
                continue;
            }
            let mut targets = vec!["rust", "wasm"];
            if gpu_kernel(&p, &report.facts, &n).is_ok() {
                targets.push("webgpu");
            }
            let fact = &report.facts[&n];
            let mut entry = json!({"name":n,"module":module,"import":format!("use std::{module}::{n};"),"signature":d.signature(),
                "kind":d.kind(),"source":render_def(&d),"linked_source":render(&closure(&p,&n)?),"id":fact.id,"calls":fact.calls,
                "requires":d.requires.len(),"ensures":d.ensures.len(),"targets":targets});
            if let Body::Chart(plot) = &d.body {
                entry["mark"] = json!(plot.kind);
                entry["performance"] = json!(plot.performance);
                entry["fields"] = json!(editor::fields(&p, &report.facts, &n)?);
            }
            entries.push(entry);
        }
    }
    Ok(
        json!({"definitions":entries,"webgpu":{"abi":webgpu::HOST_MODULE,"workgroup":webgpu::WORKGROUP,
         "max_pairs":webgpu::MAX_PAIRS,"max_gpu_pairs":webgpu::MAX_GPU_PAIRS,"module_section":webgpu::DESCRIPTOR},
         "wasm":{"scalar":["i64","f64","bool"],"bool_encoding":"i32 0 or 1","failure":"trap"}}),
    )
}
