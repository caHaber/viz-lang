use super::{Engine, cli::frontend};
use std::rc::Rc;

const SOURCE: &str = r#"
pub kernel separate(a: f64, b: f64, c: f64) -> f64 { a * b + c }
pub kernel ordered_min(a: f64, b: f64) -> f64 { fmin(a, b) }
pub kernel ordered_max(a: f64, b: f64) -> f64 { fmax(a, b) }
pub kernel negated(a: f64, b: f64) -> f64 { -a + b }

pub kernel wide(p0: f64, p1: f64, p2: f64, p3: f64, p4: f64,
                p5: f64, p6: f64, p7: f64, p8: f64, p9: f64) -> f64 {
    p0 + 2.0 * p1 + 4.0 * p2 + 8.0 * p3 + 16.0 * p4 + 32.0 * p5
        + 64.0 * p6 + 128.0 * p7 + 256.0 * p8 + 512.0 * p9
}

pub fn comparisons(a: f64, b: f64, c: f64, d: f64) -> f64
    requires a == b
    requires a != c
    requires c < d
    requires a <= d
    ensures result > 1.0
    ensures result >= 2.0
{
    d - c
}

pub fn first_failure(a: f64, b: f64, c: f64) -> f64
    requires a / b > 0.0
    requires c > 0.0
    ensures result > 1.0
    ensures result / (c - 1.0) > 0.0
{
    a / c
}
"#;

enum Expected {
    Value(f64),
    Error(&'static str, &'static str),
}

fn check_cases(name: &str, cases: &[(&[f64], Expected)]) {
    let (plan, _) = frontend(SOURCE, name).unwrap();
    let backends = [
        #[cfg(feature = "cranelift")]
        "cranelift",
        #[cfg(feature = "llvm")]
        "llvm",
    ];
    let sentinel = f64::from_bits(0x3ff0_1234_5678_9abc);
    for backend in backends {
        let engine = Engine::new(backend).unwrap();
        let (kernel, _) = engine.jit(Rc::clone(&plan)).unwrap();
        for (args, expected) in cases {
            let mut output = sentinel;
            let status = kernel.invoke(args, &mut output).unwrap();
            let label = format!("{backend} {name}{args:?}");
            let interpreted = plan.evaluate(args);
            match *expected {
                Expected::Value(value) => {
                    assert_eq!(status, 0, "{label}");
                    assert_eq!(output.to_bits(), value.to_bits(), "{label}");
                    assert_eq!(interpreted.unwrap().to_bits(), value.to_bits(), "{label}");
                }
                Expected::Error(code, message) => {
                    assert_ne!(status, 0, "{label}");
                    assert_eq!(output.to_bits(), sentinel.to_bits(), "{label}");
                    let actual = plan.diagnostic(status).unwrap();
                    let oracle = interpreted.unwrap_err();
                    assert_eq!(actual.code, code, "{label}");
                    assert!(actual.message.contains(message), "{label}: {actual:?}");
                    assert_eq!(actual.message, oracle.message, "{label}");
                    assert_eq!(actual.details, oracle.details, "{label}");
                }
            }
        }
    }
}

#[test]
fn jit_preserves_separate_rounding_and_left_zero_ties() {
    use Expected::Value;
    let up = 1.0 + f64::EPSILON;
    check_cases(
        "separate",
        &[
            (&[up, 1.0 - f64::EPSILON, -1.0], Value(0.0)),
            (&[up, up, -1.0 - 2.0 * f64::EPSILON], Value(0.0)),
            (&[f64::from_bits(1), 1.0, 0.0], Value(f64::from_bits(1))),
        ],
    );
    for name in ["ordered_min", "ordered_max"] {
        check_cases(
            name,
            &[(&[-0.0, 0.0], Value(-0.0)), (&[0.0, -0.0], Value(0.0))],
        );
    }
    check_cases(
        "negated",
        &[(&[0.0, -0.0], Value(-0.0)), (&[-0.0, -0.0], Value(0.0))],
    );
}

#[test]
fn jit_reads_and_validates_wide_arguments_in_order() {
    use Expected::{Error, Value};
    check_cases(
        "wide",
        &[
            (&[1., 2., 3., 4., 5., 6., 7., 8., 9., 10.], Value(9217.)),
            (&[0., 0., 0., 0., 0., 0., 0., 0., 1., -2.], Value(-768.)),
            (
                &[0., 0., 0., 0., 0., 0., 0., 0., f64::NAN, f64::INFINITY],
                Error("E_ARG", "argument p8 must be f64"),
            ),
        ],
    );
}

