# Reviewing visual graph dependencies

Query a checked definition with `viz graph FILE NAME` or `compiler.graph(source, name)` in the Wasm API. Stored graph queries include the same groups in their graph object. The response includes the definition's existing root ID and named nodes, and adds four entries under `dependency_groups`.

| Group | Direct scope |
| --- | --- |
| `data` | Typed input schema, declared ranges and missing-value policy, mark expressions and filters, summary operations, facets, uncertainty, sampling and linked selection and histogram logic. For a function or kernel this covers the checked source body and declaration. |
| `layout` | Mark kind, reference histogram bin count and the checked bundled operations used for reference scaling, tick spacing and histogram assignment. It names the geometry nodes consumed by reference layout. |
| `eligible_device` | Compute request, performance requirements and eligible lowering: stage, precision, workgroup, shader and linked logic, plus relevant typed source inputs. An ineligible lowering reports `eligible: false` with a diagnostic code. |
| `presentation` | Title, axis text, declared units, series names and [interaction declarations](interactions.md), including annotation anchors and checked easing definitions. Units carry display meaning here and do not convert input values. |

Each group has a versioned SHA-256 `key`, a list of `nodes`, a list of `upstream_nodes` and a map of `definitions` from names to checked semantic IDs. Layout names its bundled definitions with `std::` qualification, so a same-named project function cannot masquerade as a layout implementation. A definition ID carries changes to transitive callees. A rename can change the displayed names while leaving the semantic key stable.

The device dependencies of every chart and kernel include the checked [GPU routing policy](compiler-policy.md), even when the device path is ineligible. Pure scalar functions omit it.

The keys scope the direct declarative change and identify its inputs. A channel edit can preserve the layout key even though layout consumes different coordinates. Follow `upstream_nodes` and existing node edges to understand downstream effects. In an eligible projection, channel edits also change the device key when its checked inputs or lowering change. A title edit changes the presentation key. It can also change the existing `backend/kernel` node hash because that exact `metadata.kernel_id` still binds the whole checked definition. Both identities remain available.

For example, compare the groups returned by `viz graph` before and after edits to this file:

```viz
chart measurements(x: f64) {
    missing drop;
    title "Measurements";
    bins 24;
    histogram(x);
}
```

Changing the title affects only `presentation`. Changing `bins 24` to `bins 31` affects `layout` through the bin assignment node. Changing `histogram(x)` to `histogram(x+1.0)` affects `data`. The chart stays ineligible for device computation in all three cases.

Group keys are review aids. Continue using exact definition and field guards for proposals, and the checker, target, requirements, proof model and inputs for evidence or artifact reuse. Eligibility describes available lowering. Device acquisition, proof binding, dispatch, fallback, transfers, layout overlays and actual rendering still depend on the selected execution path and runtime conditions. A graph observes no GPU execution.

Native `viz preview`, `viz apply`, and `viz diff FROM [TO]` include `dependency_group_changes` alongside the existing node changes. The keys are grouped by definition and report the added, removed or changed groups with optional before and after keys. For example, a title edit lists the presentation group while the root-bound kernel ID can still appear in the node changes. A failed graph query uses `visual_graph_diagnostics` and gives each side's status. A missing side has no visual definition at that name, while an unavailable side carries a construction error.

A stale channel edit adds `details.channel` to its diagnostic with the before and head graph status, the channel's node hash when available, and all four group keys. Read the exact stale witness and current definition when revising the edit. Changes to sibling channels retain their existing rebase behavior. Group keys describe the conflict without changing the validation policy.

`visual_fixture_key_changes` records evidence keys independently of the semantic graph groups. Preview and apply compare the recorded head key with the candidate's newly checked key. Diff compares the keys persisted on both revisions. An evidence refresh can change a key while the chart's source and group keys stay stable. A null key means the revision has no recorded key for that fixture. The live compiler supplies bundled operations when querying both graph sides. Portable replay validates the fixture evidence locally against the supplied snapshot.

Run the focused native tests and use the rebuilt Wasm bundle for the parity probe.

```sh
CARGO_PROFILE_TEST_DEBUG=0 CARGO_BUILD_JOBS=1 cargo test --locked -p viz-lang-compiler --test graph_dependencies
node viz/tests/graph-dependencies.mjs target/debug/viz
```

Omit the last argument for the Wasm-only probe. To compare the implementations, supply a native `viz` built from the same checkout as the bundle.
