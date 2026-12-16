# Portable evidence replay

`viz evidence` exports a deterministic JSON manifest for a checked store revision. Share it with someone who already has the corresponding definitions and visual fixture inputs in a checked local store. Equivalent snapshots can use different revision numbers.

```sh
viz --db target/work.sqlite evidence 3 > target/evidence.json
viz --db target/reviewer.sqlite replay target/evidence.json
```

Omit the revision to use the local head. Pass a revision after the manifest path to select a historical snapshot, or pass `-` to read the manifest from standard input. The selected revision supplies the definitions, policy and fixture data. Export and replay compute evidence with the current executable and require the revision to match its checker. A historical export recomputes evidence and may differ from the evidence recorded at publication if a bundled runtime helper or the local solver changed.

## What the manifest records

| Section | Evidence |
| --- | --- |
| Definitions | Resolved semantic IDs, direct dependency IDs, type-check keys, counts of declared preconditions and postconditions, and opaque-call status. Semantic IDs cover transitive definitions. |
| Finite laws | The law key and number of enumerated cases. |
| Solver | Z3's numeric version when available, a fingerprint of its full reported version, the checked integer model, and per-definition query and evidence digests. `checked_only` lists definitions outside the chart solver policy's eligible subset. |
| Visual fixtures | Rule and dataset fingerprints, the chart name, the finite fixture check key, the count of assertions and the bundled layout helper identity where applicable. The checks apply to the original fixture rows and viewport. |
| Keyed comparisons | Digests of both datasets, both checked scatter definitions, the pair requirement and visible key membership. See [guarded comparisons](multiview.md). |
| Architecture | Digest of the active [project policy](architecture.md) after local enforcement on the same resolved graph. |
| Targets | Portability-check keys and digests of the generated WebGPU shader and Wasm dispatch module, or a reason code for the reference execution path. |
| Native | Operating system, architecture and streamed SHA-256 of the running executable. |

A declaration of contracts identifies checks the program specifies. Solver entries record the obligations actually discharged under the included model. A fixture entry identifies its inputs and certifies that the declared assertions passed locally. Its check key covers those inputs and the implementation identity rather than hashing all observed geometry. Target validation checks the generated module and shader without dispatching them. Device execution, driver behavior, timing, and Rust host adapter behavior need separate evidence.

The manifest contains semantic names and deterministic hashes. Keep source, fixture rows, paths, revision reasons, shader text and executable bytes in the local workspace. Peers can test guesses against public hashes, so consider that exposure before sharing manifests with sensitive or low-entropy inputs.

## Replay and trust

Replay checks the manifest version, checksum, positive source revision and lowercase executable digest, then independently checks the local definitions, finite laws, solver obligations, visual fixtures and targets. The local environment supplies Z3 through the existing solver configuration when the snapshot requires it. The transport supplies evidence claims and their identifiers. Replay rebuilds them using local inputs. Replay compares the rebuilt evidence, with exact checker and proof-model identities, and keeps the store and its evidence cache untouched.

A checksum catches accidental changes. A sender can recompute it, so recipients establish evidence by running replay against their own snapshot. The selected local toolchain runs the checks. The manifest carries a reported Z3 version, while local replay runs the solver again and checks the resulting obligations. Replay identifies stale evidence by section when definitions, fixture inputs, laws, solver claims, or targets differ. A changed transitive helper changes the affected semantic IDs, and a changed rule or fixture changes its fingerprint.

Replay reports the native executable fingerprint as `same_fingerprint` or `not_comparable`. A difference also reports the native fields that changed. Local portable checks can agree across different executables. A matching fingerprint means the claimed executable digest, OS and architecture equal the local values. The manifest is unsigned and provides no attestation of what the sender executed. Adapter and driver comparisons need a separate run.
