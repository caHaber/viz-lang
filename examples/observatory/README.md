# Observatory

This small Cargo consumer shows both Rust chart interfaces: `iris_row` is a
typed function for one Iris observation, while `iris_summary` binds sample
rows and runs the grouped summary through `viz-runtime`. Build it for a native host
or `wasm32-unknown-unknown` with `cargo build -p observatory`.
