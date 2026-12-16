# Native gallery discovery

Use a local gallery index to find studies before opening a checked project. Build the index and the native executable from the same checkout to verify or export a selected example.

```sh
viz gallery target/viz/gallery.json --depends flow::gyre_u --param speed:f64
viz gallery target/viz/gallery.json --depends geometry::ease_smoothstep
viz gallery target/viz/gallery.json --mark flow
viz gallery target/viz/gallery.json --mark sankey
viz gallery target/viz/gallery.json --mark matrix
viz gallery target/viz/gallery.json --module stats --mark line --unit m/s
viz gallery target/viz/gallery.json --capability arrow-ipc --action brush
viz gallery target/viz/gallery.json --capability volume-contours --action slice
viz gallery target/viz/gallery.json --capability volume-surface --action surface
viz gallery target/viz/gallery.json --action match
viz gallery target/viz/gallery.json --action review
viz gallery target/viz/gallery.json --action trace
viz gallery target/viz/gallery.json --action follow
viz gallery target/viz/gallery.json --capability projection-density --action density
viz gallery target/viz/gallery.json --capability histogram-chart --action fraction
viz gallery target/viz/gallery.json --capability density-line --action density-line
viz gallery target/viz/gallery.json --action compare-lines
viz gallery target/viz/gallery.json --action compare-histogram
viz gallery target/viz/gallery.json --action swap
viz gallery target/viz/gallery.json --action interval
viz gallery target/viz/gallery.json --action arrow-review
```

- `--depends MODULE::DEFINITION` matches an exact key in the example’s transitive standard-library list. `--module MODULE` matches the exact module component. If both are given, one key must satisfy both. Keys are written as published, such as `stats::cartesian_tick_step`.
- `--param NAME:TYPE` matches an exact name and type in one embedded definition. Use `f64`, `i64`, `bool`, or `string`. If used with mark or unit filters, all must match that same definition.
- `--capability` selects a recorded feature of the example. `source` and `kernel` look for an embedded definition. `arrow-ipc` looks for a published Arrow asset reference. `dense-input`, `typed-input`, and `comparison-input` match the recorded input kind. `sampled-input` finds recorded sampling metadata. `volume-contours` finds a contour request with a recorded profile, grid digest and replay identity. `volume-surface` finds a recorded surface-nets plan and guarded frame request. `projection-density` locates a checked grid description and a valid cell. Its summary includes the shader hash, resident and readback bytes, replay link and native command. `histogram-chart` finds a checked companion chart that consumes the selected histogram on the device. `density-line` finds a row or column profile with selected shares from the same resident grid.
- `--action` matches the gallery author’s recorded interaction label. Accepted identifiers are `brush`, `orbit`, `time`, `slice`, `local`, `match`, `review`, `trace`, `surface`, `density`, `fraction`, `density-line`, `compare-lines`, `compare-histogram`, `swap`, `interval`, `arrow-review` and `follow`. Use `follow` to track a point between studies and `trace` for source ordinal lookup. Older indexes without action labels return no matches for this filter.

Discovery accepts at most one value for each filter. Results stay compact and report `verification.scope: index_only`. `matched_programs` identifies signatures or charts that matched, and `matched_dependencies` lists matching entry-wide library keys. An entry can attach a library key or interaction to the entire study, so those filters do not attribute a feature to a particular sibling definition. Capability and action matches describe metadata and do not establish successful execution, asset integrity, or device eligibility. Discover first, then select an ID to verify checked source. Combine the detail query with `--assets` to verify published byte counts and SHA-256.

## Compare two live density lines

