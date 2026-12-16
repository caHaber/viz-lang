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

## Explicit Arrow export

In Studio, open **Data** on a generated example. **Save file** saves its JSON recipe. **Save Arrow** saves every original input row before filtering, projection, sampling or uncertainty layout. Wasm generates the file without a WebGPU device. The live chart requires WebGPU. Edited chart source removes the stock definition fingerprint from the export. Local Arrow inputs keep their original bytes.

```js
const table = runtime.table(["time", "signal"], new Float32Array([0, 1.25, 1, -0.5]))
try {
  const bytes = runtime.exportArrow(table, {
    fields: {time: {unit: "s"}, signal: {unit: "mV"}},
    metadata: {source: "Two synthetic observations"},
    batchRows: 65536,
  })
  const description = await runtime.inspectArrow(bytes)
  console.log(description.rows, description.columns)
} finally {
  table.destroy()
}
```

`viz_lang_arrow::DenseStream` accepts finite Float32 or signed Int32 words in row-major order. The writer validates the input, preserves signed zeros, transposes one column at a time and emits an uncompressed Arrow IPC V5 stream with an end marker. Its bounds include 1 to 256 distinct named columns, 1,048,576 rows, 64 KiB of message metadata, 1 MiB of batch body data, 4,096 batches and 128 MiB for the full stream. Field metadata must name an input column. This file boundary admits finite Float32 subnormals. Device admission still checks its own precision rules.

Native callers can write directly to an output sink. Browser export copies the finished stream out of Wasm, then releases the temporary output. The owning table remains usable. No GPU data is mapped. The [gallery inspector](gallery.md) generates a requested dense file in a cancellable worker, separate from the main gallery thread.

## Sampled layouts

The ordinary reference projection limit of 50,000 row-series pairs applies before drawing an unsampled chart. A declared [sampling policy](../../docs/sampling.md) admits larger tables through its own checked limit. The Tide and Envelope examples use retained typed layouts. The plot receives packed geometry, hits and sampled uncertainty bounds while the input remains in Wasm. Resizing or changing the palette leaves the input table intact.
