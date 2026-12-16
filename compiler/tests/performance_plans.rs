use viz_lang_compiler::{gpu_kernel, parse, validate_performance, verify};

fn checked(source: &str) -> (viz_lang_compiler::Program, viz_lang_compiler::GpuKernel) {
    let program = parse(source).unwrap();
    let report = verify(&program).unwrap();
    let kernel = gpu_kernel(&program, &report.facts, "p").unwrap();
    (program, kernel)
}

#[test]
fn resident_scatter_counts_three_buffers_and_skips_zero_readback_metadata() {
    let (program, kernel) = checked(
        r#"
        chart p(x:f64,y:f64) {
            compute gpu;
            missing reject;
            performance { resident gpu; max_readback 0.bytes; max_allocations 3; complexity linear; };
            points(x, y);
        }
    "#,
    );
    let def = &program["p"];
    let plan = kernel.plan(def, &[1, 2, 3, 4], 0, true).unwrap();
    assert!(plan.resident);
    assert_eq!(plan.allocations, 3);
    assert_eq!(plan.transfers.readback, 0);
    assert_eq!(plan.transfers.metadata, 0);
    assert!(validate_performance(def, Some(&kernel), Some(&plan)).is_ok());
}

#[test]
fn runtime_budgets_and_static_gpu_eligibility_are_enforced() {
    let (program, kernel) = checked(
        r#"
        chart p(x:f64,y:f64) {
            compute gpu;
            missing reject;
            performance { max_upload 0.bytes; };
            points(x, y);
        }
    "#,
    );
    let def = &program["p"];
    assert!(validate_performance(def, Some(&kernel), None).is_ok());
    let err = kernel.plan(def, &[1, 2], 0, true).unwrap_err();
    assert_eq!(err.code, "E_PERFORMANCE");
}

#[test]
fn readback_cap_includes_metadata_and_residency_has_a_static_allocation_floor() {
    let (program, kernel) = checked(
        r#"
        chart p(x:f64,y:f64) {
            compute gpu;
            missing reject;
            performance { resident gpu; max_readback 31.bytes; max_allocations 3; };
            points(x, y);
        }
    "#,
    );
    let def = &program["p"];
    let err = kernel.plan(def, &[1, 2], 0, true).unwrap_err();
    assert_eq!(err.code, "E_PERFORMANCE");

    let program = parse(
        r#"
        chart p(x:f64,y:f64) {
            compute gpu;
            missing reject;
            performance { resident gpu; max_allocations 2; };
            points(x, y);
        }
    "#,
    )
    .unwrap();
    let err = validate_performance(&program["p"], None, None).unwrap_err();
    assert_eq!(err.code, "E_PERFORMANCE");
    assert!(err.message.contains("at least 3"));
}

#[test]
fn resident_contract_rejects_a_non_gpu_chart_before_rows_exist() {
    let program = parse(
        r#"
        chart p(x:f64,y:f64) {
            missing reject;
            performance { resident gpu; };
            points(x, y);
        }
    "#,
    )
    .unwrap();
    let err = validate_performance(&program["p"], None, None).unwrap_err();
    assert_eq!(err.code, "E_PERFORMANCE");
}
