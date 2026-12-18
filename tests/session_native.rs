use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

const SOURCE: &str = "
    pub kernel minimum(a:f64,b:f64)->f64 { fmin(a,b) }
    pub fn guarded(x:f64,d:f64)->f64
        requires d > 0.0
        ensures result > 0.0
    { x / d }
    pub fn outside(x:f64)->f64 { sqrt(x) }
";
const ARM: &str = "aarch64-unknown-linux-gnu";
const X86: &str = "x86_64-unknown-linux-gnu";
const BACKENDS: [(&str, bool); 2] = [
    ("cranelift", cfg!(feature = "native-cranelift")),
    ("llvm", cfg!(feature = "native-llvm")),
];
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        fs::create_dir_all(&target).unwrap();
        let path = target.join(format!(
            "session-native-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("kernel.viz"), SOURCE).unwrap();
        Self(path)
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_viz"));
        cmd.current_dir(&self.0);
        cmd.env("VIZ_Z3", "no-native-test-solver");
        cmd
    }

    fn cli(&self, args: &[&str]) -> Output {
        self.command().args(args).output().unwrap()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Session {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
}

impl Session {
    fn open(scratch: &Scratch) -> Self {
        let mut child = scratch
            .command()
            .arg("session")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
        }
    }

    fn call(&mut self, request: Value) -> Value {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{request}").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        assert!(self.stdout.read_line(&mut line).unwrap() > 0);
        serde_json::from_str(&line).unwrap()
    }

    fn ok(&mut self, request: Value) -> Value {
        let reply = self.call(request);
        assert!(reply.get("ok").is_some(), "{reply}");
        reply["ok"].clone()
    }

    fn check(&mut self, source: &str) -> Value {
        self.ok(json!({"op":"check","source":source}))["program"].clone()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.stdin.take();
        let _ = self.child.wait();
    }
}

fn cli_result(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
    serde_json::from_slice(&output.stdout).unwrap()
}

fn cli_error(output: Output, code: &str) -> Value {
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["code"], code, "{error}");
    error
}

fn check_bits(report: &Value, expected: f64) {
    assert_eq!(report["bits"], format!("{:016x}", expected.to_bits()));
    assert_eq!(
        report["result"].as_f64().unwrap().to_bits(),
        expected.to_bits()
    );
}

fn check_elf(bytes: &[u8], report: &Value, backend: &str, target: &str, machine: u16) {
    assert!(bytes.len() >= 64);
    assert_eq!(&bytes[..7], b"\x7fELF\x02\x01\x01");
    assert_eq!(u16::from_le_bytes(bytes[16..18].try_into().unwrap()), 1);
    assert_eq!(
        u16::from_le_bytes(bytes[18..20].try_into().unwrap()),
        machine
    );
    assert_eq!(report["backend"]["backend"], backend);
    assert_eq!(report["backend"]["target"], target);
    assert_eq!(report["backend"]["symbol"], "viz_entry");
    assert_eq!(report["bytes"], bytes.len());
    assert_eq!(report["sha256"], format!("{:x}", Sha256::digest(bytes)));
}

#[test]
fn cli_native_features_and_exact_arguments() {
    let scratch = Scratch::new();
    for (backend, enabled) in BACKENDS {
        let jit = |args| scratch.cli(&["jit", backend, "kernel.viz", "minimum", args]);
        let argv = "[-0.0,0.0]";
        if !enabled {
            cli_error(jit(argv), "E_NATIVE_UNAVAILABLE");
            cli_error(
                scratch.cli(&["object", backend, "kernel.viz", "minimum", ARM, "absent.o"]),
                "E_NATIVE_UNAVAILABLE",
            );
            assert!(!scratch.0.join("absent.o").exists());
            continue;
        }
        let report = cli_result(jit(argv));
        check_bits(&report, -0.0);
        assert_eq!(report["backend"]["backend"], backend);
        assert_eq!(report["cache"]["hit"], false);
        assert!(report["compilation"]["total_ns"].is_u64());
        check_bits(&cli_result(jit("[5e-324,1.0]")), f64::from_bits(1));
        cli_error(jit("[1]"), "E_ARG");
        cli_error(jit("[1e999,0]"), "E_JSON");
        cli_error(jit("[\"NaN\",0]"), "E_JSON");
        for (args, code) in [
            ("[1,-0.0]", "E_REQUIRES"),
            ("[-1,1]", "E_ENSURES"),
            ("[1,5e-324]", "E_TRAP"),
        ] {
            let failure = cli_error(
                scratch.cli(&["jit", backend, "kernel.viz", "guarded", args]),
                code,
            );
            assert_eq!(failure["definition"], "guarded");
            assert!(failure["details"]["status"].is_u64());
        }
        cli_error(
            scratch.cli(&["jit", backend, "kernel.viz", "outside", "[4]"]),
            "E_IR_SUBSET",
        );
    }
    cli_error(
        scratch.cli(&["jit", "unknown", "kernel.viz", "minimum", "[0,0]"]),
        "E_REQUEST",
    );
    assert!(!scratch.0.join(".viz-lang").exists());
}

