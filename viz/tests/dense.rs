use std::collections::BTreeSet;
use viz_lang_compiler::{GpuKernel, Precision, Stage, parse};
use viz_runtime::dense::{reference, validate, validate_layout};

fn def() -> viz_lang_compiler::Program {
    parse(
        r#"pub chart perf(x: f64, y: f64) { missing reject; rows |> scatter(x, y) as "Points"; }"#,
    )
    .unwrap()
}
fn kernel() -> GpuKernel {
    GpuKernel {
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
    }
}
fn columns() -> Vec<String> {
    vec!["x".into(), "y".into()]
}

#[test]
fn validates_and_materializes_row_major_data() {
    let p = def();
    let d = &p["perf"];
    let words = [
        1.25f32.to_bits(),
        (-2.0f32).to_bits(),
        0.0f32.to_bits(),
        7.0f32.to_bits(),
    ];
    validate(d, &kernel(), &words, Precision::F32, &columns()).unwrap();
    let t = reference(d, &words, Precision::F32, &columns()).unwrap();
    assert_eq!(t.retained, [0, 1]);
    assert_eq!(t.rows[0][0].as_f64(), Some(1.25));
    assert_eq!(t.rows[0][1].as_f64(), Some(-2.0));
}

#[test]
fn rejects_schema_shape_nonfinite_and_subnormal() {
    let p = def();
    let d = &p["perf"];
    assert!(validate_layout(d, &[0], Precision::F32, &columns()).is_err());
    assert!(validate_layout(d, &[0, 0], Precision::F32, &["y".into(), "x".into()]).is_err());
    assert!(validate_layout(d, &[f32::NAN.to_bits(), 0], Precision::F32, &columns()).is_err());
    assert!(
        validate_layout(
            d,
            &[f32::from_bits(1).to_bits(), 0],
            Precision::F32,
            &columns()
        )
        .is_err()
    );
}

#[test]
fn checks_gpu_limit_and_reference_limit() {
    let p = def();
    let d = &p["perf"];
    let data = vec![0u32; 50_001 * 2];
    assert_eq!(
        reference(d, &data, Precision::F32, &columns())
            .unwrap_err()
            .code,
        "E_LIMIT"
    );
    let too_many = vec![0u32; (viz_lang_compiler::webgpu::MAX_GPU_PAIRS + 1) * 2];
    assert_eq!(
        validate(d, &kernel(), &too_many, Precision::F32, &columns())
            .unwrap_err()
            .code,
        "E_LIMIT"
    );
}
