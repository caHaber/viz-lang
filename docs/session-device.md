# Native WebGPU sessions

Use `viz session` to keep dense inputs and outputs on a WebGPU device across checked kernel edits. The device opens on request and uses the native wgpu adapter policy. Check the adapter in the open reply before comparing runs. A software WebGPU adapter runs the same command path through its driver, with different performance characteristics from a hardware adapter. Device and submission errors return diagnostics. The session has no alternate evaluator or renderer.

## Check, upload, and dispatch

Send one JSON request per line. The line limit is 4 MiB. Successful replies carry `ok`. Refused requests carry `error` with a diagnostic code. Keep the returned program, device and buffer handles within the same live session.

```json
{"op":"check","source":"chart c(x:f64,y:f64){compute gpu;missing reject;scatter(x,y);}"}
{"op":"device","request":{"action":"open"}}
```

Use the `program` from the check reply and the `device` from the open reply. Replace the uppercase placeholders and use the returned numeric buffer and revision values in subsequent requests.

```json
{"op":"device","request":{"action":"upload","device":"DEVICE","program":"PROGRAM","name":"c","rows":[[0.0,1.0],[2.0,3.0]]}}
{"op":"device","request":{"action":"dispatch","device":"DEVICE","buffer":1,"program":"PROGRAM","name":"c"}}
{"op":"device","request":{"action":"wait","device":"DEVICE"}}
{"op":"device","request":{"action":"inspect","device":"DEVICE","buffer":1,"revision":1,"start":0,"count":2}}
{"op":"device","request":{"action":"release","device":"DEVICE","buffer":1}}
{"op":"device","request":{"action":"close","device":"DEVICE"}}
```

The session accepts checked dense map kernels and plain GPU projections with `missing reject`. The input ABI describes the ordered columns and precision. Reductions, linked views, sampled or grouped charts, and chart performance contracts require their own execution paths. Inputs are validated and packed to the declared GPU precision. Integer kernel obligations require a matching native proof receipt from the accepted program. The session derives that receipt itself and checks declared integer argument ranges on upload. The receipt covers the checked obligation and model. Shader execution, driver behavior and floating-point results require separate conformance evidence.

To preview an edit such as `scatter(x,y+1.0)`, check the edited source and dispatch its new program handle with the same device and buffer. The parameter names, types, ranges and order must match, along with stage, precision and marks per row. A compatible edit reuses the input and an existing output buffer. A different schema requires a new upload. Each successful dispatch returns a new output revision, and inspection requires the latest revision for that buffer. A submitted result can still be inspected after its program handle is evicted while its device, buffer and revision remain current.

## Read receipts and manage resources

- `open` reports the adapter name, backend, driver, device type and software classification.
- `upload` reports the actual input bytes initialized through `mapped_at_creation`. It creates input storage and reserves space in the quota for an output. It issues zero queue submissions.
- `dispatch` issues one compute submission and reports workgroups and reuse. It uploads zero input bytes, reads back zero bytes and returns without waiting for completion.
- `wait` explicitly waits for the native device queue and advances `queue.completed_through`. The revision and submission in a dispatch reply describe submitted work.
- `inspect` copies 1–1,024 records starting at a zero-based output record index. Each record contains four raw `u32` words, interpreted using the ABI precision and its validity or status lane. Check that lane before treating a record as an observation. Inspection uses a staging buffer, one submission, one map and a queue wait. The staging payload is 16 bytes per inspected record.
- `release` drops one input and its associated output, and `close` drops all handles for the device. Both retire logical storage immediately. The driver may hold submitted resources until the queue finishes. Close the current device before opening another.

The device admits up to eight input handles and 16 MiB of reserved logical input and output storage. `storage.input_bytes` and `storage.output_bytes` report live buffer payloads. `storage.reserved_bytes` includes budget for unallocated outputs. Pipeline cache memory, allocation overhead, driver memory and staging are outside those live buffer totals. Inspect receipts report staging separately. Queue counters cover successful session submissions and completion recorded by explicit waits or inspections.

## Measure a paired edit and replay

Use Linux and Python 3.11 or newer with an already built native `viz` executable. Run on a quiet host and keep the adapter policy and driver fixed across comparisons.

```sh
mkdir -p target/bench
python3 bench/session_device.py --viz target/release/viz --rows 8192 --samples 31 \
  --out target/bench/session-device.json
```

The benchmark rechecks a compatible coefficient edit, dispatches it and waits. It then alternates the order of two replays using the same edited kernel and data. The fresh-buffer replay uploads new input and allocates output on the same device. The retained replay reuses both allocations. The edit primes the shader before both measured replays. Each replay checks an explicit bounded sample against an independent binary32 calculation. The benchmark also exercises a rejected schema change, stale inspection revision and closed device handle.

The report records raw request times and p50/p95 for checks, dispatch, queue completion and inspection. Fresh upload and initial device setup have separate entries. The dispatch and wait values are separate client round trips, with their sum reported for completed work. Host transport, validation and scheduling contribute to these times. Queue completion can occur before the wait request reaches the process. The measurements do not establish shader-only time, display readiness or physical GPU memory. The report includes the binary digest, workload digests and adapter classification without local paths or process-local handles.
