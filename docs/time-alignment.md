# Two gauges, one clock

Open [the two tide gauges](https://cahaber.github.io/viz-lang/viz-lang-Gauges.html) with WebGPU. Both instruments report synthetic water levels in metres from the same local origin at 06:30. The jetty has 91 scheduled slots, one per minute. The lagoon has 47 slots on an irregular schedule. Their outages overlap.

**How much of the selected 40 minutes did both gauges cover?** North Jetty stops after 06:59 and resumes at 07:15. The lagoon stops after 07:09 and resumes at 07:22. Between 06:50 and 07:30 the instruments cover two stretches together. The first lasts 9 minutes and the second lasts 8. The answer is **17 minutes**. Across the complete 90 minutes it is 67.

Drag either plot’s interval handles or focus a handle and use the arrow keys to move it one minute at a time. Home and End move to the reachable limits. Both charts and the time fields share the checked range. Typed times stay pending until you press **Apply** or Enter, so the displayed comparison does not change midway through an edit. Use **Both offline** for an interval with zero coverage. Use the full 90 minutes and change either plot limit. The measured durations stay fixed. Choose a continuous stretch to examine its boundaries. Select a minute with the slider or pick a retained reading on either plot. Each readout distinguishes an observed value, an observation omitted for display, a missing scheduled reading and a minute with no scheduled sample. Press Escape in the plot to clear a pin. Use **Link to this comparison** to keep the window, budgets and selection together.

## Reproduce a measurement

Save the [.viz program](../viz/examples/gauges.viz) and [request](../viz/examples/gauges.json) together. The live example also offers the current program, request and report under **Inspect or replay this measurement**. Both charts declare [`interact brush "Interval" step 1.0;`](interactions.md#brush-a-region) against the editable [region](interactions.md#mark-a-threshold-or-interval). The page uses compiler field IDs and hashes to check both updated bounds before applying them. The measurement evaluates the same interval against the original records.

```sh
viz check gauges.viz
viz align-time gauges.viz gauges.json
```

A native [session](session.md) accepts `{"op":"align_time","program":"HANDLE","request":…}` after checking the source. In the browser, use `runtime.alignTime(source, request)`. These calls compute on the CPU and require no device. The live plots require WebGPU. If a device fails, the page stops and replaces both plots with warnings.

A small request using the same program illustrates a window that contains no samples on the second schedule.

```json
{
  "left": {
    "chart": "jetty",
    "clock": "synthetic-local-0630-v1",
    "budget": 4,
    "rows": [[0, 2.0], [1, null], [2, 2.1], [4, 2.2]]
  },
  "right": {
    "chart": "lagoon",
    "clock": "synthetic-local-0630-v1",
    "budget": 4,
    "rows": [[0.5, 2.0], [1.5, 2.1], [3, 2.3], [4, null]]
  },
  "interval": [2.25, 2.75]
}
```

The answer has `shared_runs: [[2.25, 2.75]]` and `shared_observed_duration: 0.5`. In fact neither schedule records a sample in that half minute. The clipped edges have zero-based source ordinals `[2, 3]` on the left and `[1, 2]` on the right. The report keeps those pairs in `supporting_edges` and leaves both lists of display samples empty.

## Meaning and limits

- Use one checked line or scatter series per side. Each declares a [timeline](interactions.md#play-observations-on-a-checked-clock) on a strictly increasing f64 time column. Both declarations must have the same time column name and identical time unit tokens. Accepted tokens are `ns`, `us`, `µs`, `μs`, `ms`, `s`, `min`, `h` and `d`. No conversion is implicit. Each side retains its own vertical unit. Coverage compares time only.
- Give both schedules the same explicit `clock` including the origin. Equality of that label is a caller assertion. The tool cannot verify synchronization. The animation period in milliseconds describes wall-clock playback.
- A consecutive pair of observed readings supports its intervening duration. A null at a scheduled time breaks support on both sides. The algorithm never imputes a value or bridges a gap. Omitted rows represent unscheduled times. Include explicit nulls when a reading was expected.
- An optional closed interval must fit both schedules. Omitting it selects their common extent. Two disjoint schedules then have a null interval and zero elapsed time. A point interval can include an observation but has zero duration.
- `shared_runs` lists maximal positive-length intervals where both sides have support. The [implementation](../viz/src/time_alignment.rs) intersects two ordered streams of edges and joins them only at exact contact. It reports durations in the declared unit using compensated f64 summation and bounds the total by elapsed time and each instrument's coverage.
- Set each `budget` from 1 through 50,000 slots. The min/max sampler preserves run endpoints and separators. A budget too small to represent the runs is rejected. The report samples only the chosen interval. The page makes another request over the complete range to keep both axes fixed. All durations and counts refer to the original schedules.
- The file request is bounded at 4 MiB. Session requests must also fit the 4 MiB line limit including the envelope. `E_TIME_ALIGNMENT` identifies incompatible schedules. Source, chart binding and sampling errors retain their own diagnostics.

## Source and checks

The minute readings use the same synthetic formula as [the full day](https://cahaber.github.io/viz-lang/viz-lang-Studio.html#tide_watch), rounded to f32. The jetty is missing at minute offsets 30 through 44. The lagoon takes a seven-minute delayed version of the signal, scales variation around 1.6 m by 0.86, adds `0.04 × sin(minute / 4)` m and rounds to f32. Its scheduled values are missing from offset 40 up to but excluding 52. The [test](../viz/tests/gauges.mjs) verifies the values against the formula and the three-minute excerpt. The clock and datum are fictional.

```sh
cargo test --locked -p viz-runtime --test time_alignment
cargo test --locked --test time_alignment_cli --test gallery_query
VIZ_BIN=target/debug/viz node viz/tests/run.mjs gauges webgpu-required
viz gallery docs/gallery.json gauges --assets
```

The gallery command checks the declared data, programs and CPU alignment. Browser tests separately check a per-minute coverage oracle, keyboard, touch, narrowed budgets, downloads, link replay and device loss.
