use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

struct Session {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
}

impl Session {
    fn spawn() -> Self {
        Self::with_solver(false)
    }
    fn with_solver(enabled: bool) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_viz"));
        if !enabled {
            command.env("VIZ_Z3", "target/no-session-solver-here");
        }
        let mut child = command
            .arg("session")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = Some(child.stdin.take().unwrap());
        let stdout = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            stdin,
            stdout,
        }
    }
    fn raw(&mut self, line: &str) -> Value {
        let stdin = self.stdin.as_mut().unwrap();
        writeln!(stdin, "{line}").unwrap();
        stdin.flush().unwrap();
        let mut reply = String::new();
        assert!(self.stdout.read_line(&mut reply).unwrap() > 0);
        serde_json::from_str(&reply).unwrap()
    }
    fn ok(&mut self, req: Value) -> Value {
        let v = self.raw(&req.to_string());
        assert!(v.get("ok").is_some(), "expected ok, got {v}");
        v["ok"].clone()
    }
    fn err(&mut self, req: Value) -> String {
        let v = self.raw(&req.to_string());
        v["error"]["code"].as_str().unwrap().to_owned()
    }
    fn finish(mut self) {
        self.stdin.take();
        let out = self.child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(out.stderr.is_empty());
    }
}

#[test]
fn session_check_run_compile_graph_fields_and_cache() {
    let mut s = Session::spawn();
    let base = include_str!("../bench/fixtures/standalone.viz");
    let c1 = s.ok(json!({"op":"check","source":base}));
    let p1 = c1["program"].as_str().unwrap().to_owned();
    assert_eq!(c1["cache"]["program"], false);
    let scale_id = c1["definitions"]["scale"]["id"].clone();
    let profile_id = c1["definitions"]["profile"]["id"].clone();
    let c1_hit = s.ok(json!({"op":"check","source":base}));
    assert_eq!(c1_hit["program"], p1);
    assert_eq!(c1_hit["cache"]["program"], true);

    assert_eq!(
        s.ok(json!({"op":"run","program":p1,"name":"scale","args":[2.0]}))["value"],
        3.0
    );
    let w1 = s.ok(json!({"op":"compile","program":p1,"name":"scale","target":"wasm"}));
    assert_eq!(w1["cache"]["module"], false);
    assert_eq!(w1["id"], scale_id);
    assert!(w1["bytes"].as_u64().unwrap() > 0 && !w1["binary"].as_str().unwrap().is_empty());
    let w1_hit = s.ok(json!({"op":"compile","program":p1,"name":"scale","target":"wasm"}));
    assert_eq!(w1_hit["cache"]["module"], true);
    assert_eq!(w1_hit["module_hash"], w1["module_hash"]);
    let g1 = s.ok(json!({"op":"compile","program":p1,"name":"scale","target":"webgpu"}));
    assert_eq!(g1["cache"]["module"], false);
    assert!(g1["bytes"].as_u64().unwrap() > 0 && !g1["binary"].as_str().unwrap().is_empty());
    assert!(
        s.ok(json!({"op":"graph","program":p1,"name":"profile"}))
            .is_object()
    );
    assert!(
        s.ok(json!({"op":"fields","program":p1,"name":"profile"}))
            .is_array()
    );

    let unrelated = base.replace("{ x }", "{ x + 0 }");
    let c2 = s.ok(json!({"op":"check","source":unrelated}));
    let p2 = c2["program"].as_str().unwrap().to_owned();
    assert_ne!(p2, p1);
    assert_eq!(c2["definitions"]["scale"]["id"], scale_id);
    let w2 = s.ok(json!({"op":"compile","program":p2,"name":"scale","target":"wasm"}));
    assert_eq!(w2["cache"]["module"], true);
    assert_eq!(w2["module_hash"], w1["module_hash"]);

    let callee = base.replace("x * 1.25 + 0.5", "x * 2.0 + 1.0");
    let c3 = s.ok(json!({"op":"check","source":callee}));
    let p3 = c3["program"].as_str().unwrap().to_owned();
    assert_ne!(c3["definitions"]["scale"]["id"], scale_id);
    assert_ne!(c3["definitions"]["profile"]["id"], profile_id);
    let w3 = s.ok(json!({"op":"compile","program":p3,"name":"scale","target":"wasm"}));
    assert_eq!(w3["cache"]["module"], false);
    assert_ne!(w3["module_hash"], w1["module_hash"]);
    assert_eq!(
        s.ok(json!({"op":"run","program":p3,"name":"scale","args":[2.0]}))["value"],
        5.0
    );
    assert_eq!(
        s.ok(json!({"op":"run","program":p1,"name":"scale","args":[2.0]}))["value"],
        3.0
    );
    s.finish();
}

