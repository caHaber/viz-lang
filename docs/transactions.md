# Checked store transactions

The SQLite store records immutable program snapshots. Each revision binds names to content-addressed checked definitions and stores the checker fingerprint, reason, proofs, and evidence needed to reuse prior checks. A proposal is validated against its base and the current head inside one SQLite transaction. Preview uses a read transaction and does not publish evidence.

A `Patch` can contain source edits, body edits, removals, renames, visual requirements, or semantic chart channel edits. Requirements use `mode: "requirements"` and a nonempty `reason`. `visual_rules` maps stable rule names to a `VisualRule`, or to `null` to remove a rule. The complete resulting rule set is stored for each revision, including imports, so snapshots remain independently reproducible. Rules are checked against the checked program before either preview or commit; the receipt includes `visual_evidence` keyed by rule name.

Semantic channel edits are standalone implementation patches with `channels: [{"chart":"...", "series":"...", "channel":"x|y|z|when", "expression":"..."}]`. The series field names one uniquely named chart mark. Expressions use viz-lang syntax. Duplicate edits to one channel fail. For a stale base, the target channel must be unchanged. The chart schema, summary, compute mode, mark names and filters must also be unchanged; a proposed expression's helper functions and any explicit `read` assumptions must still match the base. Independent x and y edits can therefore rebase across each other, while filter, schema, helper, or target changes fail with `E_STALE` and identify the changed assumption. Receipts include `visual_changes`, grouped by chart and classified by graph node hash.

A stale definition assumption can include a `details.witness` with the expected and current semantic IDs and a path from the assumed definition to the changed definition. The check follows changed direct dependencies in name order and caps the path at 16 definitions. A project architecture change reports the two policy IDs separately.

Compute selection is another standalone implementation edit. `compute` maps chart names to `"gpu"` or `"reference"`; a stale edit is accepted only when the complete chart definition still matches its base.

Runnable request examples (submit as JSON to the transaction API or CLI):

```json
{"base": 4, "channels": [{"chart":"latency", "series":"Latency", "channel":"x", "expression":"to_float(sample) + 1.0"}]}
```

```json
{"base": 4, "compute": {"latency":"gpu"}}
```

To require an assumption to remain current, include it in `read`:

```json
{"base": 4, "read": ["axis"], "put":"fn report()->bool { axis(1) > 0.0 }"}
```

The command line should preserve these fields when parsing patch JSON and serialize the receipt fields without reducing them to source-level names. The public Rust API exports `Patch`, `ChannelEdit`, `VisualRule`, `VisualEvidence`, `Snapshot.rules`, and the visual receipt fields.

Receipts also make evidence reuse reviewable. `evidence_reuse`, `evidence_dropped`, and `evidence_added` are sorted evidence-key lists comparing the current head with the proposed snapshot. They include type, law, proof, visual, Wasm and WGSL validation checks. A key appearing in `evidence_reuse` was already recorded at the head and is still valid for this proposal. `law_evidence_changes` and `proof_evidence_changes` map owners to old and proposed evidence keys (null means that side has no corresponding evidence), so a reviewer can identify exactly which proof or law check was discharged or replaced. Each published revision carries its evidence manifest. A receipt reads that manifest without rerunning the old program or its solver. The first revision that computed a key can be much older than the latest revision that used it. The three lists compare membership in snapshots. A newly added key may already be in the historical cache after a revert. `invalidated_evidence` remains the narrower list of changed definitions' obsolete type-check keys. `changed_dependencies` maps affected definitions to before/after resolved dependency-name-to-identity maps when an edge or target identity changed. `client_compatibility` describes existing affected definitions with before/after signatures and a `compatible` flag; this flag means the definition remains present with the same public signature, not that every behavioral contract is unchanged. These fields are additive and do not alter existing receipt fields.

The [project architecture policy](architecture.md) can enforce named groups, dependency direction, placement, duplicate identity and published signatures. The optional [Studio guard](../viz/docs/studio-edits.md) binds an inspected edit to the corresponding chart before and after checking. Both are evaluated inside the revision transaction. See [finite fixtures](visual-fixtures.md), [portable evidence replay](replay.md) and the [concurrent publication benchmark](collaboration.md).

After a checker upgrade or a change to applicable evidence such as the bundled layout helper, an explicit empty apply such as `{"base": 7}` revalidates the unchanged project and publishes a `recheck` revision. Historical revisions retain their original checker and evidence identities. Preview and `viz verify` stay read-only. A second empty apply with the same checker and evidence leaves the head unchanged.

## Measuring warm native proposals

A rebase reads the head and the authored base within the same transaction. If a historical binding has the same name, object ID, stored call references and stored fact as a validated head binding, the loader reuses the checked in-memory values. A different call reference still requires validation, even when an alias resolves to an identical definition ID. An accepted apply copies unchanged binding rows into the new revision when the checker, definition and fact match. It still builds and verifies the entire candidate according to the existing publication rules. A stale checker uses the ordinary serialization path.

The paired driver seeds each sample from the same untouched SQLite file. It covers same-head preview, independent stale-base preview and apply, and a conflicting stale-base refusal. The warmed store has a published and then reverted edit to the target chart, followed by an edit to one peer. For N definitions, each stale-base sample shares N−1 exact historical bindings. The independent apply also copies N−1 unchanged head bindings into its new revision. The same-head preview has no historical binding reuse and serves as a control. The script compares full receipts or rejection diagnostics and checks the resulting logical SQLite contents. It excludes setup, database copying and parity checks from the elapsed CLI time.

```sh
python3 bench/store_rebase.py target/baseline-viz --prepare-only
python3 bench/store_rebase.py target/baseline-viz target/candidate-viz \
  --out target/bench/store-rebase.json
```

Build both executables with the same settings and checker. Run on an idle host and compare the resulting paired time series. A larger store, a base many revisions behind and concurrent contention have different costs.

On a Raspberry Pi 5, debug executables built with `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=1` ran pinned to CPU 2. Each row reports 21 alternating pairs after two warm-up pairs. Temperature at the outer run boundaries was 78.20–81.50°C, and neither boundary reported active throttling.

| Definitions | Command | Baseline p50 / p95 | With binding reuse p50 / p95 | Paired median difference |
| ---: | --- | ---: | ---: | ---: |
| 32 | Same-head preview | 33.13 / 45.03 ms | 33.07 / 34.22 ms | −0.26 ms |
| 32 | Rebased preview | 36.47 / 45.20 ms | 33.86 / 37.62 ms | −2.51 ms |
| 32 | Rebased apply | 83.89 / 103.01 ms | 79.48 / 99.06 ms | −3.48 ms |
| 32 | Stale conflict | 11.06 / 11.84 ms | 8.62 / 9.61 ms | −2.46 ms |
| 128 | Same-head preview | 64.80 / 68.81 ms | 64.51 / 66.47 ms | −0.46 ms |
| 128 | Rebased preview | 79.32 / 81.39 ms | 67.92 / 70.41 ms | −11.79 ms |
| 128 | Rebased apply | 163.53 / 181.00 ms | 132.76 / 161.86 ms | −11.62 ms |
| 128 | Stale conflict | 30.62 / 32.26 ms | 19.92 / 22.29 ms | −10.83 ms |

The paired difference subtracts each baseline sample from its corresponding candidate sample. Apply timings include SQLite publication and fluctuate more than read-only conflict checks. These are isolated subprocess timings on the same device and checker, with no concurrent writers.
