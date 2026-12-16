use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn run(command: &str, rows: &[u8]) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_viz"))
        .args([command, "viz/examples/envelope.viz", "envelope", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start viz");
    child.stdin.take().unwrap().write_all(rows).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn native_plan_and_plot_report_the_same_sampled_source_rows() {
    let rows: Vec<_> = (24_000..27_000)
        .map(|sample| {
            let signal = match sample {
                24_012 => 100.0,
                26_012 => -100.0,
                _ => 0.0,
            };
            json!([sample as f64, signal])
        })
        .collect();
    let rows = serde_json::to_vec(&rows).unwrap();
    let plan = run("plan", &rows);
    let plot = run("plot", &rows);
    let receipt = &plan["sampling"];
    assert_eq!(receipt, &plot["sampling"]);
    assert_eq!(plan["target"], "reference");
    assert_eq!(
        plan["plan"]["passes"],
        json!(["reference", "sampling", "layout"])
    );
    assert_eq!(receipt["input_rows"], 3000);
    assert_eq!(receipt["budget"], 2048);
    let source = receipt["source_rows"].as_array().unwrap();
    assert!(source.len() <= 2048);
    for index in [0, 12, 500, 2012, 2999] {
        assert!(source.contains(&json!(index)), "source row {index}");
    }
}
