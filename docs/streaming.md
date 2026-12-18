# Browser Arrow streaming

`runtime.prepareArrowStream(source, name, response, {rows, signal})` prepares a linked WebGPU chart from an uncompressed Arrow IPC stream. Supply the exact row count from the dataset manifest. Use the resulting chart with the existing WebGPU view.

```js
const response = await fetch("/data/observations.arrows", {signal})
const chart = await runtime.prepareArrowStream(
  source, "observations", response, {rows: manifest.rows, signal},
)
view.update(chart)
await view.ready()
```

The chart must be a linked f32 GPU projection using `missing reject`. The compiler checks the chart and declared shape before reading the stream. The decoder validates the Arrow schema, field types, string offsets, validity maps and the UTF-8 of each present string. The Arrow format leaves the bytes under a null string undefined, so they are not checked. A zero-row string column may have an empty offsets buffer, as Arrow C++ and Rust readers also accept. It rejects dictionaries and compressed record batches as soon as their metadata arrives. Its limits are 64 KiB of IPC metadata, 1 MiB of body data per message, and four active decoders per runtime. Record batches use the chart’s numeric packing path. f64 Arrow values can narrow to f32.

Fetch bodies use a bring-your-own-buffer reader with 64 KiB requests. A byte stream with a default reader can also supply chunks up to 64 KiB. JavaScript hands each chunk to Wasm once. Wasm stops at each record batch and yields typed storage words. The host writes those words into the next range of one reserved device buffer and waits for queue completion before processing another batch. The input allocation is sized from the declared row count and checked against the WebGPU device limits.

The final projection starts after the IPC end marker and row count validate. The host waits for projection and bounds to complete, then releases the packed input buffer. The draw and interaction frames use the retained device result. `chart.execution.stream` reports IPC bytes read and consumed, the largest observed chunk and packed batch, and separate first and subsequent upload payloads and queue-complete times. At the first upload, bytes read can exceed the decoder’s consumed bytes when one read spans several batches. The profile measures projection and bounds through queue completion separately. Coordinate readback and metadata readback are zero on the linked draw path. `view.selection()` explicitly reads 12 bytes of histogram counters.

Pass an `AbortSignal` to cancel a pending read and release the decoder and any partial GPU input. Cleanup proceeds even when the producer leaves its cancellation promise pending. Malformed input, unsupported encodings and count mismatches follow the same cleanup path. Use `view.destroy()` to release an attached chart or `chart.resident.destroy()` to release a chart held directly.

```sh
node viz/build.mjs
node viz/tests/stream.mjs
```

The browser test repeats the Arrow terrain record batch through a byte-stream producer, verifies histogram totals and brush bins against integer-grid reference data, and monitors browser buffer mapping through queue-complete redraws. It also exercises an early unsupported chart, repeated count overflow, cancellation during upload, and trailing bytes after the end marker. Use `--texture-target` on adapters that need a standalone render attachment in automated tests. Set `VIZ_ALLOW_SOFTWARE_GPU=1` to permit software WebGPU for this check.

In one Chromium SwiftShader run with a standalone render attachment, 96 batches supplied 230,496 rows and 1,863,344 IPC bytes. The first upload happened after 65,547 bytes arrived. The decoder had consumed 19,576 bytes through the first complete batch and uploaded 19,208 bytes. Later batches uploaded 1,824,760 bytes, with a largest input chunk of 65,536 bytes. Queue-complete timings were 1.0 ms for the first upload, 56.5 ms for later uploads in total, and 21.3 ms for initial projection and bounds. The initial draw, rotation and brushed draw completed in 3,258, 844 and 1,467 ms. No buffer was mapped before explicit inspection, and the selected count was 84,768. The timings describe one software WebGPU run.

## Streamed ridge gallery lab

Open `/stream` to explore the existing [synthetic folded ridge](../arrow/fixtures/README.md) fixture. The local east–north–up grid contains 2,401 deterministic samples across five uncompressed Arrow record batches. East and north are measured in kilometres. The checked chart converts the Arrow elevation field from centimetres to metres.

The elevation controls compact the retained projection over a closed interval. The browser uploads 32 bytes of range bounds for each applied update. Drag in the main plot to orbit. Drag in the right projection or histogram to brush, or focus the plot and press **O**, **P**, or **S** to switch keyboard modes. Arrow keys move the selection. Shift plus an arrow resizes it, and Escape clears both brushes. The application coalesces elevation edits while GPU work is pending.

**Inspect counts** makes the explicit 12-byte histogram and four-byte guard reads. A new range invalidates the previous counts. A new brush invalidates the brushed count. The source, upload and retained-buffer readouts describe this dataset and its live graph. First-plot readiness measures elapsed wall time after starting the successful backend, through queue-complete first rendering in the GPU path.

Stream Lab requires WebGPU. A browser without an adapter reports the error before loading the Arrow stream. The standalone HTML file embeds the Arrow fixture and serves it in bounded byte chunks. The file includes the chart source and links to download the viz-lang and Arrow samples.

```sh
node viz/build.mjs
node viz/serve.mjs
node viz/tests/stream-lab.mjs
```

Use `--texture-target` for a standalone render attachment in automated GPU tests. Use `--cpu-only` to exercise the no-WebGPU path and the embedded standalone data.
