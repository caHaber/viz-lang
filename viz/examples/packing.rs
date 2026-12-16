//! Release-mode Arrow packing throughput check: `cargo run -p viz-runtime --release --example packing`.
//! Uses the checked-in real Arrow IPC Iris file and reports rows and packed bytes
//! per second for repeated packing, with fixture decode/validation outside timing.
use std::{collections::BTreeSet, fs, time::Instant};
use viz_lang_compiler::{GpuKernel, Precision, Stage, parse};
use viz_runtime::input::Frame;

fn main() {
    let source = r#"pub chart perf(sepal: f64, petal: f64) { missing reject; rows |> scatter(sepal, petal) as "Iris"; }"#;
    let program = parse(source).unwrap();
    let def = &program["perf"];
    let arg = std::env::args().nth(1);
    let owned = arg.as_deref().map(fs::read).transpose().unwrap();
    let bytes: &[u8] = owned
        .as_deref()
        .unwrap_or(include_bytes!("../../arrow/fixtures/iris.arrow"));
    let decode_iterations = 5usize;
    let decode_start = Instant::now();
    let mut frame = None;
    for _ in 0..decode_iterations {
        frame = Some(Frame::arrow(def, bytes).unwrap());
    }
    let decode_elapsed = decode_start.elapsed();
    let frame = frame.unwrap();
    let kernel = GpuKernel {
        id: String::new(),
        chart_id: String::new(),
        shader_hash: String::new(),
        checker: String::new(),
        precision: Precision::F32,
        stage: Stage::Project,
        columns: 2,
        marks: 1,
        workgroup: 64,
        obligations: BTreeSet::new(),
        wgsl: String::new(),
        linked_program: None,
    };
    let iterations = if frame.table.retained.len() > 100_000 {
        50
    } else {
        100_000
    };
    let start = Instant::now();
    let mut checksum = 0usize;
    for _ in 0..iterations {
        checksum = checksum.wrapping_add(frame.pack(def, &kernel).unwrap().words.len());
    }
    let elapsed = start.elapsed();
    let one = frame.pack(def, &kernel).unwrap();
    let n = frame.table.retained.len();
    assert_eq!(one.words.len(), n * 2);
    if arg.is_none() {
        assert_eq!(one.words[0], 5.1f32.to_bits());
        assert_eq!(one.words[1], 1.4f32.to_bits());
    }
    if n > viz_lang_compiler::webgpu::MAX_PAIRS {
        assert_eq!(
            Frame::arrow(def, bytes)
                .unwrap()
                .reference(def)
                .unwrap_err()
                .code,
            "E_LIMIT"
        );
    }
    let rows = frame.table.retained.len() * iterations;
    println!(
        "fixture_bytes={} batches={} rows/iteration={} decode_iterations={} decode_elapsed={decode_elapsed:?} decode_rows/s={:.0} pack_iterations={} pack_elapsed={elapsed:?} pack_rows/s={:.0} packed_MiB/s={:.1} checksum={checksum}",
        bytes.len(),
        frame.metadata["batches"].as_u64().unwrap_or(0),
        frame.table.retained.len(),
        decode_iterations,
        (frame.table.retained.len() * decode_iterations) as f64 / decode_elapsed.as_secs_f64(),
        iterations,
        rows as f64 / elapsed.as_secs_f64(),
        (checksum * 4) as f64 / 1_048_576. / elapsed.as_secs_f64()
    );
}
