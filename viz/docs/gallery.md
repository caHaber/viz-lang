# Inspect a gallery example

Every preview opens the live example. Browser plots and scenes require WebGPU. If the device is unavailable, the viewer shows error text in the plot area. Gallery thumbnails are captured figures, and the inspector’s source, input and native command downloads remain available without WebGPU. The **Details** button next to a preview opens its provenance, the original checked definitions where available, typed parameters, editable field fingerprints and a native command. Use **Related examples** to move through connected studies without closing the panel. Standard library links open the named definition in the gallery’s compiler-backed library.

The inspector loads its module and generated catalogue on demand. Search and filtering work without either file. An inspector link uses `?example=ID`, and search filters remain in the address when it opens. Close the panel to return to the same filtered gallery.

Download the selected definition with **Download .viz**. Where the catalogue lists original inputs, their links preserve the published file and show its length and SHA-256 fingerprint. For dense studies, choose a row count and use **Generate Arrow IPC** to download the deterministic Float32 input columns for the checked chart. The exporter runs in a browser worker and uses Wasm to write an Arrow IPC stream with the generator recipe and checked definition identity. This step does not project the chart or dispatch a GPU workload. The finished control shows the row count, file size and a `viz plan` command for the downloaded inputs and source. Closing the panel or moving to a related study cancels in-progress generation. **Download example JSON** writes a `viz-lang:gallery-example@1` record with the checker fingerprint, example metadata, checked source and input references. The record describes the published study and does not carry live interaction state or verify a run.


## Step across a recording gap

