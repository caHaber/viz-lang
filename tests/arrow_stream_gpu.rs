#[path = "../examples/arrow_stream_gpu.rs"]
mod example;

#[test]
#[ignore = "requires a wgpu adapter and renders one million points"]
fn million_arrow_rows_remain_resident_across_linked_interaction_frames() {
    let result = example::run().unwrap();
    println!("{}", serde_json::to_string_pretty(&result).unwrap());
}

#[test]
fn linked_plan_from_a_row_count_matches_the_packed_plan() {
    use viz_lang_compiler::{gpu_kernel, parse, verify};
    use viz_runtime::input::{Frame, StreamDecoder};

    let program = parse(example::SOURCE).unwrap();
    let verified = verify(&program).unwrap();
    let def = &program["iris_stream"];
    let kernel = gpu_kernel(&program, &verified.facts, "iris_stream").unwrap();
    let mut decoder = StreamDecoder::new(4096, 4096);
    let (_, batch) = decoder
        .push(include_bytes!("../arrow/fixtures/iris.arrows"))
        .unwrap();
    let batch = batch.unwrap();
    let rows = batch.rows;
    let packed = Frame::arrow_batch(def, batch)
        .unwrap()
        .pack(def, &kernel)
        .unwrap();
    let baseline = kernel.plan(def, &packed.words, 0, true).unwrap();
    let streamed = kernel.plan_linked_rows(def, rows).unwrap();

    assert_eq!(streamed, baseline);
    assert_eq!(streamed.transfers.readback + streamed.transfers.metadata, 0);
    assert_eq!(streamed.transfers.inspection, 600);
    assert!(kernel.plan_linked_rows(def, 0).is_err());
    assert!(
        kernel
            .plan_linked_rows(def, kernel.abi().max_rows + 1)
            .is_err()
    );
}