#[test]
fn session_errors_recovery_and_eviction() {
    let mut s = Session::spawn();
    assert_eq!(s.raw("{bad")["error"]["code"], "E_REQUEST");
    assert_eq!(s.err(json!({"op":"unknown"})), "E_REQUEST");
    assert_eq!(
        s.err(json!({"op":"run","program":"missing","name":"scale","args":[1.0]})),
        "E_SESSION"
    );
    assert!(
        s.raw(&json!({"op":"check","source":"pub fn bad(x: f64) -> i64 { x }"}).to_string())
            .get("error")
            .is_some()
    );

    let p_other =
        s.ok(json!({"op":"check","source":"pub fn only(x: f64) -> f64 { x }"}))["program"]
            .as_str()
            .unwrap()
            .to_owned();
    assert!(
        s.raw(&json!({"op":"run","program":p_other,"name":"scale","args":[1.0]}).to_string())
            .get("error")
            .is_some()
    );

    let mut handles = Vec::new();
    for i in 0..9 {
        let src = format!("pub kernel scale(x: f64) -> f64 {{ x + {i}.0 }}");
        let p = s.ok(json!({"op":"check","source":src}))["program"]
            .as_str()
            .unwrap()
            .to_owned();
        handles.push(p);
    }
    assert_eq!(
        s.err(json!({"op":"run","program":handles[0],"name":"scale","args":[1.0]})),
        "E_SESSION"
    );
    assert_eq!(
        s.ok(json!({"op":"run","program":handles[8],"name":"scale","args":[1.0]}))["value"],
        9.0
    );
    s.finish();
}

#[test]
fn session_refuses_an_unverified_contract_and_recovers_after_oversize_input() {
    let mut s = Session::spawn();
    let base = include_str!("../bench/fixtures/standalone.viz");
    let checked = s.ok(json!({"op":"check","source":base}));
    let p = &checked["program"];
    assert_eq!(
        s.err(json!({"op":"run","program":p,"name":"guarded","args":[-1]})),
        "E_REQUIRES"
    );
    assert_eq!(s.err(json!({"op":"check","source":"pub kernel safe(x:i64) -> i64 requires x >= 0 ensures result >= 0 { x }"})), "E_SOLVER");
    assert_eq!(
        s.err(json!({"op":"check","source":base.replace("1.25","true")})),
        "E_TYPE"
    );
    assert_eq!(
        s.err(json!({"op":"compile","program":p,"name":"scale","target":"wasm","proofs":{}})),
        "E_REQUEST"
    );
    assert_eq!(s.err(json!({"op":"check","source":""})), "E_EMPTY");
    assert_eq!(
        s.raw(&" ".repeat(4 * 1024 * 1024 + 128))["error"]["code"],
        "E_LIMIT"
    );
    assert_eq!(
        s.ok(json!({"op":"run","program":p,"name":"guarded","args":[0]}))["value"],
        0
    );
    for i in 0..9 {
        let missing = format!(
            "pub kernel unproved(x:i64) -> i64 requires x >= {i} ensures result >= 0 {{ x }}"
        );
        assert_eq!(s.err(json!({"op":"check","source":missing})), "E_SOLVER");
    }
    assert_eq!(
        s.ok(json!({"op":"check","source":base}))["cache"]["program"],
        true
    );
    let diagram =
        s.ok(json!({"op":"flow","program":p,"name":"profile","focus":"marks/0/geometry"}));
    assert!(
        diagram["rows"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty())
    );
    assert_eq!(
        s.err(json!({"op":"flow","program":p,"name":"profile","focus":"bad"})),
        "E_GRAPH_FLOW"
    );
    s.finish();
}

