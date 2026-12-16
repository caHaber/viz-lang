//! Frozen inputs match bench/numeric.mjs. Correctness is checked before
//! timing a batch. Keep all oracle and diagnostic work outside that loop.
use super::{Engine, Jit, NumericPlan, Report, cli::frontend, diagnostic};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, hint::black_box, rc::Rc, time::Instant};

const WORKLOAD: &str = include_str!("../../../bench/fixtures/numeric.viz");
const CASES: &str = include_str!("../../../bench/fixtures/numeric.json");
const BATCH: usize = 4096;
const WARMUPS: usize = 8;
const SENTINEL: f64 = f64::from_bits(0x3fbcdef123456789);

pub fn memory() -> Value {
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    let read = |name: &str| {
        status.lines().find_map(|line| {
            line.strip_prefix(name)?
                .split_whitespace()
                .next()?
                .parse::<u64>()
                .ok()
        })
    };
    // Executable virtual mappings include shared objects. Only the change
    // from the same process before compilation is useful for comparisons.
    let executable = fs::read_to_string("/proc/self/maps").ok().map(|maps| {
        maps.lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                let (start, end) = fields.next()?.split_once('-')?;
                if !fields.next()?.contains('x') {
                    return None;
                }
                Some(usize::from_str_radix(end, 16).ok()? - usize::from_str_radix(start, 16).ok()?)
            })
            .sum::<usize>()
    });
    json!({"rss_kib":read("VmRSS:"),"peak_kib":read("VmHWM:"),"virtual_exec_bytes":executable})
}

fn reference(name: &str, [a, b, c]: [f64; 3]) -> f64 {
    match name {
        "affine" => a * b + c,
        "window" => {
            let x = if a >= b { a } else { b };
            if x <= c { x } else { c }
        }
        "contrast" => (a - b) / (a + b) * c,
        "guarded" => a / b + c,
        _ => unreachable!(),
    }
}

fn boundary(kernel: &Jit, args: &[f64], expected: &str) -> Result<u32, String> {
    let mut out = SENTINEL;
    let status = kernel.invoke(args, &mut out).map_err(diagnostic)?;
    match kernel.plan.evaluate(args) {
        Ok(value)
            if status == 0
                && value.to_bits() == out.to_bits()
                && expected
                    .parse::<f64>()
                    .is_ok_and(|v| v.to_bits() == out.to_bits()) => {}
        Err(error)
            if status != 0
                && error.code == expected
                && out.to_bits() == SENTINEL.to_bits()
                && kernel.plan.diagnostic(status).as_ref() == Some(&error) => {}
        result => {
            return Err(format!(
                "{} {args:?} expected {expected}, reference {result:?}, machine status {status}, output {out:?}",
                kernel.plan.name()
            ));
        }
    }
    Ok(status)
}

fn validate(kernel: &Jit) -> Result<Vec<u32>, String> {
    type Cases = BTreeMap<String, Vec<([String; 3], String)>>;
    let table: Cases = serde_json::from_str(CASES).map_err(|e| e.to_string())?;
    let mut statuses = Vec::new();
    for (inputs, expected) in &table[kernel.plan.name()] {
        let args = inputs
            .each_ref()
            .map(|n| n.parse::<f64>().expect("numeric fixture"));
        statuses.push(boundary(kernel, &args, expected)?);
    }
    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        for slot in 0..3 {
            let mut args = [1.0; 3];
            args[slot] = value;
            if boundary(kernel, &args, "E_ARG")? != slot as u32 + 1 {
                return Err("incorrect argument ordinal".into());
            }
        }
    }
    Ok(statuses)
}

pub fn bench(
    engine: Engine,
    plan: &Rc<NumericPlan>,
    source: &str,
    samples: usize,
    compiles: usize,
) -> Report {
    if source != WORKLOAD
        || plan.arity() != 3
        || !matches!(plan.name(), "affine" | "contrast" | "window" | "guarded")
    {
        return Err("bench requires a frozen numeric.viz definition".into());
    }
    let (kernel, cold) = engine.jit(Rc::clone(plan)).map_err(diagnostic)?;
    let mut output = SENTINEL;
    let first = Instant::now();
    let status = kernel
        .invoke(black_box(&[0., 1., 2.]), &mut output)
        .map_err(diagnostic)?;
    let first_ns = first.elapsed().as_nanos() as u64;
    if status != 0 || output.to_bits() != reference(plan.name(), [0., 1., 2.]).to_bits() {
        return Err("invalid first call".into());
    }
    let loaded = memory();
    let statuses = validate(&kernel)?;
    let mut rows = Vec::with_capacity(BATCH);
    let mut checksum = 0.;
    for i in 0..BATCH {
        let args = [
            (i % 257) as f64 / 32.,
            1. + (i % 16) as f64 / 16.,
            2. + (i % 7) as f64 / 8.,
        ];
        let expected = reference(plan.name(), args);
        if expected.to_bits() != kernel.evaluate(&args).map_err(diagnostic)?.to_bits()
            || expected.to_bits() != plan.evaluate(&args).map_err(super::diagnostic)?.to_bits()
        {
            return Err(format!("row {i} does not match reference"));
        }
        checksum += expected;
        rows.push(args);
    }
    let mut times = Vec::with_capacity(samples);
    let entry = kernel.entry();
    for sample in 0..samples + WARMUPS {
        let mut sum = 0.;
        let mut failures = 0;
        let start = Instant::now();
        for args in &rows {
            // SAFETY: the live kernel owns this function. The checked
            // three-element workload, input and disjoint output use its ABI.
            failures |= unsafe { entry(args.as_ptr(), &mut output) };
            sum += output;
        }
        let ns = start.elapsed().as_nanos() as u64;
        if failures != 0 || black_box(sum).to_bits() != checksum.to_bits() {
            return Err("batch mismatch".into());
        }
        if sample >= WARMUPS {
            times.push(ns);
        }
    }
    drop(kernel);
    let mut repeated = Vec::new();
    let mut frontend_times = Vec::new();
    for _ in 0..compiles {
        let (fresh, front) = frontend(black_box(source), plan.name())?;
        if fresh.definition_id() != plan.definition_id() {
            return Err("different plan".into());
        }
        let (code, compile) = engine.jit(fresh).map_err(diagnostic)?;
        validate(&code)?;
        repeated.push(compile);
        frontend_times.push(front);
    }
    Ok(
        json!({"first_compile":cold,"repeated":repeated,"repeated_frontend":frontend_times,
        "memory_loaded":loaded,"memory_after":memory(),"first_call_ns":first_ns,
        "checked_cases":statuses.len(),"statuses":statuses,"nonfinite_cases":9,
        "batch":BATCH,"warmups":WARMUPS,"samples_ns":times,"checksum":checksum}),
    )
}
