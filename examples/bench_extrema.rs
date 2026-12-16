//! Frozen workload for comparing implementations of grouped extrema.
//! Keep data generation, packing, validation and readback out of the samples.
use serde_json::{Value, json};
use std::{env, hint::black_box, time::Instant};
use viz_gpu::Runtime;
use viz_lang_compiler::{CHECKER, gpu_kernel, hash, parse, verify};
use viz_runtime::input::Frame;

const SOURCE: &str = include_str!("../bench/fixtures/extrema.viz");

fn fixture(groups: usize, size: usize) -> (Vec<Value>, Vec<[f64; 2]>) {
    let mut seed = 0x1234_5678_u32;
    let mut expected = vec![[f64::INFINITY, f64::NEG_INFINITY]; groups];
    let rows = (0..groups * size)
        .map(|i| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            // Exactly representable on both f32 and f64.
            let value = (f64::from(seed >> 10) - 2_097_152.) / 128.;
            let group = i % groups;
            let pair = &mut expected[group];
            pair[0] = pair[0].min(value);
            pair[1] = pair[1].max(value);
            json!([group, value])
        })
        .collect();
    (rows, expected)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let lane = args.next().unwrap_or_else(|| "generated".into());
    let samples: usize = args.next().as_deref().unwrap_or("31").parse()?;
    if !matches!(lane.as_str(), "generated" | "interpreter" | "gpu")
        || !(1..=10000).contains(&samples)
        || args.next().is_some()
    {
        return Err("Usage: bench_extrema [generated|interpreter|gpu] [samples]".into());
    }
    let program = parse(SOURCE)?;
    let report = verify(&program)?;
    let def = &program["limits"];
    let kernel = gpu_kernel(&program, &report.facts, "limits")?;
    let mut runtime = (lane == "gpu")
        .then(|| pollster::block_on(Runtime::new()))
        .transpose()?;
    const WARMUPS: usize = 8;
    for (groups, size) in [(1024, 2), (64, 256)] {
        let (rows, expected) = fixture(groups, size);
        let frame = Frame::json(def, &rows)?;
        let mut times = Vec::with_capacity(samples);
        let mut evidence = json!({"schema":"viz-lang:extrema@1","lane":lane,"groups":groups,
            "rows_per_group":size,"seed":"12345678","warmups":WARMUPS,
            "source_id":hash(&SOURCE),"checker": &*CHECKER, "expected_id":hash(&expected)});
        if let Some(rt) = &mut runtime {
            let input = frame.pack(def, &kernel)?;
            assert_eq!(input.counts, vec![size; groups]);
            let uploaded = rt.upload(&input.words, kernel.columns)?;
            rt.wait()?;
            let mut inspected = 0;
            for i in 0..samples + WARMUPS {
                let start = Instant::now();
                let output = rt.dispatch_uploaded(&kernel, &uploaded, Some(groups))?;
                rt.wait()?;
                let elapsed = start.elapsed().as_nanos();
                if i >= WARMUPS {
                    times.push(elapsed);
                }
                if i == 0 || i + 1 == samples + WARMUPS {
                    let actual = rt.read(&output)?;
                    inspected += output.byte_len;
                    assert_eq!(actual.len(), groups * 2);
                    for (r, &want) in actual.iter().zip(expected.iter().flatten()) {
                        assert_eq!(f32::from_bits(r[3]), 1.0);
                        assert_eq!(f64::from(f32::from_bits(r[0])), want);
                    }
                }
            }
            evidence["device"] = json!({"adapter":rt.adapter.name,"api":format!("{:?}",rt.adapter.backend),
                "shader":kernel.shader_hash,"upload_bytes":input.words.len()*4,"inspection_bytes":inspected,
                "automatic_readback_bytes":0,"timed":"dispatch through queue completion on retained input"});
        } else {
            for i in 0..samples + WARMUPS {
                let mut table = frame.table.clone();
                let start = Instant::now();
                if lane == "generated" {
                    viz_runtime::summarize_table(black_box(def), black_box(&mut table))?;
                } else {
                    table.summarize_if_needed(black_box(def))?;
                }
                let elapsed = start.elapsed().as_nanos();
                if i >= WARMUPS {
                    times.push(elapsed);
                }
                assert_eq!(table.rows.len(), groups);
                for (row, [min, max]) in table.rows.iter().zip(&expected) {
                    assert_eq!(row[1].as_f64(), Some(*min));
                    assert_eq!(row[2].as_f64(), Some(*max));
                }
            }
            evidence["timed"] = json!("group and summarize a decoded table");
        }
        evidence["samples_ns"] = json!(times);
        println!("{evidence}");
    }
    Ok(())
}
