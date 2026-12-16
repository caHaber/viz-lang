# Directed diagrams in viz-lang

The [architecture and goals page](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html) is an interactive example. Select a node, connection or matrix cell, or use the arrow keys. **View & edit .viz** opens the actual definition and its input. The browser checks the chart and computes layout locally in Wasm. **Save SVG** exports the current checked picture. The source and data buttons save the current editor text, including unverified edits.

The live page draws checked geometry with WebGPU. Its SVG overlay provides labels, focus and selection. If WebGPU is unavailable or the device is lost, the diagram area displays a text warning. Saving a vector copy is an explicit export.

| Mark | A suitable question | What the layout checks |
| --- | --- | --- |
| [`flow`](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#review) | Where does a rejected change go? | Directed connections can return to an earlier layer. Feedback links have a distinct color. Each weight must be finite and nonnegative. |
| [`sankey`](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#population) | How many rows reach a branch? | Every ribbon needs positive weight. Directed cycles are rejected. A single scale maps weight to width across all layers. |
| [`matrix`](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#dependencies) | Which modules call each other? | Rows are sources and columns are targets. Each ordered pair has at most one nonnegative entry. The reverse pair and diagonal are independent. |

## A chart and its edge table

Save the following in `connections.viz`.

```rust
pub chart connections(source: f64, target: f64, rows: f64) {
    missing reject;
    title "Filtering a table";
    axes "Source", "Target", "Rows";
    sankey(source, target, rows) as "Population";
}
```

Save the synthetic table in `connections.json`. Each row names a source, a target and a magnitude. Node IDs start at zero. The optional `categories` dictionary maps IDs to labels. Row 1 goes from Raw to Excluded, for example. A missing row that gets dropped has no effect on this dictionary.

```json
{
  "categories": ["Raw", "Retained", "Excluded", "Selected", "Outside"],
  "rows": [[0,1,72], [0,2,28], [1,3,48], [1,4,24]]
}
```

```sh
viz check connections.viz
viz fields connections.viz connections
viz graph connections.viz connections
viz plot connections.viz connections connections.json
```

The last command computes reference geometry for a 960 × 560 viewport. Its `diagram` result includes the node labels, layer, bounds, incoming and outgoing totals and every edge's projection slot, original weight and end nodes. A flow or ribbon has four cubic Bézier control points. A matrix cell has a rectangle. The receipt describes layout. Rasterization and device execution are separate claims.

The standard definitions live in [charts.viz](../compiler/std/charts.viz). Use `use std::charts::flow_map;`, `use std::charts::row_flow;` or `use std::charts::dependency_matrix;` instead of declaring a local chart. Inspect or change them directly in [Flowchart](https://cahaber.github.io/viz-lang/viz-lang-Studio.html#std_flow_map), [Sankey](https://cahaber.github.io/viz-lang/viz-lang-Studio.html#std_row_flow) or [Matrix](https://cahaber.github.io/viz-lang/viz-lang-Studio.html#std_dependency_matrix).

## Draw the compiler's graph

[Trace a chart](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#trace) starts at the linked histogram of a synthetic ridge. Choose **Center on** to show one node, its direct dependencies and its consumers. Activate a neighboring node, then **Center on this node**. **Change chart** accepts a private, self-contained program and the chart name. An invalid draft leaves the most recent successful diagram available. The page uses the local Wasm compiler and the checked `flow_map` chart. A diagram of the [proposed CPU pipeline](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#targets) is a design study.

```sh
mkdir -p target/diagrams
viz graph viz/examples/stream-lab.viz streamed_ridge --flow links/histogram > target/diagrams/ridge.json
printf 'use std::charts::flow_map;\n' > target/diagrams/view.viz
viz plot target/diagrams/view.viz flow_map target/diagrams/ridge.json
viz web target/diagrams/view.viz flow_map target/diagrams/ridge.json target/diagrams/ridge.html
```

Omit the node after `--flow` to export all local nodes and edges. The table also works with `dependency_matrix`. Here each row is a dependency and each column is a consumer. The separate module matrix on the architecture page counts calls from caller to callee. Read the arrow or cell direction for each dataset.

`compiler.graphFlow(source, name, focus)` in the browser and `viz_runtime::graph_flow` in Rust both produce exactly `categories` and `rows`. The ordered labels are the visual graph's node IDs. Each unit-weight row points from a local entry in `dependencies` to its consumer. A repeated local dependency gives one edge. External definition IDs remain in the full `viz graph` reply. Isolated nodes appear in the full view. A single disconnected focus, missing focus, unrepresentable label or over-budget table produces `E_GRAPH_FLOW`. A crowded view can still require a narrower focus or a larger viewport.

## Interpretation and limits

- Source and target expressions have type `f64` and must produce integer IDs from 0 through 63. With labels, every endpoint must be in the dictionary. Without labels, the highest ID determines the dictionary size. Up to 256 visible edges are supported. Diagram inputs use one mark and reference layout. The checker rejects grouping, GPU compute or performance contracts for these marks.
- The standard projection fields keep the stable IDs `marks/0/x`, `marks/0/y` and `marks/0/z`. Their semantic roles are source, target and weight. Node labels are separate from series names. A hit identifies an edge's projected slot, which can differ from the original input row after dropping missing observations.
- The [layout](../viz/src/plane/diagram.rs) assigns depth by longest forward paths and uses neighboring layers to reduce crossings. A flowchart can have cycles. A Sankey diagram can have sources and sinks at any stage. Its node size uses the larger of incoming and outgoing totals. It does not assume conservation. Check these totals before interpreting a flow as a partition. Crowded layouts can require a larger viewport.
- The compiler and revision diagrams are explanatory maps. The ridge uses the same checked selection and typed synthetic Arrow fixture as the [brush fraction study](../viz/web/fraction-reference.js). The library matrix is recomputed when the site is built, using the compiler catalogue's distinct direct dependencies. A call from one definition to another counts once regardless of the number of call sites or executions.

## Verification

```sh
cargo test --locked -p viz-lang-compiler --test diagrams
cargo test --locked -p viz-runtime --test diagrams
npm --prefix viz run build
VIZ_BIN=target/debug/viz node viz/tests/diagram-parity.mjs
node viz/tests/architecture.mjs
```


## Trace numeric operations

[Inside a numeric kernel](https://cahaber.github.io/viz-lang/viz-lang-Architecture.html#ir) uses `viz ir FILE NAME --flow` and `flow_map`. The [instruction guide](numeric-ir.md) explains source locations, input changes, executed values and first-failure reporting. For trees that converge on a single return, the layout places each input one layer before its sole consumer. A late input therefore connects directly without crossing an unrelated intermediate node.
