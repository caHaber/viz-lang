# Checked store transactions

The SQLite store records immutable program snapshots. Each revision binds names to content-addressed checked definitions and stores the checker fingerprint, reason, proofs, and evidence needed to reuse prior checks. A proposal is validated against its base and the current head inside one SQLite transaction. Preview uses a read transaction and does not publish evidence.

A `Patch` can contain source edits, body edits, removals, renames, visual requirements, or semantic chart channel edits. Requirements use `mode: "requirements"` and a nonempty `reason`. `visual_rules` maps stable rule names to a `VisualRule`, or to `null` to remove a rule. The complete resulting rule set is stored for each revision, including imports, so snapshots remain independently reproducible. Rules are checked against the checked program before either preview or commit; the receipt includes `visual_evidence` keyed by rule name.

Semantic channel edits are standalone implementation patches with `channels: [{"chart":"...", "series":"...", "channel":"x|y|z|when", "expression":"..."}]`. The series field names one uniquely named chart mark. Expressions use viz-lang syntax. Duplicate edits to one channel fail. For a stale base, the target channel must be unchanged. The chart schema, summary, compute mode, mark names and filters must also be unchanged; a proposed expression's helper functions and any explicit `read` assumptions must still match the base. Independent x and y edits can therefore rebase across each other, while filter, schema, helper, or target changes fail with `E_STALE` and identify the changed assumption. Receipts include `visual_changes`, grouped by chart and classified by graph node hash.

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
