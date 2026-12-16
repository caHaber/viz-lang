use std::collections::BTreeSet;
use viz_lang_compiler::{GpuKernel, Precision, Stage, parse};
use viz_runtime::input::Frame;

#[test]
fn packs_arrow_numeric_columns_directly() {
    let source = r#"pub chart perf(sepal: f64, petal: f64) { missing reject; rows |> scatter(sepal, petal) as "Iris"; }"#;
    let program = parse(source).unwrap();
    let def = &program["perf"];
    let bytes = include_bytes!("../../arrow/fixtures/iris.arrow");
    let frame = Frame::arrow(def, bytes).unwrap();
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
    let packed = frame.pack(def, &kernel).unwrap();
    assert_eq!(packed.words.len(), 300);
    assert_eq!(packed.words[0], (5.1f32).to_bits());
    assert_eq!(packed.words[1], (1.4f32).to_bits());
}
