use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};
use viz_runtime::arrow_revision::{MAX_IPC_BYTES, arrow_ipc_id, review_arrow, review_arrow_keyed};

const BEFORE: &[u8] = include_bytes!("../arrow/fixtures/buoy-before.arrows");
const AFTER: &[u8] = include_bytes!("../arrow/fixtures/buoy-after.arrows");

fn packet(bytes: &[u8]) -> Value {
    json!({"ipc":STANDARD.encode(bytes),"data_id":arrow_ipc_id(bytes)})
}

#[test]
fn session_keyed_arrow_review_preserves_positional_wire_and_rejects_invalid_requests() {
    let before = packet(BEFORE);
    let after = packet(AFTER);
    let request = json!({"op":"review_arrow","before":before,"after":after});
    let mut keyed = request.clone();
    keyed["key"] = json!("station");
    let mut null = request.clone();
    null["key"] = Value::Null;
    let mut object = request.clone();
    object["key"] = json!({"private-input": "private-value"});
    let mut empty = keyed.clone();
    empty["key"] = json!("");
    let mut absent = keyed.clone();
    absent["key"] = json!("private-key");
    let mut stale = keyed.clone();
    stale["after"]["data_id"] = before["data_id"].clone();
    let mut malformed = keyed.clone();
    malformed["after"]["private-field"] = json!("private-value");
    let mut budget = keyed.clone();
    budget["after"] = packet(&vec![0; MAX_IPC_BYTES + 4]);

    let mut child = Command::new(env!("CARGO_BIN_EXE_viz"))
        .arg("session")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        for value in [
            request, keyed, null, object, empty, absent, stale, malformed, budget,
        ] {
            writeln!(stdin, "{value}").unwrap();
        }
    }
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    assert!(result.stderr.is_empty());
    let output = String::from_utf8(result.stdout).unwrap();
    for private in ["private-", "B-12", "station"] {
        assert!(!output.contains(private), "{output}");
    }
    let replies: Vec<Value> = output
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies.len(), 9);
    let positional =
        review_arrow(BEFORE, &arrow_ipc_id(BEFORE), AFTER, &arrow_ipc_id(AFTER)).unwrap();
    assert_eq!(replies[0]["ok"], serde_json::to_value(positional).unwrap());
    let exact = review_arrow_keyed(
        BEFORE,
        &arrow_ipc_id(BEFORE),
        AFTER,
        &arrow_ipc_id(AFTER),
        "station",
    )
    .unwrap();
    assert_eq!(replies[1]["ok"], serde_json::to_value(exact).unwrap());
    assert!(replies[1]["ok"]["key_column"].is_number());
    for i in [2, 3, 7] {
        assert_eq!(replies[i]["error"]["code"], "E_REQUEST");
    }
    for reply in &replies[4..7] {
        assert_eq!(reply["error"]["code"], "E_ARROW_REVISION");
    }
    assert!(
        replies[8]["ok"]["unavailable"]
            .as_str()
            .unwrap()
            .contains("limits")
    );
}