Use `--action compare-lines` for the braid, spiral and folded ridge. The `density_line.comparison` object supplies the second selector, hosted and standalone routes, and a [native command](linked-density.md#compare-two-lines). The two lines reference the same checked `brush_fraction` program and density map. Native discovery requires the comparison link and command to agree with the primary cell, orientation and slot.

Use `--action compare-histogram` for one histogram and one density line. Look up `density_line.mixed` for the [combined replay](linked-density.md#compare-a-histogram-and-a-density-line). Its own brush, slice, bin, direction and index replace each single-view starting selection. Both port descriptions refer to one producer and one dataset. A malformed link, mismatched producer or invalid focus bin rejects the mixed replay.

Use `--action swap` to find studies that offer live consumer replacement. The compact result includes the same validated mixed-replay metadata as `compare-histogram`. The index label describes the action available in the study. It does not record a replacement execution.

## Discover an interval or Arrow revision review

`--action interval` returns the tide replay's data fingerprint, declared gap ranges and initial span. The span uses inclusive original row ordinals and the gap ranges are half-open. Native detail reports this metadata as `index_only`, including with `--assets`. Asset verification reads and hashes the file without decoding the tide schedule or replaying its selection.

`--action arrow-review` returns the recorded counts and sampled positions plus the two published Arrow inputs. The **Buoy review · before** and **Buoy review · after** labels identify the pair. The envelope's own Arrow input is separate. A detail query with `--assets` verifies the published lengths and SHA-256 digests and uses the bounded Arrow revision evaluator to reproduce the reviewed counts and sampled ordinals. Success reports `verification.arrow_review: counts_and_ordinals`. The detail query without assets reports `index_only`.

```sh
viz gallery target/viz/gallery.json studio-tide_watch
viz gallery target/viz/gallery.json studio-envelope --assets
```

### Compare schedules

Use `viz gallery docs/gallery.json --action interval` to find [Two gauges, one clock](time-alignment.md) and the single-gauge study. The compact entry for `gauges` identifies both chart roles and display budgets. The index describes the published interval. This query does not read local data or compute a duration.

```sh
viz gallery docs/gallery.json gauges --assets
viz align-time docs/gallery-data/gauges.viz docs/gallery-data/gauges.json
```

The first command verifies the declared assets against their digests, rechecks the source, matches both schedules and evaluates the CPU request. Look for `verification.time_alignment = checked_request_and_alignment`. The second prints the entire coverage report. A stale request cannot be replayed by changing only the interval in the index. Live plots still need WebGPU.

## Inspect a diagram

Use `--mark flow` to find [directed flowcharts](diagrams.md), `--mark sankey` for weighted flows and `--mark matrix` for directed cells. The **Flow** field viewer uses a separate vector-field simulation. For example, `viz gallery target/viz/gallery.json architecture-population --assets` verifies the row population input before replay.

## Inspect an isosurface

The surface filter returns the recorded viewport, scalar level, voxel, camera, grid, shader and logical mesh storage. Check a selected example's assets, then run `volume-plan` to recompute its checked identity. Native rendering and optional count inspection are separate [device operations](volume-surface.md).

```sh
viz gallery target/viz/gallery.json volume-plume-surface --assets
viz volume-plan plume target/viz/gallery-data/plume-surface.json
viz gallery target/viz/gallery.json volume-strata-surface --assets
viz volume-plan target/viz/gallery-data/strata.json target/viz/gallery-data/strata-surface.json
```

## Replay contour requests

Run these CPU commands with the original gallery inputs. Each [contour result](contours.md) identifies the sampled plane, exact level, grid, helpers, physical units and segment coordinates. A modified grid or mismatched replay identity is rejected. The discovery filter alone checks only the presence of the recorded fields.

```sh
viz gallery target/viz/gallery.json volume --assets
viz volume-contours plume target/viz/gallery-data/plume-contours.json
viz gallery target/viz/gallery.json volume-strata --assets
viz volume-contours strata target/viz/gallery-data/strata-contours.json
```

## Smoke test with the generated Flow study

Run this Bash script from the repository root after building the gallery and native executable. It needs `jq`. Set `VIZ` to a matching executable if it lives elsewhere. The test creates a disposable local project under `target`, previews a title change with its checked field fingerprint, then checks that a stale field fingerprint cannot publish.

```bash
set -euo pipefail
viz_bin=${VIZ:-target/debug/viz}
index=target/viz/gallery.json
work=$(mktemp -d target/gallery-query-smoke.XXXXXX)
trap 'rm -r -- "$work"' EXIT
db=$work/project.sqlite

"$viz_bin" gallery "$index" --depends flow::gyre_u --param speed:f64 |
  jq -e '.verification.checker_matches and
    any(.examples[]; .id == "studio-flow_speed" and
      (.matched_programs | index("flow_speed") != null))' >/dev/null

"$viz_bin" gallery "$index" studio-flow_speed --assets > "$work/study.json"
"$viz_bin" gallery "$index" studio-flow_speed --source flow_speed |
  "$viz_bin" --db "$db" init - | jq -e '.committed == 1' >/dev/null
jq '{base:1,fields:{flow_speed:[.example.programs[] |
    select(.name == "flow_speed") | .fields[] |
    select(.id == "presentation/title") |
    {id,hash,value:"Particle speed draft"}]}}' "$work/study.json" > "$work/edit.json"
"$viz_bin" --db "$db" preview "$work/edit.json" |
  jq -e '.committed == null and
    .dependency_group_changes.flow_speed.presentation.change == "changed"' >/dev/null
jq '.fields.flow_speed[0].hash = ("0" * 64)' "$work/edit.json" > "$work/stale.json"
if "$viz_bin" --db "$db" apply "$work/stale.json" > "$work/out" 2> "$work/rejection.json"; then
  exit 1
fi
jq -e '.code == "E_EDIT" and (.message | contains("field changed"))' "$work/rejection.json" >/dev/null
"$viz_bin" --db "$db" history | jq -e 'length == 1' >/dev/null
```


## Replay a selected-fraction chart

The **Selected fraction** gallery card is a bounded CPU reference with 28 bins
from the synthetic ridge. Empty bins have no point. A populated bin with no
selected rows shows zero. Related studies lead to Stream Lab, Braided field,
Spiral arms and the statistical histogram.

`--action fraction` discovers the three device producers. The gallery opens
the companion chart at zero-based bin 8 in Stream Lab, 36 in Braided field or
32 in Spiral arms. Each replay brushes the left half of the normalized
projection, including the centre line, and uses the full histogram slice.
Opening a replay transfers no counts or coordinates back to the host.

The query reports the checked producer and companion identities, exact brush
and slice, source asset or dense generator, and a native command. Browser
Braid and Spiral read from direct linked charts. The native replay uses a
compacted stream and has its own checked recipe identity. Detail queries
recompile both port identities against the embedded producer definition and
the checked `std::charts::brush_fraction` chart. Native `--fraction-bin`
explicitly reads 24 bytes for the requested bin after rendering.

```sh
viz gallery target/viz/gallery.json --action fraction
viz gallery target/viz/gallery.json stream --assets
viz stream-review streamed_ridge.viz streamed_ridge normalized.arrows 2401   --brush 0 0 0.5 1 --slice 0 1 --brush-fraction --fraction-bin 8
```
