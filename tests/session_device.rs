use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

struct Session {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

fn device(request: Value) -> Value {
    json!({"op":"device","request":request})
}

impl Session {
    fn open() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_viz"))
            .arg("session")
            .env("VIZ_Z3", "target/no-session-solver-here")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
        }
    }
    fn ask(&mut self, value: Value) -> Value {
        writeln!(self.input, "{value}").unwrap();
        self.input.flush().unwrap();
        let mut line = String::new();
        assert!(self.output.read_line(&mut line).unwrap() > 0);
        serde_json::from_str(&line).unwrap()
    }
    fn ok(&mut self, value: Value) -> Value {
        let response = self.ask(value);
        assert!(
            response.get("error").is_none(),
            "unexpected response: {response}"
        );
        response["ok"].clone()
    }
    fn denied(&mut self, value: Value, code: &str) {
        let response = self.ask(value);
        assert_eq!(response["error"]["code"], code, "{response}");
    }
    fn check(&mut self, source: &str) -> String {
        self.ok(json!({"op":"check","source":source}))["program"]
            .as_str()
            .unwrap()
            .into()
    }
    fn finish(self) {
        drop(self.input);
        let output = self.child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

const CHART: &str = "chart c(x:f64,y:f64){compute gpu;missing reject;scatter(x,y);}";
const EDITED: &str = "chart c(x:f64,y:f64){compute gpu;missing reject;scatter(x,y+1.0);}";
const SHAPE_CHANGED: &str = "chart c(t:f64,y:f64){compute gpu;missing reject;scatter(t,y);}";

#[test]
fn device_op_is_opt_in_and_malformed_or_stale_requests_do_not_break_session() {
    let mut session = Session::open();
    session.denied(
        device(json!({"action":"wait","device":"no-device"})),
        "E_SESSION_DEVICE",
    );
    session.denied(
        device(json!({"action":"wait","device":"no-device","adapter":"guess"})),
        "E_REQUEST",
    );
    session.denied(device(json!({"action":"upload","device":"no-device","program":"absent","name":"c","rows":[[1.,2.]]})), "E_SESSION");
    let program = session.check(CHART);
    session.denied(device(json!({"action":"dispatch","device":"no-device","buffer":1,"program":program,"name":"c"})), "E_SESSION_DEVICE");
    session.denied(
        json!({"op":"check","source":"pub kernel safe(x:i64) -> i64 requires x >= 0 ensures result >= 0 { x }"}),
        "E_SOLVER",
    );
    session.denied(
        device(json!({"action":"dispatch","device":"no-device","buffer":1,
        "program":program,"name":"c","receipt":{"proved":{}}})),
        "E_REQUEST",
    );
    assert_eq!(session.check(CHART), program);
    session.finish();
}

#[test]
#[ignore = "requires a native WebGPU adapter"]
fn compatible_edits_reuse_resident_buffers_and_only_inspect_exact_output_revision() {
    let mut session = Session::open();
    let program = session.check(CHART);
    let edited = session.check(EDITED);
    let changed = session.check(SHAPE_CHANGED);
    let opened = session.ok(device(json!({"action":"open"})));
    let id = opened["device"].as_str().unwrap();
    assert_eq!(opened["target"], "webgpu");
    assert!(opened["adapter"]["software"].is_boolean());
    assert!(opened["adapter"]["backend"].is_string());
    assert_eq!(opened["queue"]["submitted"], 0);
    session.denied(device(json!({"action":"open"})), "E_SESSION_DEVICE");

    let upload = session.ok(device(
        json!({"action":"upload","device":id,"program":program,"name":"c",
        "rows":[[0.,1.],{"x":2.,"y":3.},[4.,5.]]}),
    ));
    let buffer = upload["buffer"].as_u64().unwrap();
    assert_eq!(upload["storage"]["input_bytes"], 24);
    assert_eq!(upload["storage"]["output_bytes"], 0);
    assert_eq!(upload["storage"]["reserved_bytes"], 72);
    assert_eq!(upload["transfers"]["upload_bytes"], 24);
    assert_eq!(upload["transfers"]["queue_submissions"], 0);
    session.denied(device(json!({"action":"inspect","device":id,"buffer":buffer,"revision":0,"start":0,"count":1})), "E_SESSION_DEVICE");

    let dispatch = |program: &str| {
        device(
            json!({"action":"dispatch","device":id,"buffer":buffer,"program":program,"name":"c"}),
        )
    };
    let first = session.ok(dispatch(&program));
    assert_eq!(first["output_reused"], false);
    assert_eq!(first["revision"], 1);
    assert_eq!(first["queue"], json!({"submitted":1,"completed_through":0}));
    assert_eq!(first["storage"]["output_bytes"], 48);
    session.denied(dispatch(&changed), "E_SESSION_DEVICE");

    let second = session.ok(dispatch(&edited));
    assert_ne!(first["kernel"], second["kernel"]);
    assert_eq!(second["output_reused"], true);
    assert_eq!(second["revision"], 2);
    assert_eq!(second["storage"], first["storage"]);
    assert_eq!(
        second["queue"],
        json!({"submitted":2,"completed_through":0})
    );
    assert_eq!(
        second["transfers"],
        json!({"upload_bytes":0,"automatic_readback_bytes":0,
        "inspection_readback_bytes":0,"queue_submissions":1,"queue_waits":0,"inspection_maps":0})
    );
    let inspect = |revision, start, count| {
        device(json!({"action":"inspect","device":id,"buffer":buffer,
        "revision":revision,"start":start,"count":count}))
    };
    session.denied(inspect(1, 0, 1), "E_SESSION_DEVICE");
    session.denied(inspect(2, 0, 0), "E_SESSION_DEVICE");
    session.denied(inspect(2, 2, 2), "E_SESSION_DEVICE");
    session.denied(inspect(2, 0, 1025), "E_SESSION_DEVICE");

    let done = session.ok(device(json!({"action":"wait","device":id})));
    assert_eq!(done["queue"], json!({"submitted":2,"completed_through":2}));
    assert_eq!(done["transfers"]["queue_waits"], 1);
    let read = session.ok(inspect(2, 1, 2));
    assert_eq!(read["precision"], "f32");
    assert_eq!(
        read["words"],
        json!([[2., 4., 0., 1.], [4., 6., 0., 1.]].map(|row| row.map(f32::to_bits)))
    );
    assert_eq!(read["staging_bytes"], 32);
    assert_eq!(read["transfers"]["inspection_maps"], 1);
    assert_eq!(read["transfers"]["inspection_readback_bytes"], 32);
    assert_eq!(read["queue"], json!({"submitted":3,"completed_through":3}));

    // Accepted program eviction is independent of already submitted output.
    for i in 0..8 {
        session.check(&format!("pub kernel replacement_{i}(x:f64)->f64 {{x}}"));
    }
    session.denied(dispatch(&edited), "E_SESSION");
    assert_eq!(
        session.ok(inspect(2, 1, 1))["words"][0],
        json!([2., 4., 0., 1.].map(f32::to_bits))
    );
    let release = session.ok(device(
        json!({"action":"release","device":id,"buffer":buffer}),
    ));
    assert_eq!(release["released_bytes"], 72);
    assert_eq!(release["storage"]["reserved_bytes"], 0);
    session.denied(inspect(2, 1, 1), "E_SESSION_DEVICE");
    session.ok(device(json!({"action":"close","device":id})));
    session.denied(
        device(json!({"action":"wait","device":id})),
        "E_SESSION_DEVICE",
    );
    let reopened = session.ok(device(json!({"action":"open"})));
    assert_ne!(reopened["device"], id);
    session.ok(device(
        json!({"action":"close","device":reopened["device"]}),
    ));
    session.finish();
}
