# Reference line sampling

Add `sample minmax(budget);` to opt one reference line series into bounded envelope sampling. The budget counts output slots, including both visible points and gap separators. The budget range is 1 through 50,000. [Envelope](../viz/examples/envelope.viz) uses 2,048 slots for sample indices and signal readings in millivolts.

```viz
pub chart envelope(sample: f64, signal: f64) {
    missing gap;
    sample minmax(2048);
    axes "Sample", "Signal";
    units "sample", "mV";
    line(sample, signal) as "Signal" when (sample < 24500.0 || sample >= 26000.0) && (sample < 75000.0 || sample >= 76500.0);
}
```

Sampling occurs on the CPU reference path after complete typed ingestion and mark projection. It requires one line series, at least one `f64` input, and finite visible points with nondecreasing projected x. Grouped summaries, chart categories, linked views, GPU compute, and device-performance clauses are outside this policy. An opted-in chart can ingest up to 1,048,576 source rows. The ordinary evaluation budget still applies.

## What is retained

- The first and last projected slots are retained.
- Each uninterrupted visible segment retains its endpoints and its minimum and maximum y values. Each gap run retains a separator.
- The remaining visible slots are divided into consecutive buckets in source order. Each bucket contributes its minimum and maximum y. Ties use the earliest slot.
- Results retain source order. Input already within the budget keeps every slot. A budget below the mandatory slot count fails with `E_SAMPLE_BUDGET` and reports the minimum needed. The output may use fewer slots than requested.

Bucket widths are measured in observation slots. Irregularly spaced x coordinates remain unchanged. The sampler uses each chart's declared numeric values and units directly. Observations discarded by the missing-data policy precede sampling. Retained gap separators stay empty and never connect the adjacent visible segments.

## Sample a line and uncertainty band together

On the same one-line reference chart, add `uncertainty(lower, upper);`. The bounds use the vertical axis unit and must satisfy finite lower ≤ center ≤ upper before sampling. A numeric null used by a bound creates a gap under `missing gap`. A row removed by `missing drop` never enters sampling. Facets and grouped summaries remain outside the sampled policy.

Each visible run also retains the observation with the minimum lower bound and the observation with the maximum upper bound. A single row can satisfy multiple extrema. Once the mandatory slots are kept, each optional bucket receives up to four slots for center min/max, minimum lower and maximum upper. Buckets stay within visible runs. The sampler allocates them in proportion to the number of remaining candidates per run by taking the differences of cumulative rounded-down counts. A run may receive no optional bucket. Ties choose the earliest source slot, and retained signed-zero values keep their original bits.

The chart keeps the center and both bounds from each selected observation. The band cannot bridge a gap and keeps the original overall bounds. Narrow changes between retained observations still use the interpolation of the ordinary line and band layout.

## Inspect the receipt

The graph exposes a CPU `sampling` node with its budget and input bound, and Studio exposes a sampling-budget control. A value of zero in the control disables the policy. The reference execution receipt records `input_rows`, `projected_slots`, `retained_slots`, `gap_slots`, `budget`, and `source_rows`. Each entry in `source_rows` is the zero-based input row for its corresponding output slot, including gaps. A joint sample adds `preserves_uncertainty: true` and its `uncertainty` slots align with the retained line and source-index arrays. Displayed geometry and hits refer to the retained points and keep their original x and y values.

The envelope bounds geometry after reading and projecting the input. Measure ingestion and CPU projection separately from layout and rendering. Individual within-bucket oscillations and every local peak require inspecting the original observations.

## Typed buffers in Studio

Studio opens the generated Envelope and [Tide gauge bounds](../viz/examples/tide_watch.viz) inputs through a retained Wasm layout. The initial request supplies the checked source and a typed input handle. Wasm projects and samples the chart, lays it out, and returns the scene and compact chart descriptors. Tide’s retained lower and upper values cross once in a packed Float64 buffer. Resizes send a layout handle and a viewport, while geometry and hit records still come back for drawing and inspection. The inspector reports table ingestion, JSON and packed transfer costs separately.

Tide gauge bounds uses 86,400 synthetic one-second observations, hours on the horizontal axis and metres on the vertical axis. It deliberately includes recording gaps and three independent extremes in the centre, lower and upper data at zero-based rows 19,647, 38,243 and 62,571. The Studio regression verifies that a budget of 128 preserves those rows and both gaps. An invalid budget leaves the accepted display intact. Editing, discarding a preview and Undo preserve exact accepted samples.

Run `node viz/tests/table-layout-studio.mjs` against the built Studio to reproduce the transfer comparison. The legacy lane uses `prepareTable` followed by `retainLayout`; both lanes use the same Wasm, source, table and 640 × 440 viewport. The scene, hit records, sampled rows, units and bands match exactly. First-frame geometry and hit-copy bytes are equal in both lanes.

| Study | Typed input | Legacy → retained JSON requests | Legacy → retained JSON replies | Additional packed bounds |
| --- | ---: | ---: | ---: | ---: |
| Envelope | 800,000 B | 73,679 → 482 B | 82,402 → 14,465 B | 0 B |
| Tide gauge bounds | 1,382,400 B | 79,877 → 608 B | 81,704 → 7,450 B | 14,416 B |

These are measured ABI payload sizes. The typed input cost is the same in both lanes. Each tested resize request was 49 B.

## Reproduce the synthetic trace

```sh
CARGO_BUILD_JOBS=1 cargo test --locked -p viz-runtime --test sampling synthetic_reference_trace_timings -- --ignored --nocapture
```

The fixture has 100,000 observations with two deliberately filtered intervals, ten one-slot gaps, and positive and negative spikes. In the debug smoke run, all 100,000 slots were projected and 2,048 were retained, including 12 gap separators and both short spikes. The test reports ingestion, projection plus sampling, and layout separately. Collect repeated timings on the same machine before comparing performance.

## Measure a recording gap

Open [Tide gauge bounds](viz-lang-Studio.html#tide_watch) and **Measure an interval around the morning gap**. Endpoints are inclusive, zero-based positions in a synthetic day of 86,400 one-second slots. The first selection covers 06:59:59 through 07:15:01. There are three observed slots and 900 missing slots. Elapsed time is 902 seconds. Only one pair of adjacent samples is present, so observed duration is one second. A single reading has zero duration. A wholly missing interval has no extrema.

The receipt records `projected_gaps` as half-open intervals in the projected series **before sampling**. The sampler retains the boundary observations of every run and a separator per gap. The runtime reconstructs the full ranges from those indices in time proportional to retained slots. When rows have been dropped, projected slots can differ from original positions. Use `source_rows` to map each retained slot to the input.

The public tide study keeps the original positions. It measures levels and both band boundaries over every observed input in the interval. Endpoints distinguish observed and retained, observed and omitted, and missing. Only retained endpoints can be inspected as plotted marks. Change the budget from 1,024 to 256 and compare the summary. The number of plotted slots may be lower than the budget when extrema coincide.

A public link binds the exact Float32 fixture fingerprint, the projected gap ranges and the interval. Replaying it recomputes the summary. An edit confined to the sampling budget keeps the link. Stale fingerprints, changed schedules, private inputs and other drafts cannot carry it forward. The [model tests](../viz/tests/tide-interval.mjs) and [browser tests](../viz/tests/tide-interval-ui.mjs) cover history navigation, original extrema, large gaps and changes of budget.
