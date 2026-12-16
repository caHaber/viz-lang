//! Fast installed-tool checks. Every invocation reconstructs a checked
//! checkpoint so cached user work cannot supply the evidence in this report.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use viz_lang_compiler::{
    Body, CHECKER, Checkpoint, Diagnostic, VizResult, gpu_kernel, hash, parse, run, stdlib, verify,
    visual_graph,
};
use wasmparser::Validator;

fn failure(message: &str) -> Diagnostic {
    Diagnostic::new("E_STD_TEST", message)
}

fn module(bytes: &[u8], name: &str) -> VizResult<Value> {
    Validator::new()
        .validate_all(bytes)
        .map_err(|e| failure(&e.to_string()).at(name))?;
    Ok(json!({"sha256":format!("{:x}",Sha256::digest(bytes)),"bytes":bytes.len()}))
}

/// Validate the bundled standard library without opening a project, launching
/// a solver, dispatching WGSL or importing a Wasm execution engine.
pub fn test(details: bool) -> VizResult<Value> {
    let checkpoint = Checkpoint::check(stdlib::program()?, &(), None)?;
    let checked = checkpoint.resolution();
    let program = &checked.program;
    let facts = &checked.report.facts;
    let mut records = serde_json::Map::new();
    let (mut charts, mut scalars, mut launches) = (0, 0, 0);
    for (name, definition) in program {
        let id = &facts[name].id;
        let mut entry = json!({"id":id,"kind":definition.kind()});
        let chart = matches!(definition.body, Body::Chart(_));
        if chart {
            let graph = visual_graph(program, facts, name)?;
            if graph.root != *id {
                return Err(failure("unexpected graph root").at(name));
            }
            entry["graph"] = json!({"root":graph.root,"nodes":graph.nodes.len()});
            charts += 1;
        } else {
            entry["wasm"] = module(&checkpoint.scalar_wasm(name)?, name)?;
            scalars += 1;
        }
        if chart || matches!(definition.body, Body::Kernel(_)) {
            match gpu_kernel(program, facts, name) {
                Ok(kernel) => {
                    if kernel.chart_id != *id {
                        return Err(failure("unexpected WebGPU root").at(name));
                    }
                    entry["webgpu"] = json!({
                        "stage":kernel.stage,
                        "wgsl_sha256":format!("{:x}",Sha256::digest(kernel.wgsl.as_bytes())),
                        "wasm":module(&kernel.wasm()?,name)?,
                    });
                    launches += 1;
                }
                Err(error) if chart && error.code == "E_GPU_PRECISION" => {
                    entry["webgpu"] = json!({"unavailable":error.code});
                }
                Err(error) => return Err(error),
            }
        }
        records.insert(name.clone(), entry);
    }

    // Exercise the checked histogram convention, especially the closed upper
    // boundary. An invalid call must fail independently of a successful run.
    for (x, n, expected) in [(0., 4., 0.), (0.5, 16., 8.), (1., 128., 127.)] {
        let got = run(program, "linked_bin", vec![json!(x), json!(n)])?;
        if got.as_f64() != Some(expected) {
            return Err(failure("incorrect histogram boundary").at("linked_bin"));
        }
    }
    let mut rejected = program.clone();
    rejected.extend(parse(
        "pub fn invalid_std_probe() -> f64 { linked_bin(true, 8.0) }",
    )?);
    if !matches!(verify(&rejected),Err(error) if error.code=="E_TYPE") {
        return Err(failure(
            "invalid call did not produce the expected type error",
        ));
    }
    let mut report = json!({
        "format":"viz-lang:std-test@1",
        "checker":&*CHECKER,
        "modules":stdlib::MODULES.len(),
        "definitions":records.len(),
        "charts":charts,
        "scalar_wasm":scalars,
        "webgpu_launch":launches,
        "bin_cases":3,
        "rejected":"E_TYPE",
        "execution":{"interpreter":true,"solver":false,"wasm":false,"webgpu":false},
        "manifest_sha256":hash(&records),
    });
    if details {
        report["manifest"] = Value::Object(records);
    }
    Ok(report)
}
