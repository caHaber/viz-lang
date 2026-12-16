# Dense numeric input

The Rust `viz_runtime::dense` module accepts a borrowed `&[u32]` containing a
row-major block with one word per declared column. The schema is complete and
must follow the definition's parameter order. No strings, booleans, nulls,
missing columns, or summaries are supported.

For `Precision::F32`, each word is an IEEE-754 `f32` bit pattern and each
definition column must be `f64`. These values are accepted as already rounded
to `f32`; they must be finite and either zero or in the normal `f32` range. For
`Precision::I32`, each word is a signed two's-complement `i32` and each
definition column must be `i64`.

`validate(def, kernel, words, precision, columns)` checks the full row shape,
ordered schema, data range, kernel stage and shape, and the 1,048,576
row-series pair GPU limit. It walks the input in place and allocates no
row-proportional storage. Call it before passing the same words to the GPU.

`reference(def, words, precision, columns)` performs the same schema and value
checks, then materializes a compiler `Table` for small reference execution. It
returns `E_LIMIT` above 50,000 row-series pairs, with a hint to use the GPU
dense path. `validate_layout` exposes schema, shape, and value validation when
no GPU kernel is available yet.