#[test]
fn jit_reports_the_first_failure_and_does_not_store() {
    use Expected::{Error, Value};
    check_cases(
        "comparisons",
        &[
            (&[1., 1., 0., 2.], Value(2.)),
            (&[-0., 0., 1., 3.], Value(2.)),
            (&[1., 2., 0., 2.], Error("E_REQUIRES", "clause 1")),
            (&[1., 1., 1., 2.], Error("E_REQUIRES", "clause 2")),
            (&[1., 1., 2., 2.], Error("E_REQUIRES", "clause 3")),
            (&[3., 3., 0., 2.], Error("E_REQUIRES", "clause 4")),
            (&[1., 1., 0., 1.], Error("E_ENSURES", "clause 1")),
            (&[1., 1., 0., 1.5], Error("E_ENSURES", "clause 2")),
        ],
    );
    check_cases(
        "first_failure",
        &[
            (&[f64::NAN, 0., 0.], Error("E_ARG", "argument a")),
            (&[1., -0., -1.], Error("E_TRAP", "division by zero")),
            (&[-1., 1., 0.], Error("E_REQUIRES", "clause 1")),
            (&[1., 1., 0.], Error("E_REQUIRES", "clause 2")),
            (&[f64::MAX, 1., 0.5], Error("E_TRAP", "non-finite")),
            (&[1., 1., 1.], Error("E_ENSURES", "clause 1")),
            (
                &[2., 1., 1.],
                Error("E_TRAP", "ensures clause 2 failed: division by zero"),
            ),
            (&[4., 1., 2.], Value(2.)),
        ],
    );
}

#[test]
fn public_jit_retains_plan_and_matches_interpreter_diagnostics() {
    let backends = [
        #[cfg(feature = "cranelift")]
        "cranelift",
        #[cfg(feature = "llvm")]
        "llvm",
    ];
    assert!(Engine::new("").is_err());
    for name in backends {
        let engine = Engine::new(name).unwrap();
        let (plan, _) = frontend(SOURCE, "first_failure").unwrap();
        let (jit, timing) = engine.jit(plan).unwrap();
        assert!(timing["total_ns"].is_u64());
        for args in [
            &[1., 2.][..],
            &[1., f64::INFINITY, f64::NAN],
            &[1., -0., 0.],
            &[1., 1., 1.],
        ] {
            assert_eq!(
                jit.evaluate(args).unwrap_err(),
                jit.plan().evaluate(args).unwrap_err()
            );
        }
        assert_eq!(
            jit.evaluate(&[4., 1., 2.]).unwrap().to_bits(),
            2.0f64.to_bits()
        );

        let arm = engine.info("aarch64-unknown-linux-gnu").unwrap();
        let x86 = engine.info("x86_64-unknown-linux-gnu").unwrap();
        assert_eq!(arm["backend"], name);
        assert_eq!(x86["backend"], name);
        assert_eq!(arm["symbol"], "viz_entry");
        assert_eq!(arm["object_format"], "ELF64");
        assert!(!arm["version"].as_str().unwrap().is_empty());
        if name == "llvm" {
            assert!(arm["version"].as_str().unwrap().starts_with("19."));
        }
        assert_ne!(arm["codegen_id"], x86["codegen_id"]);
        assert!(engine.info("wasm32-unknown-unknown").is_err());
    }
}

// The llvm generator opens libLLVM at run time, so a missing or foreign
// library has to come back as a reason the caller can show, never a crash.
#[cfg(feature = "llvm")]
#[test]
fn llvm_loader_explains_a_library_it_cannot_use() {
    use super::libllvm::{open, require_major};
    let absent = open(c"libLLVM-absent.so.19.1").err().unwrap();
    assert!(
        absent.starts_with("libLLVM-absent.so.19.1: cannot open shared object file"),
        "{absent}"
    );
    let foreign = open(c"libc.so.6").err().unwrap();
    assert_eq!(foreign, "libc.so.6 has no LLVMGetVersion");

    assert_eq!(require_major("libLLVM.so.19.1", [19, 1, 7]), Ok(()));
    assert_eq!(
        require_major("libLLVM.so.19.1", [18, 1, 8]),
        Err("libLLVM.so.19.1 reports LLVM 18.1.8; this build needs LLVM 19".into())
    );
    assert!(require_major("libLLVM.so.19.1", [20, 1, 0]).is_err());
}