#[test]
fn cli_objects_validate_target_and_never_replace_paths() {
    let scratch = Scratch::new();
    for (backend, enabled) in BACKENDS {
        if !enabled {
            continue;
        }
        let emit = |target, output| {
            scratch.cli(&["object", backend, "kernel.viz", "minimum", target, output])
        };
        let output = format!("{backend}.o");
        let report = cli_result(emit(ARM, &output));
        let original = fs::read(scratch.0.join(&output)).unwrap();
        check_elf(&original, &report, backend, ARM, 183);
        assert_eq!(report["cache"]["hit"], false);
        cli_error(emit(X86, &output), "E_IO");
        assert_eq!(fs::read(scratch.0.join(&output)).unwrap(), original);

        cli_error(emit("wasm32-unknown-unknown", "wrong.o"), "E_TARGET");
        assert!(!scratch.0.join("wrong.o").exists());
        cli_error(emit(ARM, "kernel.viz"), "E_IO");
        assert_eq!(
            fs::read_to_string(scratch.0.join("kernel.viz")).unwrap(),
            SOURCE
        );
        #[cfg(unix)]
        {
            let alias = format!("{backend}-alias.o");
            std::os::unix::fs::symlink("kernel.viz", scratch.0.join(&alias)).unwrap();
            cli_error(emit(ARM, &alias), "E_IO");
            assert!(
                fs::symlink_metadata(scratch.0.join(&alias))
                    .unwrap()
                    .is_symlink()
            );
            assert_eq!(
                fs::read_to_string(scratch.0.join("kernel.viz")).unwrap(),
                SOURCE
            );
        }
    }
}

