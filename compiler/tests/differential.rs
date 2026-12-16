//! Compile one Rust harness per profile and compare it with the interpreter.
//! Only the fixed fixture below is compiled and executed.
use serde_json::{Value, json};
use std::{collections::BTreeMap, fmt::Write as _, fs, path::Path, process::Command};
use viz_lang_compiler::{compile, parse, run};

const SOURCE: &str = r#"
    pub fn add(x: i64, y: i64) -> i64 { x + y }
    pub fn sub(x: i64, y: i64) -> i64 { x - y }
    pub fn mul(x: i64, y: i64) -> i64 { x * y }
    pub fn div(x: i64, y: i64) -> i64 { x / y }
    pub fn rem(x: i64, y: i64) -> i64 { x % y }
    pub fn neg(x: i64) -> i64 { -x }
    pub fn exact(x: i64, y: i64) -> i64
        requires x >= 0
        requires y > 0
        ensures result >= 0
        ensures result * y == x
    { x / y }
    pub fn safe(x: i64, y: i64) -> bool {
        y == 0 || (!(x == -9223372036854775808 && y == -1) && x / y * y + x % y == x)
    }
    pub fn nonzero(x: i64) -> Result<i64, String> {
        if x == 0 { Err("zero") } else { Ok(x) }
    }
    pub fn early(x: i64) -> Result<i64, String> {
        Ok(add(nonzero(x)?, 6 / x))
    }
    pub fn guarded(x: i64) -> Result<i64, String> ensures result != Err("zero") {
        let v = early(x)?;
        Ok(v)
    }
    pub fn text(s: String, keep: bool) -> String ensures !keep || result == s {
        if keep { let copy = s; copy } else { "fallback" }
    }
    pub fn nested(x: Result<Result<i64, String>, bool>) -> Result<Result<i64, String>, bool>
        ensures result == x
    { x }
    pub fn unwrap_outer(x: Result<Result<i64, String>, bool>) -> Result<i64, bool> {
        let inner = x?;
        if inner == Err("bad") { Err(false) } else { Ok(77) }
    }
"#;

// The harness emits one line per case. Keep a language Err distinct from a
// contract failure or an arithmetic trap. Never accept an unrecognized panic.
const DRIVER: &str = r#"
fn sample<T: std::fmt::Debug>(f: impl FnOnce() -> T + std::panic::UnwindSafe) {
    match std::panic::catch_unwind(f) {
        Ok(v) => println!("{v:?}"),
        Err(payload) => {
            let msg = payload.downcast_ref::<String>().map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied()).unwrap_or("");
            if msg.contains("requires failed") { println!("E_REQUIRES") }
            else if msg.contains("ensures failed") { println!("E_ENSURES") }
            else if msg.contains("overflow") || msg.contains("by zero") { println!("E_TRAP") }
            else { eprintln!("Unexpected panic {msg:?}"); std::process::exit(1); }
        }
    }
}

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
"#;

fn cases() -> BTreeMap<&'static str, Vec<Vec<Value>>> {
    let mut cases = BTreeMap::<_, Vec<_>>::new();
    let numbers = [
        i64::MIN,
        i64::MIN + 1,
        -3,
        -1,
        0,
        1,
        2,
        3,
        i64::MAX - 1,
        i64::MAX,
    ];
    for x in numbers {
        for name in ["neg", "nonzero", "early", "guarded"] {
            cases.entry(name).or_default().push(vec![json!(x)]);
        }
        for y in numbers {
            for name in ["add", "sub", "mul", "div", "rem", "exact", "safe"] {
                cases
                    .entry(name)
                    .or_default()
                    .push(vec![json!(x), json!(y)]);
            }
        }
    }
    for text in ["", "hello", "α\0🦀\n\""] {
        for keep in [false, true] {
            cases
                .entry("text")
                .or_default()
                .push(vec![json!(text), json!(keep)]);
        }
    }
    for arg in [
        json!({"Ok":{"Ok":i64::MIN}}),
        json!({"Ok":{"Err":"bad"}}),
        json!({"Ok":{"Err":"other"}}),
        json!({"Err":false}),
        json!({"Err":true}),
    ] {
        for name in ["nested", "unwrap_outer"] {
            cases.entry(name).or_default().push(vec![arg.clone()]);
        }
    }
    cases
}

// Rust's Debug syntax for the subset of values used here also works as an
// input expression, except that String arguments must be owned.
fn render(value: &Value, input: bool) -> String {
    match value {
        Value::String(text) if input => format!("{text:?}.to_owned()"),
        Value::String(text) => format!("{text:?}"),
        Value::Object(map) => {
            assert_eq!(map.len(), 1);
            let (tag, inner) = map.iter().next().unwrap();
            assert!(matches!(tag.as_str(), "Ok" | "Err"));
            format!("{tag}({})", render(inner, input))
        }
        Value::Number(_) | Value::Bool(_) => value.to_string(),
        _ => panic!("unsupported value {value:?}"),
    }
}

#[test]
fn native_and_interpreted_outcomes_agree() {
    let program = parse(SOURCE).unwrap();
    let module = compile(SOURCE).unwrap();
    let mut source = format!("#![forbid(unsafe_code)]\nmod generated {{\n{module}\n}}\n{DRIVER}");
    let mut expected = Vec::new();
    for (name, calls) in cases() {
        let names = program[name]
            .params
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>()
            .join(",");
        writeln!(source, "for ({names},) in [").unwrap();
        for args in calls {
            let inputs = args
                .iter()
                .map(|v| render(v, true))
                .collect::<Vec<_>>()
                .join(",");
            writeln!(source, "({inputs},),").unwrap();
            let outcome = match run(&program, name, args) {
                Ok(v) => render(&v, false),
                Err(e) if matches!(e.code.as_str(), "E_REQUIRES" | "E_ENSURES" | "E_TRAP") => {
                    e.code
                }
                Err(e) => panic!("{e}"),
            };
            expected.push((format!("{name}({inputs})"), outcome));
        }
        writeln!(source, "] {{ sample(|| generated::{name}({names})); }}").unwrap();
    }
    source.push('}');

    let dir =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("differential-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("harness.rs");
    fs::write(&file, source).unwrap();
    for (profile, level, checks) in [("debug", "0", "yes"), ("release", "3", "no")] {
        let binary = dir.join(format!("{profile}{}", std::env::consts::EXE_SUFFIX));
        let compile = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()))
            .args(["--edition=2024", "-Dwarnings", "-Cpanic=unwind"])
            .arg(format!("-Copt-level={level}"))
            .arg(format!("-Cdebug-assertions={checks}"))
            .arg(format!("-Coverflow-checks={checks}"))
            .arg(&file)
            .arg("-o")
            .arg(&binary)
            .output()
            .unwrap();
        assert!(
            compile.status.success(),
            "{profile}: {}",
            String::from_utf8_lossy(&compile.stderr)
        );
        let run = Command::new(&binary).output().unwrap();
        assert!(
            run.status.success(),
            "{profile}: {}",
            String::from_utf8_lossy(&run.stderr)
        );
        let output = String::from_utf8(run.stdout).unwrap();
        assert_eq!(output.lines().count(), expected.len(), "{profile}");
        for ((label, result), actual) in expected.iter().zip(output.lines()) {
            assert_eq!(actual, result, "{profile} {label}");
        }
    }
    fs::remove_dir_all(&dir).unwrap();
}
