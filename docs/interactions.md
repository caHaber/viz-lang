# Selection, annotation and motion

[Play the coastal flight log](https://cahaber.github.io/viz-lang/viz-lang-Motion.html?t=0.2727272727272727) to inspect two charts on the same observation clock. The highest sample is at 126 seconds. The highest airspeed comes one observation later. These are **synthetic** CC0 data measured above a fictional local origin. Neither curve is telemetry from an actual aircraft.

[![Two linked line charts with fixed and moving labels](preview/motion.webp)](https://cahaber.github.io/viz-lang/viz-lang-Motion.html)

## Declare behavior

```viz
pub chart coastal_height(elapsed: f64, height: f64) {
    missing reject;
    title "Height above origin";
    axes "Elapsed time", "Height";
    units "s", "m";
    interact select;
    animate timeline by elapsed every 1000 ms;
    callout "Highest" at mark(0, 9);
    callout "Lowest" at mark(0, 26);
    callout "Height" at selection;
    animate selection 420 ms smoothstep;
    line(elapsed, height) as "Height";
}
```

- `interact select` enables one pinned mark per chart. Moving the pointer or moving with the arrow keys previews another mark without changing the pin. Tap, click, Enter or Space commits it. Escape clears it. Scrolling through a phone chart leaves its pin alone.
- `mark(series, index)` uses zero-based series and observation slots in the declared order. A fixed label works without selection. An out-of-range slot, a missing value under `missing gap` or a mark filtered out by `when` fails with `E_INTERACTION` when binding the actual data. A fixed slot is positional. The label “Highest” is a statement by the author. The flight demo checks the extrema again when it loads.
- `at selection` follows the selected observation. Each anchor accepts one label. A chart may have up to eight callouts, each containing 1–96 characters with visible text and no control characters. Native and Wasm layout return the original label, its fitted text, anchor, leader endpoint and box in CSS pixels. Labels have priority over nearby marks on crowded plots. The placement search favors available space but cannot guarantee separation for every input.
- `animate selection` moves only the selection indicator and its label. The duration is an integer from 1 through 10,000 ms. The [geometry library](../compiler/std/geometry.viz) defines `linear` and `smoothstep`. Each runtime compiles the corresponding scalar function once to Wasm. The listener receives the exact selected values immediately. The screen position between the two marks is never returned as a measurement.

The feature covers materialized scatter, line, area, bar and interval charts, with explicit `missing reject` or `missing gap`. Summary tables, dropping rows, facets, uncertainty, sampling, linked resident projections, GPU compute and device requirements cannot currently be combined with these declarations. The checker rejects these combinations. Existing resident brushes and inspection methods remain separate.

## Play observations on a checked clock

Open [The gauge went quiet](https://cahaber.github.io/viz-lang/viz-lang-Studio.html#tide_window). Step from minute 27 through minute 45. The missing readings still take time. At minute 45 the level returns. In **Edit**, change the reference height, then reverse the region bounds to see the compiler reject the proposal.

```viz
// Synthetic readings from the one-second gauge, sampled every three minutes.
// The five missing observations occupy their original playback slots.
pub chart tide_window(minute: f64, level: f64) {
    missing gap;
    title "The gauge went quiet";
    axes "Minutes from 06:30", "Water level";
    units "min", "m";
    interact select;
    rule "Reference" at y(2.0);
    region "Gauge offline" at x(30.0, 45.0);
    callout "Level" at selection;
    animate timeline by minute every 550 ms;
    animate selection 180 ms smoothstep;
    line(minute, level) as "Gauge";
}
```

The [example data](gallery-data/tide_window.json) take every third minute from the [synthetic day](sampling.md#measure-a-recording-gap) at the tide gauge. Times are minutes since 06:30. The line breaks at the five absent readings. The shaded region explains the outage. It has no effect on the data or the gap schedule.

A timeline needs selection and a single materialized line or scatter series. Its declared f64 column supplies the x coordinate directly. Its original values must be finite and strictly increasing, even on rows with a missing y value. The clock may be irregular. A frame advances one original slot every 16–60,000 ms, independently of how much measurement time passed between readings. A timeline and a keyed update animation cannot share the same chart.

The [checked frame function](../compiler/std/geometry.viz) maps whole elapsed milliseconds to the current index, clamped at the last frame. The browser floors fractional milliseconds before the Wasm call. A late tick skips to the due frame. Pressing a step button or moving the slider stops the clock. A missing slot clears the pin in that view. Reduced motion settles the selection immediately. Playback begins only on request. A hidden document pauses it. A device failure leaves error text in the plot.

The CLI reports the period, frame count, gap count and measured duration in `viz plot` under `timeline`. The measured duration uses x units. For example, 31 observations span 90 minutes here but playing from first to last takes 30 × 550 ms. The model preserves `frame_times` for every slot. The [browser controller](../viz/web/playback.js) shares a clock only between distinct views with matching column, x-axis label, period and original times. It validates models before announcing a frame and stops on incompatible edits. The flight log uses this path with different y units.

## Mark a threshold or interval

`rule "Target" at y(2.0);` marks one coordinate. `region "Window" at x(30.0, 45.0);` shades a span. Both use finite literals in the units of the named axis. Bounds must strictly increase. Use at most four guides per materialized line or scatter chart. Each label needs 1–96 non-control characters with visible text. Labels and positions must be distinct. Selection is optional.

Rules and regions do not expand the domain. The scene includes the original coordinates, a clipping flag and visible CSS-pixel bounds where applicable. An offscreen region that only touches an edge is `outside`. A positive intersection too thin to survive projection is `below_resolution`. A guide crossing the viewport can be `clipped`. The browser includes the guide descriptions in the chart’s accessible text. The fitted labels avoid axis text and callouts as space allows. The WebGPU scene carries the lines and fills. The image export includes the annotations.

Find the exact fields with `viz fields viz/examples/tide_window.viz tide_window`. Each indexed guide field binds its hash to the current guide. Reordering two guides invalidates a stale coordinate proposal. A successful edit changes the presentation dependency group. It leaves the original observations and layout domain intact.

### Brush a region

`interact brush "Window" step 5.0;` lets a person move the ends of one x-axis region. The brush names exactly one region by its label and declares a finite positive step in x units. The step must span at least one f64 gap inward from each end of the region. Like other guides, a brush needs a materialized reference line or scatter with `missing reject` or `missing gap`.

Dragging an end snaps it to the nearest admissible tick, and an exact tie keeps the lower coordinate. Arrow and page keys move an end by whole steps and pass a position held by a sibling region. A proposal keeps original data coordinates, even when the region is clipped, and cannot repeat a sibling region's bounds. Source changes only when an edit is applied.

`viz fields viz/examples/gauges.viz jetty` lists `interaction/brush/label`, which offers the chart's x regions, and `interaction/brush/step`. Each field binds its hash to the current brush and region. Renaming the brushed region through its guide label moves the brush with it.

In Studio's **Edit** tab, a guide coordinate or brush step gets an accent border and a short reason under the field when it is empty, outside the field's range, infinite or a nonzero entry that rounds to 0. A status line names each such field, and **Export patch** stays disabled until all of them are valid. **Preview changes** still reports the compiler's diagnostic for the proposal.

```sh
cargo test --locked -p viz-lang-compiler --test guide_brush
cargo test --locked -p viz-runtime --test brush
VIZ_BIN=target/debug/viz node viz/tests/run.mjs guide-brush guide-editor
```

## Follow a station through a data update

[Buoy Watch](https://cahaber.github.io/viz-lang/viz-lang-Buoys.html) has four synthetic snapshots of six fictional stations. Begin with North Jetty pinned. At 09:00 UTC the station moves from row 2 to row 5 while both readings hold steady. At 12:00 the readings change. Harbor Outer has a gap. At 15:00 North Jetty is absent and the pin clears. Harbor Outer reappears at its reported position.

[![Buoy Watch with North Jetty pinned beside the observation table](preview/buoys.webp)](https://cahaber.github.io/viz-lang/viz-lang-Buoys.html)

```viz
pub chart buoy_watch(station: String, temperature: f64, oxygen: f64) {
    title "Surface water observations";
    axes "Temperature", "Dissolved oxygen";
    units "°C", "mg/L";
    missing gap;
    interact select by station;
    callout "Pinned station" at selection;
    animate selection 700 ms smoothstep;
    animate update 700 ms smoothstep;
    scatter(temperature, oxygen) as "Coastal stations";
}
```

`interact select by station` names an input column of type `String` or `i64`. Every input slot needs a unique, non-null key, including gaps and filtered marks. The binder rejects duplicates and reports both row numbers. Strings retain their spelling. The returned model stores integers as canonical decimal strings to keep adjacent 64-bit keys distinct in JavaScript. Supply exact integers to the compiler. Rounding an input through a JavaScript number first loses that information.

`animate update` accepts 1 through 10,000 ms and a checked `linear` or `smoothstep` easing. It currently requires a single materialized scatter series, a key and selection-based callouts if any. The browser joins old and new visible marks by key. It interpolates screen coordinates between layouts. Values, domains and labels refer to the new snapshot immediately. Keep domains fixed for a direct visual comparison. New and returning marks appear at their new positions. Gaps and absent marks have no drawable dot. Intermediate coordinates never become input rows.

```js
const models = snapshots.map(({rows}) => runtime.bind(source, "buoy_watch", rows))
view.update(models[0])
view.selectKey({column: "station", kind: "string", value: "N-04"})
view.update(models[1])
const pinned = view.selectedMark
```

The [host](../viz/web/buoys.js) adds shared domains and a motion control. A keyed pin stays with the same checked definition, series, column, type and exact key. It also stays when the host keeps the view, `view.update(model, true)`, after a source edit such as a moved guide or brush that leaves every observation and key unchanged. A changed index or value produces one selection event. An absent key or gap clears it. During an update, the callout and pointer follow the visible dot. Interrupting the animation starts the next motion at its current position. The view settles on resize, reduced motion or PNG export. Read `view.updateAnimating` and `view.updateProgress` for the current state. Call `view.finishUpdate()` to settle explicitly. `await view.ready()` covers the current submissions only.

The [WebGPU pipeline](../viz/web/engine.js) adds one XY origin per visible mark, eight bytes each. Each changed progress value then writes one four-byte word. The view reuses its geometry buffers and cached axis labels. It limits outstanding intermediate submissions using queue completion. There is no automatic buffer mapping. Browser charts require WebGPU. With the device unavailable or lost, the plot shows a warning. The [downloadable source and observations](https://cahaber.github.io/viz-lang/examples.html?example=buoys) remain available.

```sh
viz gallery docs/gallery.json buoys --source buoy_watch
viz graph viz/examples/buoys.viz buoy_watch
viz plot viz/examples/buoys.viz buoy_watch docs/gallery-data/buoy-watch-1200.json
```

## Inspect and change

Open [height in Studio](https://cahaber.github.io/viz-lang/viz-lang-Studio.html#coastal_height). Choose **Edit** and **Interaction**. Replace `smoothstep` with `linear`, rename a label or remove all the clauses together. A preview leaving a selection callout without `interact select` fails. A private change disconnects links to the public flight until the original input and source are restored.

```sh
viz gallery docs/gallery.json --depends geometry::ease_smoothstep
viz gallery docs/gallery.json motion --source coastal_height
src=viz/examples/flight-notes.viz
data=docs/gallery-data/coastal_height.json
viz fields "$src" coastal_height
viz graph "$src" coastal_height
viz plot "$src" coastal_height "$data"
viz web "$src" coastal_height "$data" target/flight.html
```

The compiler supplies `interaction/declaration` as one guarded field. Send the field ID, its current hash and a new clause string in one proposal. Stale hashes fail. The [visual graph](graph-dependencies.md) records the selection's source geometries, callout anchors and the qualified identity of the easing kernel. A timing or label change on an interactive chart changes the presentation key. It preserves table and layout keys. These keys identify dependencies and do not imply a cache hit.

The ordinary `viz plot` summary exposes the declarations in `interaction` and the fixed placements in `geometry.callouts` at the reported viewport. The native CLI computes geometry. The browser supplies the event loop, painting and animation. The standalone HTML file works offline, including both easing functions. Saving a PNG during a transition resolves the pin to the chosen endpoint and removes transient inspection.

## Connect two views

Use the [flight log host](../viz/web/motion.js) and its [two chart declarations](../viz/examples/flight-notes.viz) as a complete example. In a browser host with a checked model and a runtime, the view API also works directly.

```js
const view = await createView(container, runtime, {
  renderer: "webgpu",
  onSelect(mark) {
    if (mark) console.log(mark.series, mark.index, mark.value)
  },
})
view.update(chart)
view.selectMark(9, 0)
const observation = view.selectedMark
view.clearSelection()
view.destroy()
```

`selectMark(index, series = 0)` returns false for unavailable marks. Repeating a selection emits no second event. The selected value is a copy. `onSelect(null)` announces clearing. Selection survives a resize when the mark and values are unchanged. Replacing an unkeyed model clears the old pin, unless the host keeps the view with `view.update(model, true)` and every slot, gap, category, series name and key is unchanged, as after a guide or brush edit. Hosts should resolve a **verified key** in each chart before carrying a selection across views. Here both charts have strictly ordered elapsed seconds in the same flight. The log matches that field exactly. A link from a continuously scrubbed instrument chooses the nearest observation, with ties going to the earlier time.

New input interrupts a transition at its current displayed position. The monotonic frame clock advances toward the new endpoint. `view.selectionAnimating` reports work in progress. Reduced motion settles immediately, including changes to the OS preference while a pin is moving. Playback starts only on request. It pauses on manual selection or when the page is hidden.

## Reproduce the checks

```sh
cargo test --locked -p viz-lang-compiler --test interaction --test guides --test timeline -- --include-ignored
cargo test --locked -p viz-runtime --test interaction --test guides
VIZ_BIN=target/debug/viz node viz/tests/run.mjs interaction-view interaction-browser dot-motion dot-engine playback motion timeline-export studio-timeline guide-labels guide-browser guide-editor buoys
node bench/playback.mjs --samples 34 --out target/bench/playback.json
node bench/interaction.mjs --wasm=target/viz/viz.wasm --samples=13 --layout-samples=5
node bench/motion.mjs --wasm target/viz/viz.wasm --rows 256 --samples 9 --out target/motion.json
```

Build the CLI and browser from the same sources. The [scatter benchmark](local-performance.md#moving-a-keyed-scatter-plot) accounts for matching, uploads and queue completion. The [selection measurements](local-performance.md#moving-a-selection) separate input latency, frame callbacks and retained layout. The browser tests cover mouse, touch, keyboard, resize, preference changes, interrupted motion, disposal, exact native/Wasm geometry, private proposals, playback, cross-page time and offline export.
