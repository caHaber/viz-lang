use serde_json::Value;
use viz_lang_compiler::{CompiledExtrema, CompiledSummary, Def, Table, VizResult, decode_table};

mod compiled {
    include!(concat!(env!("OUT_DIR"), "/reference_summary.rs"));
}

/// Decode typed reference rows and compute any declared groups and reducers.
pub fn prepare_table(def: &Def, rows: &[Value]) -> VizResult<Table> {
    let mut table = decode_table(def, rows)?;
    summarize_table(def, &mut table)?;
    Ok(table)
}

/// Summarize a table that has already been decoded from typed inputs.
pub fn summarize_table(def: &Def, table: &mut Table) -> VizResult<()> {
    table.summarize_with_reducers(
        def,
        &CompiledSummary {
            type7: (compiled::TYPE7_ID, compiled::type7_interpolate),
            sample_sd: (compiled::SAMPLE_SD_ID, compiled::sample_sd_from_norm),
            sample_se: (compiled::SAMPLE_SE_ID, compiled::sample_se_from_norm),
        },
        Some(&CompiledExtrema {
            minimum: (compiled::MINIMUM_ID, compiled::minimum_pair),
            maximum: (compiled::MAXIMUM_ID, compiled::maximum_pair),
        }),
    )
}
