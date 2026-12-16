# Review visual requirement changes

Use `viz --db DB review-requirements PATCH CHART` to review changes to the named visual fixtures for one checked chart. The patch uses the same requirements format as `preview` and `apply`.

```json
{
  "base": 2,
  "mode": "requirements",
  "reason": "Require the station fixture to retain both audited rows",
  "visual_rules": {
    "audited_stations": {
      "chart": "station",
      "rows": [[0, 4], [1, 7]],
      "retained_rows": [0, 1]
    }
  }
}
```

Each rule entry replaces a whole named fixture. Preserve its existing assertions when the intended change is limited to one assertion. A null entry proposes removing the fixture. Use `viz --db DB rules` to inspect the current rules and `viz --db DB history` for the revision before preparing the patch. The command requires the exact current base, a current checker, a nonblank reason and a change confined to the requested chart's visual rules. Changes to chart code, architecture policy and comparison fixtures have separate workflows.

The `viz-lang:requirement-review@1` JSON report binds one checked chart definition and check key to the before and after chart requirement identities. For each changed fixture it includes:

- A change of `added`, `removed` or `changed`.
- Before and after rule identities, exact dataset hashes, row and category counts, and viewports. Raw fixture data is omitted from the lane summary.
- Before and after values for each changed assertion field. An explicit empty list can be a requirement, such as requiring missing policy to retain zero rows.
- A before and after status of `passed`, `failed` or `absent`, with native fixture evidence or a diagnostic when applicable.

Both lanes use the same checked chart and its dependencies. The top-level status is `failed` when either checked lane fails. A checked removal can still eliminate protection, so examine the assertion diff even when the report passes. Fixture validation results appear in the report, while malformed patches, wrong scope and stale base produce command errors. As with the native fixture checks, a device requirement can test a compiler plan and budget without running a device. No rendered image or hardware performance is measured.

Use `viz --db DB preview PATCH` to run the publication gates for the whole project, then `viz --db DB apply PATCH` to request publication. A competing publication makes a requirements patch stale, so inspect the new base and review again. Requirement review opens the store read-only and leaves its history and evidence caches untouched. For implementation changes with the existing requirements held fixed, use `review-fixtures PATCH CHART`.

## Edit existing assertion values

Use the standalone `assertion_edits` member in a requirements patch to change numeric fields without replacing a fixture. Copy the chart definition ID, checker, chart rules ID, selected dataset ID and named fixture rule ID from the checked snapshot and its fixture review packet.

```json
{
  "base": 2,
  "mode": "requirements",
  "reason": "Tighten the audited point tolerance",
  "assertion_edits": {
    "chart": "station",
    "before": "<chart definition ID>",
    "checker": "<checker>",
    "rules": "<chart rules ID>",
    "data_id": "<pinned input dataset ID>",
    "fixture": "audited_stations",
    "rule_id": "<fixture rule ID>",
    "edits": [
      {"id": "points/0/tolerance", "hash": "<field guard>", "value": 0.125}
    ]
  }
}
```

Use the field IDs and hashes from the shared assertion field descriptors. Editable fields include point tolerances, axis range endpoints and tolerances, selection rectangle bounds, and CPU hit extent bounds. A batch checks all field hashes against the original fixture and validates the final bounds. Hosts can submit both endpoints together to move a whole interval. Values must be finite, tolerances must be nonnegative, and every entry must change an existing field. Array positions in field IDs are scoped to one pinned rule version.

The store resolves typed edits from the checked fixture. It preserves rows and categories exactly, including wide integers and signed zero, and carries forward all other assertions. Typed edits cannot include raw fixture replacements or other patch operations. Even an intervening change to an unrelated definition requires a new review at the current revision. A portable preview can evaluate its supported assertions on the pinned input. Use the native review to check all assertions on the changed fixture, and use ordinary preview and apply for the publication gates.

## Discover the exact guard from a project

Use `viz --db DB show CHART` to find the named visual rules, then `viz --db DB requirement-fields CHART FIXTURE` to obtain the current `base`, the complete `assertion_edits` guard with an empty edit list, and typed `fields`. This read-only query omits fixture rows and reports the format `viz-lang:requirement-fields@1`. It rejects the wrong chart, an absent rule or a revision checked by a different compiler. An empty list of fields means this workflow cannot edit the rule.

For the [station lesson](../viz/docs/studio-edits.md#changing-a-requirement), the following creates a separate patch that still selects both audited samples. Use the project from the lesson and an unused output path.

```sh
viz --db "$db" requirement-fields station station_gaps_and_scale |
  jq '{base, mode:"requirements", reason:"Include only the two audited samples",
       assertion_edits:(.assertion_edits + {edits:[
         .fields[] | select(.id=="selections/0/x_low") | {id,hash,value:3}
       ]})}' > "$work/bounds.json"
viz --db "$db" review-requirements "$work/bounds.json" station
viz --db "$db" preview "$work/bounds.json"
```

For a negative test, set the proposed lower bound to 3.5. The required selection slots are unchanged, but the new interval loses the mark at sample 3. The native review includes both outcomes and the changed rectangle. The project preview rejects the change.

## Transfer a private draft after publication

Run `viz --db DB transfer-requirements PATCH CHART` with the original typed proposal and the same project. The command opens the store read-only. One transaction sees the historical base and a consistent current head. It validates the original hashes and reviews the original numeric proposal. The chart, checker, dataset, named fixture and noneditable context must still match.

The `fields` object lists each drafted or changed assertion by its field ID, with base, head and proposed values. Signed zeros are compared by their exact bits. `fixture_changes` shows changes to other named fixtures for that chart. The context fingerprint includes the viewport, assertion structure, bounded coordinate frames, native-only checks and noneditable values. The dataset is guarded separately. An existing Studio packet without the context fingerprint still supports review at its own revision.

For the named fixture, `context_changes` explains a changed guard at the level of fixed values. Keys are JSON Pointers into the original rule. A slash inside a series name becomes `~1`, and a tilde becomes `~0`. Each change has `before`, `after` and a `change` of `added`, `removed` or `changed`. Array positions are zero-based. A required empty list remains visible. Numeric draft fields stay in `fields`, while source rows and categories have their own dataset guard.

A viewport change and a new count requirement can appear together in a blocked result.

```json
{
  "context_changes": {
    "/viewport/0": {"change": "changed", "before": 960, "after": 940},
    "/dropped_rows": {"change": "added", "before": null, "after": 1}
  }
}
```

Studio obtains canonical JSON text for each portable value from Wasm. This retains signed zero and integer precision. For the example above Studio can show both viewport widths and identify the native-only dropped-row check. Its private value is available through native review. If a difference is hidden or a fixture or context fingerprint is missing, the transfer remains blocked. Keep the original draft and inspect the full result in its source project.

A `ready` result includes a new guarded `proposal` and a complete native review. A `blocked` result includes the conflicts and a null proposal. An invalid historical guard is an error. Overlapping edits are blocked even if both authors chose the same new number. Disjoint bounds can still form an invalid interval, so the merged fixture is checked again. The transfer never commits or changes the original patch.

```sh
viz --db "$db" transfer-requirements "$work/bounds.json" station > "$work/transfer.json"
jq -e 'select(.status=="ready") | .proposal' "$work/transfer.json" > "$work/candidate.json" &&
  viz --db "$db" preview "$work/candidate.json"
```

Review the complete project preview before publishing the candidate with `apply`. A later publication makes its revision guard stale again. Studio's [transfer view](../viz/docs/studio-edits.md) performs the portable checks and preserves the original export separately.
