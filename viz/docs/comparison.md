# Compare measurements by key

Open [Compare plots](http://127.0.0.1:4173/studio#compare) in a local gallery. Studio assigns local specimen IDs to Fisher’s Iris measurements and reverses the petal table. A click, drag or keyboard selection in either chart highlights matching observations in both. Shared X and Y can be switched independently. The species controls filter both panels without refitting the scales. When four or fewer categories are present the panels also share category colors. Inspect a mark to read its exact paired values and declared units.

Use the arrow keys to inspect, Enter to select and Space to add or remove a key. Touch users can tap a point or turn on **Brush** to drag. **Save selected observations** writes a JSON selection with source chart and dataset identities. Escape closes the comparison.

On phones, paired readings appear above the stacked plots. Open **Study options and filters** to switch studies, adjust scales, filter species or enable touch brushing.

## Data contract

Use [paired.viz](../examples/paired.viz) and the small [synthetic input](../examples/paired.json) to run the same checked comparison without drawing.

```sh
target/debug/viz compare viz/examples/paired.viz viz/examples/paired.json
```

The two sides each name an ungrouped reference scatter chart, a key column, optional category column and independent object rows. A category column must be supplied on both sides or neither. Keys and category labels are nonempty strings of at most 256 UTF-8 bytes. Keys must be unique within each input, including dropped records. Matching plotted keys must agree on category. The example reports two matched keys, no left-only keys and one right-only key because specimen C has no sepal length. Keys are local identifiers. Their meaning and comparability are the dataset author's responsibility.

The `shared` pair selects X and Y scale sharing. Each chart declares `axes` and `units`. Shared axes require identical unit tokens and use the union of observed extents. Padding and constant domains are handled before layout. There is no implicit conversion. Each result carries `keys`, `groups`, source row numbers in `retained`, and the opposite series index or null in `peer`. Dropping or filtering a row cannot transfer its selection to an adjacent observation.

The comparison runs on materialized f64 reference projections with up to 50,000 input records in total. The checked projection and layout run in Wasm, and both plots require WebGPU for drawing. A missing device produces an explicit error in each plot while checked keys, units and comparison metadata remain available. The view reuses the checked layout for category changes until the dataset, domain or viewport changes. Dense resident clouds use their own [linked GPU views](dense.md).

## Import a comparison

To try the example in the browser, create the following local file and open it in the Compare dialog. The file must fit within 16 MiB.

```sh
node --input-type=module <<'JS'
import {readFileSync,writeFileSync} from "node:fs"
const file=ext=>readFileSync("viz/examples/paired."+ext,"utf8")
writeFileSync("target/paired-demo.json",JSON.stringify({
  title:"Paired measurements",provenance:"Synthetic, in centimetres.",
  source:file("viz"),spec:JSON.parse(file("json"))
}))
JS
```

The equivalent browser call is `runtime.compare(source, spec)`. The compiler checks the source before matching. A failed import leaves the prior valid comparison visible.


## Review a project revision

Open a packet from `viz compare-db`, edit either chart, and use **Preview both plots**. Import another packet while the draft is open to compare revisions without replacing the original. The review lists definition, dataset, requirement, key and field identities. It also shows which imported field values changed. Matching display names alone provide no project identity.

Choose **Keep current draft** to return to the open revision, or **Open as separate file** to inspect the candidate without carrying private edits into it. If the packet is newer, its pinned inputs and requirements match and its edited definitions and field hashes are current, you can explicitly accept the candidate as this draft’s new base. Preview both plots again to enable patch export. The original revision and its private edits remain available in **Study** for the lifetime of the tab. See the [native review and publication workflow](../../docs/multiview.md).
