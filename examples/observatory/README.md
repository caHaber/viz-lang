# Observatory

This small Cargo consumer shows both Rust chart interfaces: `iris_row` is a
typed function for one Iris observation, while `iris_summary` binds sample
rows and runs the grouped summary through `viz-runtime`. Build it for a native host
or `wasm32-unknown-unknown` with `cargo build -p observatory`.

Generated chart bindings with summaries, facets, uncertainty bands or min/max
sampling accept a slice of `viz_runtime::Row` and return a
`viz_runtime::ChartResult`. A single batch preserves the table context needed
for grouping, bounds, missing values and sampling. Charts without these
clauses retain their typed per-row projection. The integration tests compile
and execute the same sampling, layered line and percentile sources used by
the browser examples.
