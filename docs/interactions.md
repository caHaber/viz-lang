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

`selectMark(index, series = 0)` returns false for unavailable marks. Repeating a selection emits no second event. The selected value is a copy. `onSelect(null)` announces clearing. Selection survives a resize when the mark and values are unchanged. Replacing the model clears the old pin. Hosts should resolve a **verified key** in each chart before carrying a selection across views. Here both charts have strictly ordered elapsed seconds in the same flight. The log matches that field exactly. A link from a continuously scrubbed instrument chooses the nearest observation, with ties going to the earlier time.

New input interrupts a transition at its current displayed position. The monotonic frame clock advances toward the new endpoint. `view.selectionAnimating` reports work in progress. Reduced motion settles immediately, including changes to the OS preference while a pin is moving. Playback starts only on request. It pauses on manual selection or when the page is hidden.

## Reproduce the checks

```sh
cargo test --locked -p viz-lang-compiler --test interaction
cargo test --locked -p viz-runtime --test interaction
VIZ_BIN=target/debug/viz node viz/tests/run.mjs interaction-view interaction-browser motion
node bench/interaction.mjs --wasm=target/viz/viz.wasm --samples=13 --layout-samples=5
```

Build the CLI and browser from the same sources. The [measurements](local-performance.md#moving-a-selection) separate input latency, frame callbacks and retained layout. The browser tests cover mouse, touch, keyboard, resize, preference changes, interrupted motion, disposal, exact native/Wasm geometry, private proposals, playback, cross-page time and offline export.
