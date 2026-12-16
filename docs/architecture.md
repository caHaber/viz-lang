# Project architecture audit

Use `viz audit` to check a current or historical store revision against a JSON architecture policy.

```sh
viz --db target/project.sqlite audit architecture.json
viz --db target/project.sqlite audit architecture.json 3
```

The audit reads the snapshot's checked semantic facts and reports its revision, checker, and policy fingerprint. It leaves definitions and evidence caches untouched. A findings report has `passed: false` and named violations. An invalid document or snapshot returns a diagnostic.

## Policy

This policy puts public entry points in the API group and resolves the rest of the local implementation by name prefix. It permits API definitions to call core definitions.

```json
{
  "version": 1,
  "groups": {
    "api": {"definitions": ["api_amount"]},
    "core": {"prefixes": ["core_"]}
  },
  "allow": {"api": ["core"]},
  "signatures": {"api_amount": "(i64) -> i64"},
  "placement": {"api_amount": "api", "core_amount": "core"},
  "duplicates": "forbid"
}
```

- `groups` classifies each checked definition by exact name or literal prefix. When groups are declared, every definition must match exactly one group. Standard-library definitions linked into the snapshot follow the same rule.
- `allow` lists permitted direct dependencies from each caller group. Within-group calls are allowed. Between groups the default is to reject the edge. A path through several groups is allowed when each of its direct edges is permitted.
- `signatures` pins publication and checked signatures, including effects. Use the signature shown by `viz show NAME`.
- `placement` requires the named definition to resolve to the specified group. A selector reserves a name or prefix for classification, while a placement rule requires the named symbol to exist.
- `duplicates: "forbid"` reports names with the same resolved semantic ID. This is identity of checked definitions and their dependencies. Behavioral equivalence requires separate evidence.

Fields may be omitted individually. The default version is 1 and duplicate definitions are allowed by default. A policy must impose at least one requirement. Each group needs a selector, each dependency or placement group must exist, and the document is limited to 4,096 policy items, counting groups, selectors, permission sources and destinations, pins, and placements.

## Scope

The audit checks direct edges in the compiler-resolved dependency graph. Calls through a Rust import are visible as edges to its viz declaration. Auditing the implementation behind an opaque adapter requires information from its Rust project. The reported groups describe where definitions belong in the checked graph. Source paths, runtime behavior, and performance remain outside the policy.

## Enforce a policy on every revision

An audit is read-only. To make a policy part of the checked project, preview and apply a requirements patch using the current revision. For example, the following pins a public function and forbids duplicate resolved definitions.

```json
{
  "base": 1,
  "mode": "requirements",
  "reason": "Keep the published amount API stable and require one implementation per definition.",
  "architecture": {
    "set": {
      "signatures": {"api_amount": "(i64) -> i64"},
      "duplicates": "forbid"
    }
  }
}
```

Use `viz rules [REV]` to read the current or historical policy. A replacement uses another `set` patch. To clear the requirement, use `"architecture": "remove"` in a separate reasoned requirements operation. Each revision stores its effective policy, including revisions written by import. Ordinary implementation patches cannot change it. A proposal based on an earlier policy must be inspected again. Receipts identify the old and new policy hashes, and replay checks the effective policy against the local graph. Failed validation leaves the old revision and evidence intact.