#[test]
fn export_names_and_renamed_helpers_cannot_alias_a_cached_artifact() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use viz_lang_compiler::{emit_scalar_wasm, parse};
    let mut s = Session::spawn();
    let source = "pub fn a(x:f64)->f64{x+1.0} pub fn b(x:f64)->f64{x+1.0} pub fn both(x:f64)->f64{a(x)+b(x)}";
    let c = s.ok(json!({"op":"check","source":source}));
    let p = &c["program"];
    let mut compiled = Vec::new();
    for name in ["a", "b", "both"] {
        let module = s.ok(json!({"op":"compile","program":p,"name":name,"target":"wasm"}));
        assert_eq!(module["cache"]["module"], false);
        let bytes = STANDARD.decode(module["binary"].as_str().unwrap()).unwrap();
        assert_eq!(
            bytes,
            emit_scalar_wasm(&parse(source).unwrap(), &[name.to_owned()]).unwrap()
        );
        compiled.push(module);
    }
    assert_eq!(compiled[0]["id"], compiled[1]["id"]);
    assert_ne!(compiled[0]["module_hash"], compiled[1]["module_hash"]);
    let renamed = source.replace("a(x)+b(x)", "b(x)+a(x)");
    let changed = s.ok(json!({"op":"check","source":renamed}));
    let swapped =
        s.ok(json!({"op":"compile","program":changed["program"],"name":"both","target":"wasm"}));
    assert_eq!(swapped["id"], compiled[2]["id"]);
    assert_ne!(swapped["cache"]["key"], compiled[2]["cache"]["key"]);
    let bytes = STANDARD
        .decode(swapped["binary"].as_str().unwrap())
        .unwrap();
    assert_eq!(
        bytes,
        emit_scalar_wasm(&parse(&renamed).unwrap(), &["both".into()]).unwrap()
    );
    s.finish();
}

#[test]
#[ignore = "requires Z3"]
fn only_current_solver_evidence_is_reused_across_edits() {
    let mut s = Session::with_solver(true);
    let src = "pub kernel safe(x:i64) -> i64 requires x >= 0 ensures result >= 0 { x }";
    let first = s.ok(json!({"op":"check","source":src,"canonical":true}));
    let accepted = &first["program"];
    let proof = &first["proofs"]["proved"]["safe"];
    assert_eq!(proof["reused"], false);
    let original_gpu =
        s.ok(json!({"op":"compile","target":"webgpu","program":accepted,"name":"safe"}));
    assert_eq!(
        original_gpu["receipt"]["proved"]["safe"]["key"],
        proof["key"]
    );
    let repeat = s.ok(json!({"op":"check","source":first["canonical"]}));
    assert_eq!(repeat["program"], *accepted);
    assert!(repeat.get("canonical").is_none());
    assert_eq!(repeat["proofs"]["proved"]["safe"]["reused"], true);
    let extra = s.ok(json!({"op":"check","source":format!("{src}\nfn other(x:f64)->f64{{x}}")}));
    assert_eq!(extra["proofs"]["proved"]["safe"]["reused"], true);
    let bad = src.replace("result >= 0", "result > 0");
    for _ in 0..2 {
        assert_eq!(
            s.err(json!({"op":"check","source":bad})),
            "E_COUNTEREXAMPLE"
        );
    }
    let changed = s.ok(json!({"op":"check","source":src.replace("x >= 0","x > 0")}));
    let newer = &changed["proofs"]["proved"]["safe"];
    assert_eq!(newer["reused"], false);
    assert_ne!(newer["key"], proof["key"]);
    let current_gpu =
        s.ok(json!({"op":"compile","target":"webgpu","program":changed["program"],"name":"safe"}));
    assert_eq!(
        current_gpu["receipt"]["proved"]["safe"]["key"],
        newer["key"]
    );
    let retained_gpu =
        s.ok(json!({"op":"compile","target":"webgpu","program":accepted,"name":"safe"}));
    assert_eq!(retained_gpu["cache"]["module"], true);
    assert_eq!(
        retained_gpu["receipt"]["proved"]["safe"]["key"],
        proof["key"]
    );
    assert_eq!(
        s.err(json!({"op":"run","program":changed["program"],"name":"safe","args":[0]})),
        "E_REQUIRES"
    );
    assert_eq!(
        s.ok(json!({"op":"run","program":accepted,"name":"safe","args":[0]}))["value"],
        0
    );
    s.finish();
}

