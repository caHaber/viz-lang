//! Installed support only. This report uses sealed compiler policy IDs and
//! generator metadata without opening a project or probing a solver/device.
use serde_json::{Value, json};
use viz_lang_compiler::{self as compiler, CHECKER, VizResult, webgpu};

pub fn report() -> VizResult<Value> {
    let generators = crate::native::inventory()?;
    let mut memory_cache = vec!["checked_program", "scalar_wasm", "webgpu_module"];
    if generators
        .iter()
        .any(|generator| generator["jit_supported"] == true)
    {
        memory_cache.push("native_jit");
    }
    if !generators.is_empty() {
        memory_cache.push("native_object");
    }
    Ok(json!({
        "format":"viz-lang:capabilities@1",
        "version":env!("CARGO_PKG_VERSION"),
        "checker":&*CHECKER,
        "native":{
            "host":{"arch":std::env::consts::ARCH,"os":std::env::consts::OS},
            "plan":"viz-lang:numeric-ir@1",
            "generators":generators,
        },
        "wasm":{
            "scalar":{
                "emit":true,"target":"wasm32","types":["i64","f64","bool"],
                "imports":[],"bool_encoding":"i32 0 or 1","failure":"trap",
            },
            "webgpu":{
                "wgsl":true,"launch_module":true,
                "module_section":webgpu::DESCRIPTOR,"workgroup":webgpu::WORKGROUP,
                "abi":webgpu::HOST_MODULE,"imports":[{"module":webgpu::HOST_MODULE,"name":"submit"}],
                "requirements":{
                    "compile":"checked_device_subset",
                    "dispatch":"compatible_device_and_proof_receipt_when_required",
                },
                "device_status":"unchecked","solver_status":"unchecked",
            },
        },
        "policies":{
            "std::compiler::gpu_lowering":compiler::gpu_lowering_policy_id()?,
            "std::compiler::numeric_guard":compiler::numeric_guard_policy_id()?,
            "std::compiler::numeric_class":compiler::numeric_class_policy_id()?,
        },
        "rendering":{"browser":"webgpu","native_device":"wgpu","browser_fallback":false},
        "session":{
            "protocol":"jsonl",
            "installed_library_test":true,
            "guarded_preview":true,
            "device":{
                "open":"explicit","target":"webgpu","stages":["map","project"],
                "residency":"session","automatic_readback":false,
                "actions":["open","upload","dispatch","wait","inspect","release","close"],
            },
            "memory_cache":memory_cache,
            "disk_cache":{
                "supported":true,"enabled_by_default":false,
                "option":"--cache-dir","scope":"scalar_wasm_only",
                "trust":"trusted_local_directory",
            },
        },
    }))
}
