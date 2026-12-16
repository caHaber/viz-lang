# Studio field editing

Open a chart and choose **Edit**. The compiler supplies the editable groups, labels, controls, current values, choices, hints and hashes. When a chart calls a function or kernel, **Edit definition** includes the reachable helpers. Change a field and choose **Preview changes** to render the candidate and compare execution timings. A helper preview lists affected definitions. **Apply changes** accepts the preview into the private draft. **Undo** restores the preceding source and **Discard** cancels a preview.

Ordinary files and gallery examples export field edits with a manually selected base revision. Each edit has `id`, `hash` and `value`. The field hash detects a stale value. Use a bound snapshot to guard the chart and its requirements as well.

## Open a project snapshot

From the repository root, create a fresh checked project and a portable copy of one chart, its dependencies and its data.

```sh
db=target/studio-$$.sqlite
target/debug/viz --db "$db" init viz/examples/normalize.viz
target/debug/viz --db "$db" studio-db terrain viz/examples/normalized.json > target/terrain.json
node viz/serve.mjs
```

In [Studio](http://127.0.0.1:4173/studio) open `target/terrain.json` as a single file. Choose **Edit**, pick `normalize` and try `x / (max + 10.0)`. Preview and **Export patch** before applying the draft. Save the download as `target/terrain-edit.json`. Studio binds the displayed revision, checker, original chart identity, proposed chart identity, requirements and dataset fingerprints. The browser keeps this copy in memory. No project or data is posted to the server.

```sh
target/debug/viz --db "$db" preview target/terrain-edit.json
target/debug/viz --db "$db" review target/terrain-edit.json terrain viz/examples/normalized.json
target/debug/viz --db "$db" apply target/terrain-edit.json
```

The store checks both chart identities, the field hash, visible dependency closure and requirements at publication. A new caller outside the inspected chart blocks a helper edit. For a shared helper, preview a project-wide native proposal and review every dependent. Bringing a conflicting newer snapshot into Studio marks the older one stale. There is no continuous connection to SQLite. Native publication always checks the current head.

A `viz-studio-1` file contains the exact source closure plus a JSON input string or base64 Arrow IPC. The browser checks the data fingerprint against the included bytes. `review` requires the named chart and matching dataset. `preview` and `apply` have no dataset argument and check stored rules against their own fixtures. The browser cannot supply a solver receipt, a trusted benchmark or a replacement requirement. Treat exported files as copies of the data they contain.

Run `node viz/tests/edit.mjs` and `node viz/tests/snapshot.mjs` to exercise the private draft and browser-to-SQLite workflows. The second test also tries tampering, two independent changes, competing edits and adding a caller between preview and apply.

## Review pinned visual fixtures

Preview against the project’s fixture expectations by exporting `studio-db` with the same JSON rows and categories used by the named fixture. In **Edit**, the fixture panel shows the original chart’s result. Change a field and choose **Preview changes** to see the candidate’s result beside it. Editing a field again clears that comparison. A failure shows the first failed portable assertion for the fixture, with the diagnostic and observed result.

Studio checks declared units, retained source rows, series counts, gap positions, point coordinates with the declared tolerance, and the exact membership of named series in closed chart-space rectangles. Studio checks reference axis ranges and hit centers at the fixture’s declared viewport and coordinate frame. Fixed-domain scatter fixtures also check that the layout preserves every retained mark inside the declared chart-space bounds. The portable camera check uses the fixture’s declared matrix and CPU hit centers. Provenance review matches the declared dataset name and pinned input digest. Pixel comparisons, device checks and actual renderer observations stay in native review. Fixtures for different inputs, including Arrow IPC snapshots, are unavailable for browser review. Changing the draft input also makes the comparison unavailable until the bound project base is restored. The matching JSON stays local.

A failed fixture disables **Export patch**. **Apply changes** can still keep the candidate as a private draft, and **Discard** restores the original preview state. Native `viz preview` and `viz apply` evaluate the full stored requirements independently. The browser’s status is scoped to the listed assertions and does not certify a native render, device plan, or publication.

Run `VIZ_BIN=target/debug/viz node viz/tests/fixture-review.mjs` with matching native and browser builds. The test imports a fixture snapshot into Studio, previews a passing title edit and failing gap and selection edits, and checks that a private draft cannot publish anything or export the rejected proposal.

## Review an imported newer snapshot

While a project draft is open, import a newer `studio-db` snapshot for the same chart. Studio shows the two revisions, definition and requirements fingerprints, input identity, caller scope, and the checked values of the edited fields. Choose **Keep original draft** to leave the current view open or **Open separately** to inspect the imported revision on its own. Both copies stay private.

When the data fingerprint changes, the review lists changed input positions, trailing additions and removals and the first position of each added or removed category key. Counts include all changes, with a sample of up to eight positions per list. The report omits input values and category names. These are zero-based slots before filtering. Inserting a row can shift many slots. The [same bounded comparison](../../docs/session.md#compare-pinned-inputs) is available in the native session. A changed or unreviewable dataset cannot authorize a transfer.

**Carry private edits** is available when the data, checker, requirements, caller scope and edited fields agree. Studio also accepts an intervening title change on an otherwise identical checked chart when the title is outside the private edits. Other chart or dependency changes require separate review. Revision numbers and matching fingerprints do not establish a common project. Confirm both snapshots came from the project you intend to edit before transferring.

The transferred values are staged in the new revision’s controls. Preview them again before exporting. The original draft remains available, and neither the transfer nor preview writes a revision to SQLite. Native publication checks the new proposal against the actual current head.

## Try the station fixture lesson

Open [Station fixture](../../docs/viz-lang-Studio.html#fixture_station), or visit `/studio#fixture_station` on the local server. The sample opens in Edit with five synthetic station readings in millivolts. One null row is dropped during input preparation, and the mark predicate leaves a gap in the projected series. **Try a passing title edit** fills a presentation field. **Try a failing selection edit** moves the rightmost point outside the closed chart-space rectangle. **Try a failing axis range edit** shifts the x-axis range. Preview each edit and inspect the expected and observed values. The failing candidate remains private and its patch cannot be exported. The fixture checks its x-axis range and CSS-pixel hit centers at its declared 960 × 560 viewport.

The standalone lesson includes a checked revision 2 packet. The build generates it from the [repository fixture](../../examples/statistics/visual_fixture.json) through a disposable native project. The lesson works offline and opens without a personal store. Switching studies keeps the current lesson draft in memory. Reload returns to the published baseline.

To reproduce the native publication gate for a passing download, generate the same project in a fresh directory and pass the exported patch to `preview`.

```sh
viz=target/debug/viz
fixture=examples/statistics/visual_fixture.json
work=$(mktemp -d target/station-fixture.XXXXXX)
db="$work/station.sqlite"
jq -r '.source' "$fixture" | "$viz" --db "$db" init -
jq '{base:1,mode:"requirements",reason:"Load station fixture",
  visual_rules:{(.rule_name):.rule}}' "$fixture" | "$viz" --db "$db" apply -
"$viz" --db "$db" preview ~/Downloads/station-edit.json
```

Bound JSON snapshots preserve the original integer tokens and signed zero through the Data view, rendering, and fixture review. Saving a bound JSON dataset and supplying it again to native `studio-db` reproduces the input fingerprint. Editing or replacing that data leaves the pinned path. Ordinary browser data entry continues to reject `i64` values outside JavaScript’s exact integer range.

## Changing a requirement

On the unmodified station lesson or a compatible JSON project snapshot, open **Visual checks** and choose **Edit requirement** on a named fixture. Pending chart edits, an active implementation preview or a conflict lock this control. Keep a private draft separate from the revision where a requirement changes.

1. Explain the change and edit a numeric field. The station lesson starts with a closed selection from sample 2 through sample 4. Set the X lower bound to 3.5 and choose **Review requirement**. The lost slot appears in the diagnostic, and export stays disabled.
2. Set the bound to 3. The same two slots remain. Review the before and after values and choose **Export requirement**. Changing the reason or a value invalidates that review. For long fixtures, each page holds up to 16 editable fields and retains edits on the other pages.
3. In the fresh project above, run the full [native requirement review](../../docs/requirement-review.md) and ordinary preview. Use `apply` only for the reviewed patch on the same checked head.

### Transfer an open numeric draft

In **Edit requirement**, open **Review on a newer snapshot** and choose a checked Studio JSON file. Confirm that both snapshots came from the project you intend to edit. **Review transfer** shows the old and new values for every changed numeric field in the selected fixture, along with the private proposals. It requires the same definition, checker, dataset, named fixture and checked noneditable context. If the newer snapshot changed a drafted field, the review stops, even when the proposed and newer values happen to match. Legacy snapshots without a checked context can still use the original editor.

When a fixed assertion changes, the comparison shows its path and the exact old and new values available in each portable snapshot. For example, `/viewport/0` names the width in pixels. Signed zeros remain distinct. Native-only checks stay private. To see their actual values, run [`transfer-requirements`](../../docs/requirement-review.md#transfer-a-private-draft-after-publication) against the original database and inspect `context_changes`. An incomplete explanation never unlocks transfer.

A successful review uses the newer revision’s independently checked field hashes and runs the portable fixture again on the merged draft. **Export transferred requirement** downloads a separate guarded patch for the newer revision. The original proposal, its field values and the reason stay open. Changes elsewhere in the project can still affect native validation. Run `viz review-requirements` and `viz preview` on the transferred file before publishing.

```sh
"$viz" --db "$db" requirement-fields station station_gaps_and_scale
"$viz" --db "$db" review-requirements ~/Downloads/station-requirements.json station
"$viz" --db "$db" preview ~/Downloads/station-requirements.json
```

The export contains a revision, a reason and guarded field edits. It carries no replacement chart or fixture rows. Browser review checks the portable subset using the declared input and layout. The store preserves native-only assertions and runs the complete publication gates. The JavaScript API is `compiler.previewRequirements(source, name, inputJson, fixtureReviewJson, fixture, edits)`. Pass the original JSON strings. An empty edit array describes the fields and baseline.

## Compare two Arrow inputs

[Open the synthetic buoy comparison](../../docs/viz-lang-Studio.html?reviewArrow=sample#envelope), or choose **Data → Review Arrow** from a chart. **Try the sample** compares four original records with five revised records split into different batches. Expand the fingerprints and change positions to see how one new row, two changes in missingness and eight changed readings are counted.

For a private comparison choose a before and after file, then **Compare files**. The [bounded comparison](../../docs/session.md#compare-arrow-streams) runs locally in Wasm. Opening these streams leaves the editor and active input untouched. Replacing either file, closing the dialog or leaving the study discards any pending result. To use a different stream as the chart input, open it through the regular file picker.

Without WebGPU the plot shows the required warning. Review, source checks and Arrow downloads remain available. Generated inputs are materialized on the Data tab. PNG export needs a live plot.
