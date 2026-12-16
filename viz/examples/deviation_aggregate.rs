use serde_json::json;
use std::{env, hint::black_box, process::ExitCode, time::Instant};
use viz_lang_compiler::{Def, Table, VizResult, decode_table, parse, verify};

fn main() -> ExitCode {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let [lane, workload] = args.as_slice() else {
        eprintln!("Usage: deviation_aggregate interpreter|generated sd|paired|wide");
        return ExitCode::FAILURE;
    };
    let summarize: fn(&Def, &mut Table) -> VizResult<()> = match lane.as_str() {
        "interpreter" => |def, table| table.summarize_if_needed(def),
        "generated" => viz_runtime::summarize_table,
        _ => return ExitCode::FAILURE,
    };
    let reducers = match workload.as_str() {
        "sd" => "spread=sd(x)",
        "paired" => "spread=sd(x), error=se(x)",
        "wide" => "spread=se(x)",
        _ => return ExitCode::FAILURE,
    };
    let program = parse(&format!(
        "chart c(g:i64,x:f64) {{ missing reject; data rows |> group_by(g) |>
         summarize({reducers}); scatter(group_index,spread); }}"
    ))
    .unwrap();
    verify(&program).unwrap();
    let def = &program["c"];
    for (groups, rows_per_group) in [(1024, 2), (64, 256)] {
        let mut seed = 0x1234_5678_u32;
        let rows = (0..groups * rows_per_group)
            .map(|row| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let value = if workload == "wide" {
                    if row / groups % 2 == 0 {
                        -f64::MAX
                    } else {
                        f64::MAX
                    }
                } else {
                    f64::from(seed) / 1024.0 - 2_000_000.0
                };
                json!([row % groups, value])
            })
            .collect::<Vec<_>>();
        let original = decode_table(def, &rows).unwrap();
        let mut original_result = original.clone();
        if let Err(error) = summarize(def, &mut original_result) {
            println!(
                "{}",
                json!({"lane":lane,"workload":workload,"groups":groups,"rows_per_group":rows_per_group,
                "status":"rejected","code":error.code,"message":error.message})
            );
            continue;
        }
        let mut samples_ns = Vec::new();
        let mut checksum = 0u64;
        for sample in 0..35 {
            let mut table = original.clone();
            let start = Instant::now();
            summarize(black_box(def), black_box(&mut table)).unwrap();
            let elapsed = start.elapsed().as_nanos();
            let digest = table.rows.iter().flatten().fold(0u64, |acc, value| {
                acc.rotate_left(9) ^ value.as_f64().unwrap().to_bits()
            });
            assert_eq!(table.rows.len(), groups);
            if sample == 0 {
                checksum = digest;
            }
            assert_eq!(digest, checksum);
            if sample >= 10 {
                samples_ns.push(elapsed);
            }
        }
        println!(
            "{}",
            json!({"lane":lane,"workload":workload,"groups":groups,"rows_per_group":rows_per_group,
                "status":"ok","seed":"12345678","warmup":10,"samples_ns":samples_ns,
                "checksum":format!("{checksum:016x}")})
        );
    }
    ExitCode::SUCCESS
}
