use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};
use viz_runtime::arrow_revision::{MAX_IPC_BYTES, arrow_ipc_id, review_arrow};

const INPUT: &[u8] = include_bytes!("../arrow/fixtures/normalized.arrows");

fn packet(bytes: &[u8]) -> Value {
    json!({"ipc":STANDARD.encode(bytes),"data_id":arrow_ipc_id(bytes)})
}

#[test]
fn arrow_review_requires_no_program_and_matches_shared_report() {
    let mut modified = INPUT.to_vec();
    let offset = modified
        .windows(9)
        .position(|words| words == b"local-enu")
        .unwrap();
    modified[offset..offset + 9].copy_from_slice(b"other-enu");
    let large = vec![0; MAX_IPC_BYTES + 8];
    let before = packet(INPUT);
    let same = json!({"op":"review_arrow","before":before,"after":before});
    let schema = json!({"op":"review_arrow","before":before,"after":packet(&modified)});
    let large = json!({"op":"review_arrow","before":before,"after":packet(&large)});
    let bad_hash = json!({"op":"review_arrow","before":before,"after":{
        "ipc":before["ipc"],"data_id":"private-hash-value"
    }});
    let bad_codec = json!({"op":"review_arrow","before":before,"after":{
        "ipc":"! private base64", "data_id":before["data_id"]
    }});
    let truncated = json!({"op":"review_arrow","before":before,
        "after":packet(&INPUT[..INPUT.len()-4])
    });

    let mut session = Command::new(env!("CARGO_BIN_EXE_viz"))
        .arg("session")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    {
        let mut stdin = session.stdin.take().unwrap();
        for request in [same, schema, bad_hash, bad_codec, truncated, large] {
            writeln!(stdin, "{request}").unwrap();
        }
    }
    let output = session.wait_with_output().unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let output = String::from_utf8(output.stdout).unwrap();
    assert!(!output.contains("private"));
    assert!(!output.contains("local-enu"));
    assert!(!output.contains("other-enu"));
    let replies: Vec<Value> = output
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(replies.len(), 6);
    let exact_id = arrow_ipc_id(INPUT);
    let exact = review_arrow(INPUT, &exact_id, INPUT, &exact_id).unwrap();
    assert_eq!(replies[0]["ok"], serde_json::to_value(exact).unwrap());
    assert_eq!(replies[0]["ok"]["rows"]["before"], 2401);
    assert_eq!(replies[0]["ok"]["logical_equal"], true);
    assert!(
        replies[1]["ok"]["unavailable"]
            .as_str()
            .unwrap()
            .contains("schemas")
    );
    for reply in &replies[2..5] {
        assert_eq!(reply["error"]["code"], "E_ARROW_REVISION");
    }
    assert!(
        replies[5]["ok"]["unavailable"]
            .as_str()
            .unwrap()
            .contains("limits")
    );
}
