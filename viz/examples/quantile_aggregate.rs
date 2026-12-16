use serde_json::json;
use std::{env, hint::black_box, process::ExitCode, time::Instant};
use viz_lang_compiler::{Def, Table, VizResult, decode_table, parse, verify};

fn main() -> ExitCode {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let [lane] = args.as_slice() else {
        eprintln!("Usage: quantile_aggregate interpreter|generated");
        return ExitCode::FAILURE;
    };
    let summarize: fn(&Def, &mut Table) -> VizResult<()> = match lane.as_str() {
        "interpreter" => |def, table| table.summarize_if_needed(def),
        "generated" => viz_runtime::summarize_table,
        _ => {
            eprintln!("Expected interpreter or generated");
            return ExitCode::FAILURE;
        }
    };
    let source = "chart c(g:i64,x:f64) { missing drop; data rows |> group_by(g) |> summarize(q1=q1(x), median=median(x), q3=q3(x), p90=quantile(x,0.9), p99=quantile(x,0.99)); scatter(group_index,median); }";
    let program = parse(source).unwrap();
    verify(&program).unwrap();
    let def = &program["c"];
    for (groups, rows_per_group) in [(1024, 2), (64, 256)] {
        let mut state = 0x1234_5678u32;
        let data = (0..groups * rows_per_group)
            .map(|row| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                json!([row % groups, f64::from(state) / 1024.0 - 2_000_000.0])
            })
            .collect::<Vec<_>>();
        let original = decode_table(def, &data).unwrap();
        let mut samples_ns = Vec::new();
        let mut checksum = 0u64;
        for sample in 0..35 {
            let mut table = original.clone();
            let start = Instant::now();
            summarize(black_box(def), black_box(&mut table)).unwrap();
            let elapsed = start.elapsed().as_nanos();
            let digest = table.rows.iter().flatten().fold(0u64, |acc, v| {
                acc.rotate_left(9) ^ v.as_f64().unwrap().to_bits()
            });
            assert_eq!(table.rows.len(), groups);
            if sample == 0 {
                checksum = digest;
            }
            assert_eq!(checksum, digest);
            if sample >= 10 {
                samples_ns.push(elapsed);
            }
        }
        println!(
            "{}",
            json!({"lane":lane,"groups":groups,"rows_per_group":rows_per_group,"quantiles_per_group":5,"warmup":10,
                               "samples_ns":samples_ns,"checksum":format!("{checksum:016x}")})
        );
    }
    ExitCode::SUCCESS
}
