# Guarded comparisons in checked projects

A named comparison fixture binds two local datasets to two distinct reference scatter charts. It requires shared x and y domains with identical declared units, and an exact list of visible observation keys on both sides. Each key must identify one row per dataset. Matched rows also agree on a category when the comparison declares group columns. The checker compares declared units directly and performs no conversion.

The [station example](../examples/statistics/multiview.viz) and its [synthetic requirements](../examples/statistics/multiview-requirements.json) use a different row order on each side. The comparison pairs the observations by station key.

```sh
viz --db target/multiview.sqlite init examples/statistics/multiview.viz
viz --db target/multiview.sqlite apply examples/statistics/multiview-requirements.json
viz --db target/multiview.sqlite compare-db station_shift > target/station-shift.json
```

The `comparison_fixtures` patch field maps names to fixtures, or to `null` to remove one. Creating, replacing or removing a fixture needs a requirements proposal and a reason. Each fixture names the two datasets, embeds the existing comparison `spec`, pins the exact x/y `units` tokens and lists its visible `keys` in Rust string sort order. A project can hold up to 16 pairs, each with at most 50,000 total input rows. The store rechecks the fixture on each proposed revision. Incompatible units, duplicate keys, missing peers, filtered-out required pairs, unexpected visible keys and mismatched categories fail the transaction. The standalone `viz compare FILE SPEC` still accepts its existing inputs, including unpaired observations.

## Inspect and publish typed edits

`compare-db NAME [REV]` exports one local editor packet. It includes the checked source closure, field descriptors for both chart definitions, the exact fixture data, ordered chart requirements fingerprints and an evidence summary. Pass the opaque `fixture_json` string to the checker to preserve signed zeros and the original numeric types across browser transport. Keep this packet with the dataset. It contains the rows.

A native editor can create a normal field patch using the packet’s revision and field hashes. Set `fields` for either or both named charts. Seal the checked preview and submit it with the usual commands:

```sh
python3 - <<'PYTHON'
import json
from pathlib import Path

packet = json.loads(Path("target/station-shift.json").read_text())
fields = {}
for chart in packet["evidence"]["charts"]:
    axis = next(field for field in packet["fields"][chart] if field["id"] == "marks/0/y")
    fields[chart] = [{"id": axis["id"], "hash": axis["hash"], "value": "temperature + 1.0"}]
Path("target/field-patch.json").write_text(json.dumps({"base": packet["revision"], "fields": fields}))
PYTHON
viz --db target/multiview.sqlite compare-guard station_shift target/field-patch.json > target/guarded.json
viz --db target/multiview.sqlite preview target/guarded.json
viz --db target/multiview.sqlite apply target/guarded.json
```

Studio can construct the same guard from a checked packet and preview. The guard has the fixture name, checker, fixture identity, two dataset identities, two chart identities before and after the edit, and the two chart requirements fingerprints when exported by a current CLI. Arrays are in left, right order. Use the original identity as the expected result for a chart the patch leaves untouched.

By default the store requires both inspected chart identities to still match. A client can use `compare-guard … --allow-peer-rebase` or set `allow_peer_rebase: true` in the guard. That permits an untouched peer to change if the combined candidate still passes the same fixture. An explicit `read` assumption about that peer still rejects a change. The receipt reports inspected, head-before and checked-after identities so a reviewer can see when a peer changed. Disjoint edits to opposite sides can therefore publish from the same base. Overlapping edits to one definition and changes to the fixture, checker or applicable requirements reject stale proposals.

## Review a newer Studio base

Import the new packet while the original comparison is open. Studio checks its source, exact fixture and field descriptors before offering a revision review. Inspect both definition identities and the old and new values and hashes for changed fields. The review also includes fixture, dataset, units, key membership and chart requirements fingerprints. A lower or equal revision, missing requirements fingerprints, changed pinned inputs, a changed edited definition or a stale edited field blocks transfer. The candidate can open independently while the current draft remains selectable in **Study**.

Use **Use revision … as this draft’s base** only after confirming that the packet belongs to the intended project. A packet provides no independent proof that two files came from the same database. Studio copies the compatible private field edits into a new draft, disables export, and requires **Preview both plots** against the exact accepted revision. The resulting patch names that revision, field hashes and guard identities. Run the native `viz preview` against your local store. Native checking verifies the requirements fingerprints against the base and head before any separate `viz apply`. Legacy packets remain editable individually.

These receipts describe finite local reference checks. The pair’s evidence key covers the fixture, both checked chart definitions, the checker and the comparison implementation. Portable replay recomputes the pair using local rows and carries only its digests, chart names and counts. The unsigned editor guard binds an inspected transition by identity. GPU behavior, renderer timing and pixels require separate evidence.
