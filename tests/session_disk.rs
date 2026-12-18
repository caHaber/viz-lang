use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

const SOURCE: &str = "
    fn adjusted(x:f64) -> f64 { x + 2.0 }
    pub kernel measure(x:f64) -> f64 { adjusted(x) * 0.5 }
    pub fn unused(x:f64) -> f64 { x - 3.0 }
";
const STORE: &str = "viz-scalar-wasm-v1";
const MAGIC: &[u8] = b"viz-scalar-wasm-v1\0";
static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Scratch(PathBuf);

impl Scratch {
    fn open() -> Self {
        let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
        fs::create_dir_all(&target).unwrap();
        let directory = target.join(format!(
            "session-disk-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&directory).unwrap();
        Self(directory)
    }

    fn slot(&self, key: &str) -> PathBuf {
        let prefix = u8::from_str_radix(&key[..2], 16).unwrap();
        self.0
            .join(STORE)
            .join(format!("slot-{:02x}.cache", prefix % 64))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Client {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Client {
    fn open(directory: &Path, cache: bool) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_viz"));
        command.current_dir(directory).arg("session");
        if cache {
            command.args(["--cache-dir", "."]);
        }
        let mut child = command
            .env("VIZ_Z3", "no-session-solver-here")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
        }
    }

    fn call(&mut self, request: Value) -> Value {
        let input = self.input.as_mut().unwrap();
        writeln!(input, "{request}").unwrap();
        input.flush().unwrap();
        let mut reply = String::new();
        assert!(self.output.read_line(&mut reply).unwrap() > 0);
        serde_json::from_str(&reply).unwrap()
    }

    fn ok(&mut self, request: Value) -> Value {
        let reply = self.call(request);
        assert!(reply.get("ok").is_some(), "{reply}");
        reply["ok"].clone()
    }

    fn check(&mut self, source: &str) -> Value {
        self.ok(json!({"op":"check","source":source}))["program"].clone()
    }

    fn compile(&mut self, program: &Value, name: &str, target: &str) -> Value {
        self.ok(json!({"op":"compile","program":program,"name":name,"target":target}))
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.input.take();
        let _ = self.child.wait();
    }
}

fn compile(directory: &Path, source: &str, name: &str) -> Value {
    let mut client = Client::open(directory, true);
    let program = client.check(source);
    client.compile(&program, name, "wasm")
}

fn key(reply: &Value) -> &str {
    reply["cache"]["key"].as_str().unwrap()
}

#[test]
fn disk_hits_recheck_source_and_keep_named_closure_identity() {
    let directory = Scratch::open();
    let mut plain = Client::open(&directory.0, false);
    let program = plain.check(SOURCE);
    let scalar = plain.compile(&program, "measure", "wasm");
    assert!(scalar["cache"].get("layer").is_none());
    drop(plain);
    assert_eq!(fs::read_dir(&directory.0).unwrap().count(), 0);

    let initial = compile(&directory.0, SOURCE, "measure");
    assert_eq!(initial["cache"]["layer"], "compiled");
    assert_eq!(initial["binary"], scalar["binary"]);
    let unrelated = SOURCE.replace("x - 3.0", "x - 4.0");
    let mut restart = Client::open(&directory.0, true);
    let rejected =
        restart.call(json!({"op":"compile","program":program,"name":"measure","target":"wasm"}));
    assert_eq!(rejected["error"]["code"], "E_SESSION");
    let bad = restart.call(json!({"op":"check","source":SOURCE.replace("x + 2.0","x + true")}));
    assert_eq!(bad["error"]["code"], "E_TYPE");
    let new_program = restart.check(&unrelated);
    assert_ne!(program, new_program);
    let reopened = restart.compile(&new_program, "measure", "wasm");
    assert_eq!(reopened["cache"]["layer"], "disk");
    assert_eq!(reopened["cache"]["module"], true);
    assert_eq!(reopened["binary"], initial["binary"]);
    assert_eq!(key(&reopened), key(&initial));
    assert_eq!(
        restart.compile(&new_program, "measure", "wasm")["cache"]["layer"],
        "memory"
    );
    let directory_len = fs::read_dir(directory.0.join(STORE)).unwrap().count();
    let gpu = restart.compile(&new_program, "measure", "webgpu");
    assert!(gpu["cache"].get("layer").is_none());
    assert_ne!(key(&gpu), key(&initial));
    assert!(gpu.get("receipt").is_some());
    assert_eq!(
        fs::read_dir(directory.0.join(STORE)).unwrap().count(),
        directory_len
    );
    let unsupported = restart
        .call(json!({"op":"compile","program":new_program,"name":"measure","target":"native"}));
    assert_eq!(unsupported["error"]["code"], "E_REQUEST");

    for (edit, name) in [
        (SOURCE.replace("adjusted", "renamed_helper"), "measure"),
        (
            SOURCE.replace("measure", "renamed_export"),
            "renamed_export",
        ),
        (SOURCE.replace("x + 2.0", "x + 3.0"), "measure"),
    ] {
        let changed = compile(&directory.0, &edit, name);
        assert_eq!(changed["cache"]["layer"], "compiled");
        assert_ne!(key(&changed), key(&initial));
    }
}

#[test]
fn corrupt_stale_and_wrong_modules_are_misses_and_foreign_files_survive() {
    let directory = Scratch::open();
    let original = compile(&directory.0, SOURCE, "measure");
    let slot = directory.slot(key(&original));
    let exact = fs::read(&slot).unwrap();
    let mut corrupt = exact.clone();
    *corrupt.last_mut().unwrap() ^= 1;
    fs::write(&slot, corrupt).unwrap();
    assert_eq!(
        compile(&directory.0, SOURCE, "measure")["cache"]["layer"],
        "compiled"
    );
    assert_eq!(fs::read(&slot).unwrap(), exact);

    let mut wrong_key = exact.clone();
    wrong_key[MAGIC.len()] ^= 1;
    fs::write(&slot, wrong_key).unwrap();
    assert_eq!(
        compile(&directory.0, SOURCE, "measure")["cache"]["layer"],
        "compiled"
    );

    // Even a valid digest cannot make a different standalone export or an
    // invalid module pass the checked structure and function signature gate.
    let wrong = compile(&directory.0, SOURCE, "unused");
    for bytes in [
        STANDARD.decode(wrong["binary"].as_str().unwrap()).unwrap(),
        b"\x00asm\x01\x00\x00\x00".to_vec(),
    ] {
        let key = key(&original).as_bytes();
        let mut digest = Sha256::new();
        digest.update(MAGIC);
        digest.update(key);
        digest.update(&bytes);
        let checksum: [u8; 32] = digest.finalize().into();
        let record = [MAGIC, key, &checksum, &bytes].concat();
        fs::write(&slot, record).unwrap();
        let rebuilt = compile(&directory.0, SOURCE, "measure");
        assert_eq!(rebuilt["cache"]["layer"], "compiled");
        assert_eq!(rebuilt["binary"], original["binary"]);
    }

    fs::write(&slot, "this is a user file").unwrap();
    let foreign = directory.0.join(STORE).join("notes.txt");
    fs::write(&foreign, "keep my notes").unwrap();
    assert_eq!(
        compile(&directory.0, SOURCE, "measure")["cache"]["layer"],
        "compiled"
    );
    assert_eq!(fs::read_to_string(&slot).unwrap(), "this is a user file");
    assert_eq!(fs::read_to_string(foreign).unwrap(), "keep my notes");
}

#[test]
fn interrupted_or_occupied_staging_does_not_disable_the_cache() {
    let directory = Scratch::open();
    let store = directory.0.join(STORE);
    fs::create_dir(&store).unwrap();
    fs::write(store.join("pending.cache"), []).unwrap();
    fs::write(store.join("pending-1.cache"), &MAGIC[..4]).unwrap();
    fs::create_dir(store.join("pending-2.cache")).unwrap();
    let first = compile(&directory.0, SOURCE, "measure");
    assert_eq!(first["cache"]["layer"], "compiled");
    let hit = compile(&directory.0, SOURCE, "measure");
    assert_eq!(hit["cache"]["layer"], "disk");
    assert_eq!(first["binary"], hit["binary"]);
    assert!(fs::read(store.join("pending.cache")).unwrap().is_empty());
    assert_eq!(
        fs::read(store.join("pending-1.cache")).unwrap(),
        &MAGIC[..4]
    );
    assert!(store.join("pending-2.cache").is_dir());
    assert!(!store.join("pending-3.cache").exists());
}

#[test]
fn concurrent_clients_publish_only_complete_records() {
    let directory = Scratch::open();
    let mut workers = Vec::new();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));
    let clients = [(); 2].map(|()| {
        let mut client = Client::open(&directory.0, true);
        let program = client.check(SOURCE);
        (client, program)
    });
    for (mut client, program) in clients {
        let barrier = barrier.clone();
        workers.push(std::thread::spawn(move || {
            barrier.wait();
            client.compile(&program, "measure", "wasm")
        }));
    }
    barrier.wait();
    let replies: Vec<_> = workers
        .into_iter()
        .map(|worker| worker.join().unwrap())
        .collect();
    assert_eq!(replies[0]["binary"], replies[1]["binary"]);
    let reopened = compile(&directory.0, SOURCE, "measure");
    assert_eq!(reopened["cache"]["layer"], "disk");
    assert_eq!(reopened["binary"], replies[0]["binary"]);
    assert!(!directory.0.join(STORE).join("pending.cache").exists());
}
