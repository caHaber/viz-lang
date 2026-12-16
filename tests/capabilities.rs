use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};
use viz_lang_compiler::{CHECKER, gpu_lowering_policy_id, numeric_guard_policy_id, webgpu};

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let path = PathBuf::from("target").join(format!("capabilities-{}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn command(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_viz"));
        command
            .current_dir(&self.0)
            .env("PATH", "")
            .env("VIZ_Z3", "must-not-exist")
            .args(["--db", "never-opened/store.sqlite"]);
        command
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn capabilities_matches_session_and_needs_no_project_solver_or_device() {
    let scratch = Scratch::new();
    let output = scratch.command().arg("capabilities").output().unwrap();
    assert!(output.status.success(), "{:?}", output.stderr);
    assert!(output.stderr.is_empty());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["format"], "viz-lang:capabilities@1");
    assert_eq!(report["checker"], *CHECKER);
    assert_eq!(
        report["policies"]["std::compiler::gpu_lowering"],
        gpu_lowering_policy_id().unwrap()
    );
    assert_eq!(
        report["policies"]["std::compiler::numeric_guard"],
        numeric_guard_policy_id().unwrap()
    );
    assert_eq!(report["wasm"]["scalar"]["imports"], json!([]));
    assert_eq!(report["wasm"]["scalar"]["failure"], "trap");
    assert_eq!(report["wasm"]["webgpu"]["abi"], webgpu::HOST_MODULE);
    assert_eq!(
        report["wasm"]["webgpu"]["imports"],
        json!([{"module":webgpu::HOST_MODULE,"name":"submit"}])
    );
    assert_eq!(report["wasm"]["webgpu"]["device_status"], "unchecked");
    assert_eq!(report["wasm"]["webgpu"]["solver_status"], "unchecked");
    assert_eq!(report["rendering"]["browser"], "webgpu");
    assert_eq!(report["rendering"]["browser_fallback"], false);
    assert_eq!(report["session"]["disk_cache"]["scope"], "scalar_wasm_only");
    assert_eq!(report["session"]["disk_cache"]["enabled_by_default"], false);

    let mut session = scratch
        .command()
        .arg("session")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    session
        .stdin
        .take()
        .unwrap()
        .write_all(b"{\"op\":\"capabilities\"}\n{\"op\":\"capabilities\",\"source\":\"ignored\"}\n{\"op\":\"capabilities\"}\n")
        .unwrap();
    let result = session.wait_with_output().unwrap();
    assert!(result.status.success(), "{:?}", result.stderr);
    assert!(result.stderr.is_empty());
    let replies: Vec<Value> = String::from_utf8(result.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0]["ok"], report);
    assert_eq!(replies[1]["error"]["code"], "E_REQUEST");
    assert_eq!(replies[2]["ok"], report);
    assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 0);

    let unexpected = scratch
        .command()
        .args(["capabilities", "FILE"])
        .output()
        .unwrap();
    assert!(!unexpected.status.success());
    assert!(unexpected.stdout.is_empty());

    let generators = report["native"]["generators"].as_array().unwrap();
    let expected: Vec<_> = [
        ("cranelift", cfg!(feature = "native-cranelift")),
        ("llvm", cfg!(feature = "native-llvm")),
    ]
    .into_iter()
    .filter_map(|(label, enabled)| enabled.then_some(label))
    .collect();
    let names: Vec<_> = generators
        .iter()
        .map(|v| v["backend"].as_str().unwrap())
        .collect();
    assert_eq!(names, expected);
    #[cfg(any(feature = "native-cranelift", feature = "native-llvm"))]
    for generator in generators {
        use viz_cpu_lab::Engine;
        let engine = Engine::new(generator["backend"].as_str().unwrap()).unwrap();
        let target = Engine::host_target();
        assert_eq!(generator["host_target"], target);
        assert_eq!(
            generator["object_targets"],
            json!(["aarch64-unknown-linux-gnu", "x86_64-unknown-linux-gnu"])
        );
        for triple in generator["object_targets"].as_array().unwrap() {
            let info = engine.info(triple.as_str().unwrap()).unwrap();
            for key in ["abi", "object_format", "symbol", "version"] {
                assert_eq!(generator[key], info[key]);
            }
        }
        match engine.info(&target) {
            Ok(info) => {
                assert_eq!(generator["jit_supported"], true);
                assert_eq!(generator["host_codegen_id"], info["codegen_id"]);
            }
            Err(_) => {
                assert_eq!(generator["jit_supported"], false);
                assert!(generator["host_codegen_id"].is_null());
            }
        }
    }
    let scopes = report["session"]["memory_cache"].as_array().unwrap();
    assert_eq!(
        scopes.contains(&json!("native_object")),
        !expected.is_empty()
    );
    assert_eq!(
        scopes.contains(&json!("native_jit")),
        generators
            .iter()
            .any(|generator| generator["jit_supported"] == true)
    );
}
