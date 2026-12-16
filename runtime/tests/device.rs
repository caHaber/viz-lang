use viz_gpu::Runtime;
use viz_lang_compiler::{gpu_kernel, parse, verify};

fn kernel(source: &str, name: &str) -> viz_lang_compiler::GpuKernel {
    let program = parse(source).unwrap();
    let report = verify(&program).unwrap();
    gpu_kernel(&program, &report.facts, name).unwrap()
}

#[test]
#[ignore = "requires a physical GPU adapter; run with --include-ignored"]
fn guarded_integer_float_reduction_and_uploaded_buffer_reuse() {
    let mut runtime = pollster::block_on(Runtime::new()).unwrap();
    eprintln!(
        "GPU adapter: {} ({:?})",
        runtime.adapter.name, runtime.adapter.backend
    );

    let integer = kernel(
        "chart c(x:i64){missing reject;line(to_float(x),to_float(x));}",
        "c",
    );
    let uploaded = runtime.upload(&[2, 3], 1).unwrap();
    let a = runtime
        .dispatch_uploaded(&integer, &uploaded, None)
        .unwrap();
    assert_eq!(runtime.read(&a).unwrap()[0][3], 1);
    assert_eq!(runtime.read(&a).unwrap()[1][3], 1);

    let float = kernel(
        "chart c(x:f64){missing reject;compute gpu;line(x,x*x);}",
        "c",
    );
    let f = runtime.dispatch(&float, &[1.5f32.to_bits()], None).unwrap();
    let value = runtime.read(&f).unwrap()[0];
    assert!((f32::from_bits(value[0]) - 1.5).abs() < 0.001);
    assert!((f32::from_bits(value[1]) - 2.25).abs() < 0.001);

    let reduce = kernel(
        "chart c(g:String,x:f64){missing reject;compute gpu;data rows |> group_by(g) |> summarize(n=count(),avg=mean(x));line(group_index,avg);}",
        "c",
    );
    let words = [2.0f32.to_bits(), 1.0f32.to_bits(), 0, 3.0f32.to_bits()];
    let input = runtime.upload(&words, reduce.columns).unwrap();
    let r = runtime.dispatch_uploaded(&reduce, &input, Some(1)).unwrap();
    assert_eq!(r.rows, 2);
    let records = runtime.read(&r).unwrap();
    assert_eq!(records[0][3], 1.0f32.to_bits());
    assert!((f32::from_bits(records[1][0]) - 2.0).abs() < 0.001);
}
