//! Run with cargo run --locked --release --example arrow_stream_gpu.
//! The workload alternates two 64-row Iris record batches across 15,625 batches.
use serde_json::{Value, json};
use std::{
    error::Error,
    time::{Duration, Instant},
};
use viz_gpu::Runtime;
use viz_lang_compiler::{gpu_kernel, parse, verify};
use viz_runtime::input::{Frame, StreamDecoder};

const ROWS: usize = 1_000_000;
const BATCH_ROWS: usize = 64;
const STAGING_ROWS: usize = 4096;
const INPUT_CHUNK_BYTES: usize = 701;
const IPC_MESSAGE_LIMIT: usize = 4096;
// Keep interior fixture values away from bin edges so this transfer test
// does not depend on a device's rounding of normalized boundary values.
const BINS: usize = 73;
const FINAL_BRUSH: [f32; 4] = [0.0, 0.0, 0.45, 1.0];
pub(crate) const SOURCE: &str = r#"
use std::links::linked_bin;
use std::links::linked_selected;

pub chart iris_stream(sepal: f64, petal: f64, petal_width: f64) {
    compute gpu;
    missing reject;
    axes "Sepal length (cm)", "Petal length (cm)", "Petal width (cm)";
    link {
        projection x, y;
        histogram z, 73;
        using linked_bin, linked_selected;
    }
    performance {
        resident gpu;
        max_readback 0.bytes;
        max_allocations 4;
        complexity linear;
    }
    rows |> scatter3d(sepal, petal, petal_width);
}
"#;

fn millis(elapsed: Duration) -> f64 {
    elapsed.as_secs_f64() * 1_000.0
}

pub fn run() -> Result<Value, Box<dyn Error>> {
    let program = parse(SOURCE)?;
    let verified = verify(&program)?;
    let def = &program["iris_stream"];
    let kernel = gpu_kernel(&program, &verified.facts, "iris_stream")?;
    let plan = kernel.plan_linked_rows(def, ROWS)?;
    assert!(plan.resident);
    assert_eq!(plan.transfers.readback + plan.transfers.metadata, 0);

    let data = include_bytes!("../arrow/fixtures/iris.arrows");
    let schema_end = u32::from_le_bytes(data[4..8].try_into()?) as usize + 8;
    let mut probe = StreamDecoder::new(IPC_MESSAGE_LIMIT, IPC_MESSAGE_LIMIT);
    let (record_end, first) = probe.push(data)?;
    let first = first.ok_or("missing the fixture's first record batch")?;
    assert_eq!(first.rows, BATCH_ROWS);
    let known_first = Frame::arrow_batch(def, first)?.pack(def, &kernel)?.words;
    let (second_len, second) = probe.push(&data[record_end..])?;
    let second = second.ok_or("missing the fixture's second record batch")?;
    assert_eq!(second.rows, BATCH_ROWS);
    let known_second = Frame::arrow_batch(def, second)?.pack(def, &kernel)?.words;
    let records = [
        &data[schema_end..record_end],
        &data[record_end..record_end + second_len],
    ];
    let mut decoder = StreamDecoder::new(IPC_MESSAGE_LIMIT, IPC_MESSAGE_LIMIT);
    let mut runtime = pollster::block_on(Runtime::new())?;
    let started = Instant::now();
    let mut upload = runtime.allocate_stream_input(ROWS, kernel.columns)?;
    let allocation = started.elapsed();
    let mut staging = Vec::with_capacity(STAGING_ROWS * kernel.columns);
    let mut decode_time = Duration::ZERO;
    let mut pack_time = Duration::ZERO;
    let mut first_upload = Duration::ZERO;
    let mut additional_uploads = Duration::ZERO;
    let mut queued_uploads = 0;
    let mut accepted_rows = 0;
    let mut uploaded_rows = 0;
    let mut ipc_bytes = schema_end;
    let stream_start = Instant::now();
    let (used, batch) = decoder.push(&data[..schema_end])?;
    let schema_time = stream_start.elapsed();
    assert_eq!(used, schema_end);
    assert!(batch.is_none());
    for batch_index in 0..ROWS / BATCH_ROWS {
        let record = records[batch_index % records.len()];
        ipc_bytes += record.len();
        for bytes in record.chunks(INPUT_CHUNK_BYTES) {
            let started = Instant::now();
            let (used, batch) = decoder.push(bytes)?;
            decode_time += started.elapsed();
            assert_eq!(used, bytes.len());
            let Some(batch) = batch else { continue };
            let started = Instant::now();
            assert_eq!(batch.rows, BATCH_ROWS);
            let packed = Frame::arrow_batch(def, batch)?.pack(def, &kernel)?;
            staging.extend_from_slice(&packed.words);
            accepted_rows += BATCH_ROWS;
            pack_time += started.elapsed();
        }
        if uploaded_rows == 0
            || staging.len() == STAGING_ROWS * kernel.columns
            || accepted_rows == ROWS
        {
            let started = Instant::now();
            runtime.write_stream_input(&mut upload, &staging)?;
            runtime.flush_stream_input()?;
            if uploaded_rows == 0 {
                first_upload = started.elapsed();
            } else {
                additional_uploads += started.elapsed();
            }
            uploaded_rows += staging.len() / kernel.columns;
            staging.clear();
            queued_uploads += 1;
        }
    }
    let marker = &data[data.len() - 8..];
    let started = Instant::now();
    let (used, batch) = decoder.push(marker)?;
    assert_eq!(used, marker.len());
    assert!(batch.is_none());
    decoder.finish()?;
    let framing = schema_time + started.elapsed();
    let uploaded = upload.finish()?;
    ipc_bytes += marker.len();
    let stream_time = stream_start.elapsed();
    assert_eq!(accepted_rows, ROWS);
    assert_eq!(uploaded_rows, ROWS);
    assert!(staging.is_empty());

    let started = Instant::now();
    let resident = runtime.dispatch_uploaded(&kernel, &uploaded, None)?;
    runtime.wait()?;
    let project_time = started.elapsed();

    let started = Instant::now();
    let surface = runtime.render_linked_plan(&resident, &plan, [256, 192], [0.7, 0.5])?;
    runtime.wait()?;
    let first_draw_time = started.elapsed();

    let mut redraws = Vec::new();
    for brush in [[0.0, 0.0, 0.7, 1.0], [0.15, 0.0, 0.8, 1.0], FINAL_BRUSH] {
        let started = Instant::now();
        runtime.set_linked_brush(&surface, brush)?;
        runtime.wait()?;
        redraws.push(millis(started.elapsed()));
    }

    // One explicit counter inspection follows all queue-complete frames.
    let started = Instant::now();
    let histogram = runtime.linked_histogram(&surface)?;
    let inspect_time = started.elapsed();
    assert_eq!(histogram.len() * 4, plan.transfers.inspection);
    assert_histogram(&histogram, [&known_first, &known_second]);

    Ok(json!({
        "adapter": {"name": runtime.adapter.name, "backend": format!("{:?}", runtime.adapter.backend),
                    "type": format!("{:?}", runtime.adapter.device_type),
                    "driver": runtime.adapter.driver, "driver_info": runtime.adapter.driver_info},
        "workload": {"fixture": "arrow/fixtures/iris.arrows", "batch_rows": BATCH_ROWS,
                     "rows": ROWS, "ipc_chunks_max_bytes": INPUT_CHUNK_BYTES,
                     "viewport": [surface.width, surface.height], "histogram_bins": BINS,
                     "precision": "Arrow f64 packed to f32"},
        "bytes": {"ipc_input": ipc_bytes,
                  "max_coalesced_host_words_payload": STAGING_ROWS * kernel.columns * 4,
                  "max_pending_upload_payload": STAGING_ROWS * kernel.columns * 4,
                  "ipc_decoder_per_message_limits": {"metadata": IPC_MESSAGE_LIMIT, "body": IPC_MESSAGE_LIMIT},
                  "input_upload": plan.transfers.upload,
                  "first_upload": BATCH_ROWS * kernel.columns * 4,
                  "additional_uploads": plan.transfers.upload - BATCH_ROWS * kernel.columns * 4,
                  "resident_coordinates": resident.byte_len,
                  "interaction_uniforms_per_frame": 24,
                  "interaction_coordinate_readback": 0,
                  "histogram_inspection": plan.transfers.inspection},
        "queue_upload_submissions": queued_uploads,
        "milliseconds": {"allocate_input": millis(allocation), "decode_framing": millis(framing),
                         "decode_records": millis(decode_time),
                         "pack_records": millis(pack_time), "ingest_total": millis(stream_time),
                         "first_upload_queue_complete": millis(first_upload),
                         "additional_uploads_queue_complete": millis(additional_uploads),
                         "project_queue_complete": millis(project_time),
                         "first_draw_queue_complete": millis(first_draw_time),
                         "redraw_queue_complete": redraws,
                         "explicit_histogram_inspection": millis(inspect_time)},
        "histogram": {"total": histogram[0], "selected": histogram[1]}
    }))
}