#[test]
fn checked_numeric_instructions_keep_their_definition_and_first_guard() {
    let mut s = Session::spawn();
    let source = include_str!("../bench/fixtures/numeric.viz");
    let accepted = s.ok(json!({"op":"check","source":source}));
    let id = &accepted["program"];
    let q = json!({"op":"ir","program":id,"name":"guarded"});
    let plan = s.ok(q.clone());
    assert_eq!(
        plan["definition_id"],
        accepted["definitions"]["guarded"]["id"]
    );
    assert_eq!(
        s.ok(json!({"op":"ir","program":id,"name":"guarded","args":[2.,2.,1.]})),
        json!(2.)
    );
    let trace =
        s.ok(json!({"op":"ir","program":id,"name":"guarded","trace":true,"args":[2.,0.,1.]}));
    assert_eq!(trace["failure"]["code"], "E_REQUIRES");
    assert_eq!(trace["values"], json!([0., 0., false]));
    assert_eq!(
        s.err(json!({"op":"ir","program":id,"name":"guarded","args":[-1.,1.,0.]})),
        "E_ENSURES"
    );
    let graph = s.ok(json!({"op":"ir","program":id,"name":"guarded","flow":true}));
    assert_eq!(
        graph["categories"].as_array().unwrap().last().unwrap(),
        "return f64"
    );
    assert_eq!(
        s.err(json!({"op":"ir","program":id,"name":"guarded","flow":true,"args":[]})),
        "E_REQUEST"
    );
    assert_eq!(
        s.err(json!({"op":"check","source":"fn failed(x:f64)->f64{false}"})),
        "E_TYPE"
    );
    assert_eq!(s.ok(q), plan);
    s.finish();
}

#[test]
fn data_revision_is_independent_of_programs_and_values_stay_private() {
    let mut session = Session::spawn();
    let before = json!([
        "viz-lang-data-1",
        [[9007199254740993_i64, -0.0]],
        ["private before"]
    ]);
    let after = json!([
        "viz-lang-data-1",
        [[9007199254740992_i64, 0.0]],
        ["private after"]
    ]);
    let pin =
        |input: &Value| json!({"json":input.to_string(),"data_id":viz_lang_compiler::hash(input)});
    let mut request = json!({"op":"review_data","before":pin(&before),"after":pin(&after)});
    let result = session.ok(request.clone());
    assert_eq!(result["rows"]["changed"], json!({"count":1,"sample":[0]}));
    assert_eq!(result["categories"]["keysAdded"]["count"], 1);
    assert_eq!(result["categories"]["keysRemoved"]["count"], 1);
    assert!(!result.to_string().contains("private"));
    assert!(!result.to_string().contains("900719925474099"));
    request["after"]["data_id"] = request["before"]["data_id"].clone();
    assert_eq!(session.err(request), "E_SNAPSHOT_DATA");
    session.finish();
}
