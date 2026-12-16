use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};
use viz_lang_compiler::{CHECKER, hash, parse};

struct Client {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Client {
    fn new(with_solver: bool) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_viz"));
        if !with_solver {
            command.env("VIZ_Z3", "target/no-session-preview-solver");
        }
        let mut child = command
            .arg("session")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
        }
    }

    fn query(&mut self, request: Value) -> Value {
        writeln!(self.stdin, "{request}").unwrap();
        let mut line = String::new();
        assert!(self.stdout.read_line(&mut line).unwrap() > 0);
        serde_json::from_str(&line).unwrap()
    }

    fn ok(&mut self, request: Value) -> Value {
        let reply = self.query(request);
        reply.get("ok").unwrap_or_else(|| panic!("{reply}")).clone()
    }

    fn check(&mut self, source: &str) -> Value {
        self.ok(json!({"op":"check","source":source,"canonical":true}))["program"].clone()
    }

    fn fields(&mut self, program: &Value, name: &str) -> Value {
        self.ok(json!({"op":"fields","program":program,"name":name}))
    }

    fn finish(self) {
        drop(self.stdin);
        let output = self.child.wait_with_output().unwrap();
        assert!(output.status.success(), "{:?}", output.stderr);
        assert!(output.stderr.is_empty());
    }
}

fn field(fields: &Value, id: &str) -> Value {
    fields
        .as_array()
        .unwrap()
        .iter()
        .find(|field| field["id"] == id)
        .unwrap()
        .clone()
}

fn edit(field: &Value, value: Value) -> Value {
    json!({"id":field["id"],"hash":field["hash"],"value":value})
}

fn preview(program: &Value, name: &str, edit: Value) -> Value {
    json!({"op":"preview","program":program,"name":name,"changes":[edit]})
}

#[test]
fn typed_preview_keeps_both_handles_and_reports_transitive_changes() {
    let mut session = Client::new(false);
    let original = session.check(include_str!("../bench/fixtures/standalone.viz"));
    let scale = field(&session.fields(&original, "scale"), "body");
    let run = |program| json!({"op":"run","program":program,"name":"scale","args":[2.0]});
    let graph = |program| json!({"op":"graph","program":program,"name":"profile"});
    let checked = session.ok(run(&original));
    let baseline = session.ok(graph(&original));
    // Place the original at the cold end of the full program cache.
    for index in 0..7 {
        session.check(&format!("fn filler()->i64 {{{index}}}"));
    }
    let request = preview(&original, "scale", edit(&scale, json!("x * 2.0 + 1.0")));
    let candidate = session.ok(request.clone());
    assert_eq!(candidate["base_program"], original);
    assert_ne!(candidate["program"], original);
    assert_eq!(candidate["affected"], json!(["profile", "scale"]));
    assert!(candidate["reused_types"].as_u64().unwrap() >= 1);
    assert!(candidate["source"].as_str().unwrap().contains("x * 2.0"));
    assert_ne!(candidate["before"], candidate["after"]);
    assert_eq!(session.ok(run(&original)), checked);
    assert_eq!(session.ok(graph(&original)), baseline);
    let next = &candidate["program"];
    assert_ne!(session.ok(graph(next)), baseline);
    assert_eq!(session.ok(run(next))["value"], 5.0);
    let current = field(&session.fields(next, "scale"), "body");
    assert_ne!(current["hash"], scale["hash"]);

    let stale = preview(next, "scale", edit(&scale, json!("x")));
    assert_eq!(session.query(stale)["error"]["code"], "E_EDIT");
    let bad_type = preview(next, "scale", edit(&current, json!("true")));
    assert_eq!(session.query(bad_type)["error"]["code"], "E_TYPE");
    let requirements = preview(
        next,
        "scale",
        json!({"id":"requires","hash":current["hash"],"value":"false"}),
    );
    assert_eq!(session.query(requirements)["error"]["code"], "E_EDIT");
    let mut raw = request.clone();
    raw["source"] = json!("fn bypass()->f64 { 0.0 }");
    assert_eq!(session.query(raw)["error"]["code"], "E_REQUEST");
    assert_eq!(session.ok(request)["program"], *next);
    let no_change = session.ok(preview(
        next,
        "scale",
        edit(&current, current["value"].clone()),
    ));
    assert_eq!(no_change["program"], *next);
    assert_eq!(no_change["changes"], json!([]));
    assert_eq!(no_change["affected"], json!([]));
    assert_eq!(session.ok(run(next))["value"], 5.0);
    session.finish();
}

const OPTIONAL: &str = "fn optional(i:i64)->i64 { i }";
const TRACE: &str = "chart trace(x:f64,y:f64){missing reject; line(x,y);}";
const PROJECTED: &str = "chart trace(x:f64,y:f64){missing reject; line(x,to_float(optional(1)));}";

#[test]
fn preview_cannot_admit_a_candidate_with_unavailable_solver_evidence() {
    let mut session = Client::new(false);
    let original = session.check(&format!("{OPTIONAL}\n{TRACE}"));
    let y = field(&session.fields(&original, "trace"), "marks/0/y");
    let request = preview(&original, "trace", edit(&y, json!("to_float(optional(1))")));
    let guessed = hash(&(
        "viz-lang:session@1",
        &*CHECKER,
        parse(&format!("{OPTIONAL}\n{PROJECTED}")).unwrap(),
    ));
    assert_eq!(session.query(request)["error"]["code"], "E_SOLVER");
    assert_eq!(
        session.query(json!({"op":"graph","program":guessed,"name":"trace"}))["error"]["code"],
        "E_SESSION"
    );
    assert_eq!(field(&session.fields(&original, "trace"), "marks/0/y"), y);
    session.finish();
}

#[test]
#[ignore = "requires local z3"]
fn preview_rechecks_changed_proofs_without_replacing_the_accepted_base() {
    let mut session = Client::new(true);
    let original =
        session.check("pub kernel safe(x:i64)->i64 requires x >= 0 ensures result >= x { x }");
    let body = field(&session.fields(&original, "safe"), "body");
    let bad = preview(&original, "safe", edit(&body, json!("0")));
    assert_eq!(session.query(bad)["error"]["code"], "E_COUNTEREXAMPLE");
    let same = session.ok(preview(
        &original,
        "safe",
        edit(&body, body["value"].clone()),
    ));
    assert_eq!(same["program"], original);
    assert_eq!(same["proofs"]["proved"]["safe"]["reused"], true);
    let accepted = session.ok(preview(
        &original,
        "safe",
        edit(&body, json!("if x == 0 { 0 } else { x }")),
    ));
    assert_ne!(accepted["program"], original);
    assert_eq!(accepted["proofs"]["proved"]["safe"]["reused"], false);
    assert_eq!(
        session.ok(json!({"op":"run","program":original,"name":"safe","args":[5]}))["value"],
        5
    );
    session.finish();
}
