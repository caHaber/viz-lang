# Interactive frames on a busy adapter

A WebGPU chart can receive more camera and brush events than the device can draw. `createView` schedules at most one event redraw per animation frame. For a resident scene it keeps at most two such submissions awaiting completion. When both are outstanding, the next free slot draws the latest camera, selection and source focus. The pending state belongs to the current chart. Replacing it drops that chart’s scheduled work.

Call `view.requestRedraw()` to schedule an interaction, including changes to the [source ordinal](source-index.md). `view.framePacing` returns a copy of the scheduler counters. It includes requested, coalesced and deferred events, scheduled submissions and completions, outstanding and peak queue waits, a waiting flag and explicit flushes. Only the event path has the two-submission bound. Direct updates, explicit redraws and programmatic filters can submit immediately. `view.ready()` flushes any pending input before waiting for completion. Selection, distribution and marker inspections also flush before reading. A superseding selection can invalidate a pending inspection. An ordinary queue completion transfers no data.

## Exercise the interaction

Build a browser bundle and run these commands on a WebGPU browser. [Linux setup](../HANDOFF.md#browser-and-device-checks-on-linux) describes the explicit software opt-in.

```sh
node viz/build.mjs
node viz/tests/frame-pacing.mjs
node bench/pacing.mjs --rows=65536 --frames=12 --samples=7
node bench/pacing.mjs --baseline=target/previous/view.js --rows=65536 --frames=12 --samples=7
```

The regression holds delivery of completion callbacks on a real device, exercises input coalescing, verifies the final camera and inspects a pending selection. It checks release and replacement when a new scene arrives.

The optional baseline is a compatible previous `view.js`. Both lanes share one browser device, the candidate engine and Wasm, a deterministic Float32 table and a 640 × 400 pixel view. The driver alternates lane order, discards one warm-up per lane and sends two rotations and one keyboard brush input per animation frame. It starts timing after preparation and checks identical final camera, filter and selection counts. No automatic buffer map is allowed. The inspection runs after timing. The JSON includes bundle digests and raw samples. Queue completion does not establish when the display scanned out the pixels.

## One local comparison

Raspberry Pi 5, Chromium 160 under Xvfb, SwiftShader software WebGPU, 65,536 rows, 12 input frames, seven measured bursts per lane. Only the event scheduler changed between lanes. Temperatures at the boundaries were 77.1 and 83.15 °C with the soft temperature limit active at the end. These are local observations on a busy software renderer.

| Measure | Prior p50 / p95 | Paced p50 / p95 |
| --- | ---: | ---: |
| Input burst through next animation frame | 766 / 840 ms | 509 / 580 ms |
| Burst through queue completion | 985 / 1,064 ms | 680 / 732 ms |
| Last input through observed final draw | 81 / 95 ms | 147 / 166 ms |
| Last input through queue completion | 309 / 341 ms | 243 / 272 ms |
| Draw submissions | 12 / 12 | 9 / 9 |
| Histogram dispatches | 12 / 12 | 6 / 6 |
| Buffer writes, logical bytes | 340 / 340 | 220 / 220 |

The final draw waited longer for a free slot. The queue finished sooner with fewer intermediate draws. The workload is paced by animation frames, so the elapsed input interval differs too. This test does not hold wall-clock input frequency constant. Seven samples give only a coarse tail estimate.