#[test]
fn session_reuses_only_compatible_native_objects_and_code() {
    let scratch = Scratch::new();
    let mut session = Session::open(&scratch);
    let program = session.check(SOURCE);
    let unrelated = session.check(&format!("{SOURCE}\nfn spare(x:f64)->f64{{x}}"));
    let changed = session.check(&SOURCE.replace("fmin(a,b)", "fmax(a,b)"));
    let renamed = session.check(&SOURCE.replace("minimum", "other_name"));
    assert_ne!(program, unrelated);
    let portable = session.ok(json!({
        "op":"compile","target":"wasm","program":program,"name":"minimum"
    }));
    assert!(portable["bytes"].as_u64().unwrap() > 0);
    let mut backend_keys = Vec::new();
    for (backend, enabled) in BACKENDS {
        let request = |program: &Value, target: &str, name: &str| json!({"op":"object","program":program,"name":name,"backend":backend,"target":target});
        let arm = request(&program, ARM, "minimum");
        let jit = |program: &Value| {
            json!({
                "op":"jit","program":program,"name":"minimum","backend":backend,"args":[-0.0,1.0]
            })
        };
        if !enabled {
            for request in [arm, jit(&program)] {
                assert_eq!(
                    session.call(request)["error"]["code"],
                    "E_NATIVE_UNAVAILABLE"
                );
            }
            continue;
        }
        let fresh = session.ok(arm.clone());
        assert_eq!(fresh["cache"]["hit"], false);
        assert!(fresh["compilation"]["total_ns"].is_u64());
        backend_keys.push(fresh["cache"]["key"].clone());
        let elf = |reply: &Value| {
            STANDARD
                .decode(reply["object_base64"].as_str().unwrap())
                .unwrap()
        };
        check_elf(&elf(&fresh), &fresh, backend, ARM, 183);
        let other_target = session.ok(request(&program, X86, "minimum"));
        assert_eq!(other_target["cache"]["hit"], false);
        assert_ne!(other_target["cache"]["key"], fresh["cache"]["key"]);
        check_elf(&elf(&other_target), &other_target, backend, X86, 62);
        for same in [arm.clone(), request(&unrelated, ARM, "minimum")] {
            let hit = session.ok(same);
            assert_eq!(hit["cache"]["hit"], true);
            assert!(hit["compilation"].is_null());
            assert_eq!(hit["cache"]["key"], fresh["cache"]["key"]);
            assert_eq!(elf(&hit), elf(&fresh));
        }
        for change in [
            request(&changed, ARM, "minimum"),
            request(&renamed, ARM, "other_name"),
        ] {
            let miss = session.ok(change);
            assert_eq!(miss["cache"]["hit"], false);
            assert_ne!(miss["cache"]["key"], fresh["cache"]["key"]);
        }
        let first_call = session.ok(jit(&program));
        assert_eq!(first_call["cache"]["hit"], false);
        check_bits(&first_call, -0.0);
        let warm = session.ok(jit(&unrelated));
        assert_eq!(warm["cache"]["hit"], true);
        assert!(warm["compilation"].is_null());
        check_bits(&warm, -0.0);
        let revised = session.ok(jit(&changed));
        assert_eq!(revised["cache"]["hit"], false);
        check_bits(&revised, 1.0);

        let mut invalid = arm.clone();
        invalid["object_base64"] = json!("cannot supply executable bytes");
        assert_eq!(session.call(invalid)["error"]["code"], "E_REQUEST");
        let bad_target = request(&program, "wasm32-unknown-unknown", "minimum");
        assert_eq!(session.call(bad_target)["error"]["code"], "E_TARGET");
        let missing = request(&json!("unknown handle"), ARM, "minimum");
        assert_eq!(session.call(missing)["error"]["code"], "E_SESSION");
        let failure =
            json!({"op":"jit","program":program,"name":"guarded","backend":backend,"args":[1,0]});
        let interpreted =
            session.call(json!({"op":"ir","program":program,"name":"guarded","args":[1,0]}));
        assert_eq!(interpreted["error"]["code"], "E_REQUIRES");
        assert_eq!(session.call(failure)["error"], interpreted["error"]);
        let mut bad_input = jit(&program);
        bad_input["args"] = json!(["NaN", 1.0]);
        assert_eq!(session.call(bad_input)["error"]["code"], "E_REQUEST");
        assert_eq!(session.ok(arm)["cache"]["hit"], true);

        let mut restarted = Session::open(&scratch);
        assert_eq!(
            restarted.call(request(&program, ARM, "minimum"))["error"]["code"],
            "E_SESSION"
        );
        let checked = restarted.check(SOURCE);
        let rebuilt = restarted.ok(request(&checked, ARM, "minimum"));
        assert_eq!(rebuilt["cache"]["hit"], false);
        assert_eq!(rebuilt["cache"]["key"], fresh["cache"]["key"]);
        assert_eq!(elf(&rebuilt), elf(&fresh));
    }
    if let [first, second] = backend_keys.as_slice() {
        assert_ne!(first, second);
    }
    assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 1);
}

// docs/native.md: a build with the llvm generator opens libLLVM at the first
// llvm request, so checking and Cranelift work never map the library.
#[cfg(all(target_os = "linux", feature = "native-llvm"))]
#[test]
fn session_maps_libllvm_only_at_the_first_llvm_request() {
    let scratch = Scratch::new();
    let mut session = Session::open(&scratch);
    let maps = format!("/proc/{}/maps", session.child.id());
    let llvm_mapped = || fs::read_to_string(&maps).unwrap().contains("/libLLVM");
    let jit = |program: &Value, backend: &str| json!({"op":"jit","program":program,"name":"minimum","backend":backend,"args":[5e-324,1.0]});
    // A reply proves the child has replaced the test's mappings with viz's.
    let program = session.check(SOURCE);
    assert!(!llvm_mapped(), "checking a program mapped libLLVM");
    if cfg!(feature = "native-cranelift") {
        check_bits(&session.ok(jit(&program, "cranelift")), f64::from_bits(1));
        let object = json!({"op":"object","program":program,"name":"minimum","backend":"cranelift","target":ARM});
        session.ok(object);
        assert!(!llvm_mapped(), "Cranelift work mapped libLLVM");
    }
    check_bits(&session.ok(jit(&program, "llvm")), f64::from_bits(1));
    assert!(
        llvm_mapped(),
        "an llvm request returned without libLLVM mapped"
    );
}