Open [Two gauges, one clock](https://cahaber.github.io/viz-lang/viz-lang-Gauges.html) to align two independently sampled records. Explore the 17 shared minutes in a window of 40. A minute omitted from a plot still contributes to coverage. The two full-resolution logs, checked program and current request are downloadable for [native replay](../../docs/time-alignment.md).

Open [The gauge went quiet](https://cahaber.github.io/viz-lang/viz-lang-Studio.html#tide_window). The shaded interval covers a synthetic 15-minute recorder outage. Advance through five missing readings before the gauge comes back at minute 45. The horizontal line marks 2 m. Compare the observations with the [full day](https://cahaber.github.io/viz-lang/viz-lang-Studio.html#tide_watch) or [read the declarations](../../docs/interactions.md#play-observations-on-a-checked-clock).

## Follow a moving observation

Open the [coastal flight log](https://cahaber.github.io/viz-lang/viz-lang-Motion.html) and select **Highest point**. Compare the height and speed readings. Then choose **Fastest reading** and watch both pins move forward by 14 seconds. Each panel opens the same observation in Studio. [Selection and animation](../../docs/interactions.md) describes the checked source, linked time and offline export.

In [Buoy Watch](https://cahaber.github.io/viz-lang/viz-lang-Buoys.html), follow North Jetty from 06:00 to 15:00 UTC. Its input row changes, then its reading moves, then the station is absent. Pin Harbor Outer to see a gap. All four synthetic snapshots are available in the [gallery inspector](https://cahaber.github.io/viz-lang/examples.html?example=buoys). The [chart declaration](../../docs/interactions.md#follow-a-station-through-a-data-update) gives each station a typed key.

## Trace an observed range

Open [Petal range](https://cahaber.github.io/viz-lang/viz-lang-Studio.html?specimen=Iris-025#extrema) to see the shortest and longest observed petals in each species. Follow either end back to a flower and carry its [specimen key](iris.md) to the other Iris studies. The [checked reducers](../../docs/extrema.md) are also available from the compiler-backed library.

## Inspect a diagram

Choose **Diagrams** to see the [architecture and goals](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html) studies and the three standard charts. Follow the current compilation path, review a revision cycle, trace the retained ridge rows or select a dependency matrix cell to see the callers. [Trace a chart](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#trace) draws real compiler dependencies. The [CPU roadmap](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#targets) shows the planned comparison of Cranelift and LLVM. The [diagram guide](../../docs/diagrams.md) covers the checked data format and native commands.

## Find a study by its controls

Try the [gap](../../docs/examples.html?action=interval), [Arrow comparison](../../docs/examples.html?action=arrow-review) and [live chart replacement](../../docs/examples.html?action=swap) filters. Opening their cards starts a pinned tide interval, compares two synthetic buoy inputs or places the ridge histogram beside a density column. The index records the tide replay and the two downloadable Arrow fixtures with their digests and bounded change counts.

Use **What can I do?** to find examples with brushing, camera motion, timeline controls, slices, local input, [geographic matching](atlas-match.md), [fixture review](studio-edits.md) or [tracing one source row](stream-grid.md). Choose **Compare two density lines** for the three GPU examples with two independently movable charts. Choose **Patterns and form** for studies such as braided filaments, wave interference, and sunflower phyllotaxis. A card lists the featured controls beneath its preview. Combine an interaction with a topic or text search. The address carries the active filters as `action`, `topic`, and `q`, so you can share the results or return after opening an example. **Compare a histogram and a density line** uses `action=compare-histogram` to open the histogram and a projection line from the same resident source.

Press `/` to focus search, Enter in search to focus the first match, or Escape there to clear the filters. When filters are active, **Show results** jumps to the first match. Browser Back restores the previous filter choice or returns from an opened study. Following a collection section link clears the filters for that visit and keeps the previous filtered page in history.

Filtering uses the gallery’s existing card markup. The compiler and downloadable data load when you open a feature that needs them.

## Follow a study

**Related studies** opens the neighbouring examples in Studio and the specialist viewers. Within one application, opening a related study focuses its heading. Back restores the previous route and keeps the current session’s drafts. A different application opens in a separate tab. On hosted pages, the Gallery link preserves search, topic, and interaction filters from the originating gallery visit. The menu is embedded in each standalone document. Keep the other public HTML files beside it to follow cross-application links offline.

Use `?action=density-line` to compare a row or column of selected shares on a live WebGPU projection. The two sliders distinguish movement of the line from movement of a cursor along it. [Signal delay](signal.md) uses checked Wasm computation and WebGPU plots in a standalone study that follows pairs in synthetic traces with gaps.

Filter by `?action=fraction` to compare the [selected fraction](histogram-chart.md) on the streamed ridge, braided field and spiral. The [two ridge transects](../../docs/ridge-profile.md) connect Studio to the source grid by input ordinal.

For an exact sample, use the chart's own link. The [Iris selector](iris.md) carries a dataset-local specimen key. The [scene profiles](../../docs/study-profiles.md) carry a checked voxel or a guarded seed replay. Related studies show other built-in examples without transferring edited inputs.

The [native query guide](../../docs/gallery-query.md) connects these interaction labels, typed parameters and library dependencies to compact agent queries and a guarded private edit.

## Query the local gallery from native code

Build the gallery and the native `viz` from the same checkout, then query the generated JSON offline.

```sh
viz gallery target/viz/gallery.json
viz gallery target/viz/gallery.json studio-percentiles
viz gallery target/viz/gallery.json studio-percentiles --assets
viz gallery downloaded-example.json
```

The default index query lists compact example metadata and reports whether the checker fingerprint matches. Selecting an ID or passing one downloaded inspector record requires the matching checker. It rechecks each included .viz closure and compares its definition ID, typed parameters, field fingerprints and chart metadata, including mark, missing policy, declared units and dependency groups. An asset-only example reports that it has no embedded program to check.

A proof applies to its stated conditions in the checked program. An execution receipt records the workload that ran and the transfers it observed. The gallery catalogue checks identities and gives replay inputs. The browser still requires WebGPU to produce the live pixels.

The `--assets` flag checks the length and SHA-256 of the published files named in a selected example. Put the original `gallery-data` directory alongside the JSON. The check accepts flat local paths of the published form `./gallery-data/NAME.EXT` and refuses symbolic links. The reply distinguishes checked source, asset byte checks and display metadata. Commands, destinations and provenance descriptions remain text. The query performs no chart render, GPU dispatch or network access.

### Replay the volume surfaces

Choose **Extract a level surface** in the gallery's interaction filter to find **Plume isosurface** and **Shelf isotherm**. Each route opens its own checked level and camera. WebGPU renders the surface mesh. The checked slice panel can show a CPU-computed contour at the same level alongside it. **Related studies** connects both to their original volume cards, where you can download the separate contour requests.

Open the surface card's **Details** to download its native frame request. The shelf request also needs the public `strata.json` grid from the same card. The plume command uses the embedded checked field.

```sh
viz volume-plan plume plume-surface.json
viz volume-plan strata.json strata-surface.json
```

These commands validate each 480 × 340 frame, including its voxel, typed view, surface extraction plan and expected identity. The identity guards the native replay against a changed checker, grid or view.

### Open a checked closure as a project

Use `--mark` and `--unit` to find examples by exact gallery metadata. Both filters must match one embedded chart when used together. Units match explicit declaration tokens, including case. A unit mentioned in an axis label does not satisfy the filter. Listing remains a discovery query.

```sh
viz gallery target/viz/gallery.json --mark line --unit m/s
viz gallery target/viz/gallery.json studio-flow_speed --assets
viz gallery target/viz/gallery.json studio-flow_speed --source flow_speed \
  | viz --db target/gallery-flow.sqlite init -
viz --db target/gallery-flow.sqlite show flow_speed
```

Choose a fresh database path under `target/`. `--source NAME` writes the canonical .viz closure to stdout after checking every embedded program in the selected example. It works with an index and ID or a downloaded inspector record. Combine it with `--assets` if the original files must also pass the byte checks before anything is printed.

Use the verified field fingerprint from the gallery JSON in a typed proposal. The example below assumes the new project is still at revision 1.

```sh
viz gallery target/viz/gallery.json studio-flow_speed \
  | jq '{base:1,fields:{flow_speed:[.example.programs[]
      | select(.name=="flow_speed") | .fields[]
      | select(.id=="presentation/title")
      | {id,hash,value:"Particle speed draft"}]}}' \
  > target/gallery-flow-edit.json
viz --db target/gallery-flow.sqlite preview target/gallery-flow-edit.json
```

Preview checks the proposal without publishing it. If a field fingerprint or the guarded revision has changed, read the current project and refresh the proposal before applying it.

## Explore a density map

Filter the gallery by **Explore density**. Open **Braided field**, **Spiral arms** or **Streamed ridge** and use **Pick cell** with a touch, click or arrow keys. The gallery starts on an occupied cell. The highlight costs no readback. **Brush cell** links the same points to the orbit and histogram. **Inspect cell** requests the total and selected counts and the projection status, 12 bytes in all. The map requires WebGPU.

Each study’s **Details** lists the matching native stream command and a direct link that only stores the column and row. Dense studies offer their generated Arrow file at several sizes. Use the displayed row count when reproducing the command. The [browser guide](linked-density.md) explains the colour scale, boundary rules and retained storage.

Use **Follow a point** to find studies that carry a specimen, sample, record or time to another view. **Trace a row** opens the source-ordinal study. The source grid tracks a projected ordinal through the current compaction. Explicit inspection reports whether it has a retained slot.
