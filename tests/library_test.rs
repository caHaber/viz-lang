use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
};
use viz_lang_compiler::{CHECKER, hash, stdlib};

#[test]
fn installed_library_check_is_reproducible_without_toolchain_or_project() {
    let dir = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!("library-test-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let tool = || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_viz"));
        c.current_dir(&dir)
            .env("PATH", "")
            .env("VIZ_Z3", "no-solver")
            .args(["--db", "unused/project.sqlite"]);
        c
    };
    let report = tool()
        .args(["test", "--std", "--details"])
        .output()
        .unwrap();
    assert!(
        report.status.success(),
        "{}",
        String::from_utf8_lossy(&report.stderr)
    );
    let mut full: Value = serde_json::from_slice(&report.stdout).unwrap();
    let mut child = tool()
        .arg("session")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(
            br#"{"op":"test_std","details":true}
{"op":"test_std","source":"unknown field"}
{"op":"test_std"}
"#,
        )
        .unwrap();
    let replies = child.wait_with_output().unwrap();
    assert!(replies.status.success());
    let replies = serde_json::Deserializer::from_slice(&replies.stdout)
        .into_iter::<Value>()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0]["ok"], full);
    assert_eq!(replies[1]["error"]["code"], "E_REQUEST");
    let manifest = full.as_object_mut().unwrap().remove("manifest").unwrap();
    assert_eq!(full["format"], "viz-lang:std-test@1");
    assert_eq!(full["checker"], *CHECKER);
    assert_eq!(full["modules"], stdlib::MODULES.len());
    assert_eq!(full["manifest_sha256"], hash(&manifest));
    assert_eq!(full["definitions"], manifest.as_object().unwrap().len());
    assert_eq!(full["definitions"], stdlib::program().unwrap().len());
    assert_eq!(full["charts"], 20);
    assert_eq!(
        full["scalar_wasm"].as_u64().unwrap() + 20,
        full["definitions"]
    );
    assert_eq!(full["webgpu_launch"], 39);
    assert_eq!(full["rejected"], "E_TYPE");
    assert_eq!(full["bin_cases"], 3);
    assert_eq!(
        full["execution"],
        json!({"interpreter":true,"webgpu":false,"wasm":false,"solver":false})
    );
    assert_eq!(
        manifest["flow_map"]["graph"]["root"],
        manifest["flow_map"]["id"]
    );
    assert_eq!(
        manifest["flow_map"]["webgpu"]["unavailable"],
        "E_GPU_PRECISION"
    );
    assert_eq!(manifest["linked_bin"]["webgpu"]["stage"], "map");
    assert!(manifest["linked_bin"]["wasm"]["bytes"].as_u64().unwrap() > 0);
    assert_eq!(replies[2]["ok"], full);
    let brief = tool().args(["test", "--std"]).output().unwrap();
    assert!(brief.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&brief.stdout).unwrap(),
        full
    );
    assert!(
        !tool()
            .args(["test", "--std", "--unknown"])
            .output()
            .unwrap()
            .status
            .success()
    );
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    fs::remove_dir(dir).unwrap();
}