fn assert_histogram(histogram: &[u32], known: [&[u32]; 2]) {
    let batch_count = ROWS / BATCH_ROWS;
    let points: Vec<_> = known
        .into_iter()
        .zip([batch_count.div_ceil(2), batch_count / 2])
        .flat_map(|(words, copies)| {
            words.as_chunks::<3>().0.iter().map(move |point| {
                (
                    [f32::from_bits(point[0]), f32::from_bits(point[2])],
                    copies as u32,
                )
            })
        })
        .collect();
    let min: [f32; 2] = std::array::from_fn(|axis| {
        points
            .iter()
            .map(|(point, _)| point[axis])
            .fold(f32::INFINITY, f32::min)
    });
    let max: [f32; 2] = std::array::from_fn(|axis| {
        points
            .iter()
            .map(|(point, _)| point[axis])
            .fold(f32::NEG_INFINITY, f32::max)
    });
    let mut all = [0; BINS];
    let mut selected = [0; BINS];
    for ([x, z], copies) in points {
        let x = (x - min[0]) / (max[0] - min[0]);
        let z = (z - min[1]) / (max[1] - min[1]);
        let bin = ((z * BINS as f32) as usize).min(BINS - 1);
        all[bin] += copies;
        if x <= FINAL_BRUSH[2] {
            selected[bin] += copies;
        }
    }
    assert_eq!(histogram[0], ROWS as u32);
    assert_eq!(histogram[1], selected.iter().sum::<u32>());
    assert!(histogram[1] > 0 && histogram[1] < histogram[0]);
    assert_eq!(&histogram[4..4 + BINS], all.as_slice());
    assert_eq!(&histogram[4 + BINS..], selected.as_slice());
}

#[cfg(not(test))]
fn main() -> Result<(), Box<dyn Error>> {
    println!("{}", serde_json::to_string_pretty(&run()?)?);
    Ok(())
}
