# Visual fixture evidence

A visual requirement binds a named chart to an explicit dataset and viewport. The [synthetic station fixture](../examples/statistics/visual_fixture.json) demonstrates distinct checks for retained input rows, gaps in the projected series, and selected slots. Receipts report `scope: "finite_fixture"`, the viewport, and the CPU scene frame.

## Select in chart coordinates

A `selections` entry identifies a numeric line, area, or scatter series and a rectangle in that chart's projected x/y units. Each pair in `bounds` is a closed interval, in x then y order.

```json
{
  "series": "Signal",
  "rectangle": {"frame": "chart_xy", "bounds": [[2, 4], [20, 30]]},
  "slots": [2, 3]
}
```

The expected slots are zero-based positions in the projected series, listed in order. A gap has no position inside the rectangle. Earlier row drops or table transformations can change how input positions correspond to slots. The station example checks `retained_rows` and `gaps` independently of selection.

A selection compares coordinates in the declared chart frame. The check performs no unit or frame conversion. Pair it with `axis_units` when the chart’s declared units are part of the fixture. Screen-space brushes and linked GPU interactions require their own membership checks.

## Assert layout domains and extents

For one numeric scatter series, `fixed_domains` supplies an explicit `chart_xy` rectangle with strictly increasing bounds. The existing fixed-domain layout rejects any projected point outside the supplied domain. This lets a requirement prevent an implementation change from silently clipping a retained mark.

```json
{
  "fixed_domains": {"frame": "chart_xy", "bounds": [[0, 1], [0, 1]]},
  "axis_ranges": [{"axis": "y", "range": [0, 1]}]
}
```

A `hit_extent` entry bounds the x, y, and z coordinates of the CPU layout's hit centers. For 2D scenes the frame is `css_pixels`, with x increasing to the right, y increasing down, and z equal to zero. For spatial scenes the frame is `world_xyz`, the scene's normalized world coordinates before camera projection. An empty hit set or a mismatched frame fails the assertion.

```json
{"hit_extent": {"frame": "css_pixels", "bounds": [[0, 960], [0, 560], [0, 0]]}}
```

Hit centers provide a finite extent check. Primitive edges, clipping by a renderer, visibility after occlusion, and sampled pixels require renderer evidence. The fixture viewport and CPU scene frame stay visible in receipts so the scope is reproducible.

## Pin the fixture's data source

A `provenance` entry names and pins the embedded dataset. The [synthetic diagonal fixture](../examples/statistics/camera_fixture.json) declares `id: "synthetic.diagonal.v1"` and `origin: "synthetic"`. Use `origin: "external"` for externally obtained data. These tokens describe the source as declared by the fixture author. The digest checks the parsed row and category values in their original array order. Object key order and whitespace are normalized. JSON values such as `0.0` and `-0.0` remain distinct in the serialized identity, even when layout places both at the same coordinate.

Copy `visual_evidence[NAME].dataset_hash` from a successful check of the dataset into `provenance.dataset_hash` when pinning it. The digest is SHA-256 of the serialized tuple `["visual-dataset-1", rows, categories]` using the repository's JSON serializer. Changing a row, its position, or a supplied category requires updating the pin in a requirements revision. A fixture stores its own inputs and evidence records the declared ID, origin and digest.

## Assert CPU camera hit bounds

In a spatial chart, `camera_hit_extent` applies an explicit row-major `world_to_clip` matrix to each CPU scene hit center as a column vector `[x, y, z, 1]`. It divides by positive, finite clip `w` and checks the divided coordinates in the `webgpu_ndc` frame. Each closed bounds interval must lie inside x and y in [-1, 1], or z in [0, 1]. The [camera fixture](../examples/statistics/camera_fixture.json) pins a narrow horizontal interval and uses an explicit z transformation from the scene's normalized world frame.

An empty or non-spatial scene, a numerically singular camera matrix, a nonpositive clip `w`, or a hit center outside the asserted bounds fails. The receipt names the camera frame and retains the deterministic fixture scope. The matrix is declared by the fixture. Confirming a renderer's active camera, primitive clipping, occlusion or pixel output takes separate renderer evidence.

## Compare local preview PNGs

The native image comparator takes two already captured static RGB8 or RGBA8 PNGs of equal size, each up to 4096 pixels per side, 4,194,304 total pixels and 20 MiB encoded. Supply the same named capture profile for both images. The profile can identify a renderer, palette, device pixel ratio, viewport and other capture settings. The caller supplies that identity. An optional `baseline_sha256` pins the exact baseline PNG bytes.

Each pixel counts once when any decoded channel differs by more than `channel_tolerance`. RGB receives an opaque alpha channel. The comparator uses raw channel samples and performs no color-profile conversion, transfer-function conversion or background compositing. The declared profile identifies the capture settings supplied by the caller. A comparison passes when its count is within `max_different_pixels`. Its report includes the greatest channel delta, both file digests, the capture profile and `scope: "local_renderer_preview"`. Decode errors, dimension changes and stale baseline pins return `E_IMAGE`.

Use the local report with its capture settings. Pixel comparison runs independently of the store's fixture checks and evidence cache.

```sh
viz compare-png baseline.png candidate.png comparison.json
```

```json
{
  "baseline_profile": "canvas2d-coast-960x560-dpr1-v1",
  "candidate_profile": "canvas2d-coast-960x560-dpr1-v1",
  "channel_tolerance": 2,
  "max_different_pixels": 0
}
```

## Review a pinned fixture in Studio

`viz --db PROJECT studio-db CHART DATA` includes `fixture_review_json` when that chart has visual fixtures. The packet contains the supported assertions for fixtures whose JSON rows and categories match the exact selected Studio input. It carries the named fixture and its full rule ID, the chart and checker identity, and the Studio input fingerprint. Different datasets, Arrow inputs, and fixtures with only native assertions are listed as unavailable. Their expectation values and rows are omitted. The export excludes fixtures for other charts.

The portable evaluator checks exact declared axis units, retained source rows, named series counts, gap slots, point coordinates with the declared absolute tolerance, and the exact named series slots inside closed chart-space rectangles. It projects the same checked reference chart as the native fixture check. Review reports the first failed portable assertion for each fixture. Portable layout review uses the fixture’s exact viewport. It checks axis range endpoints with the declared absolute tolerance and CPU hit centers in the fixture’s declared frame. When a fixture pins fixed domains, it uses that exact chart-space rectangle, and a candidate that clips a retained mark or stops being a single numeric scatter fails the domain guard. The camera assertion projects spatial CPU hit centers through the declared matrix, requires positive clip `w`, and compares the divided coordinates against the fixture’s WebGPU NDC bounds. It does not use the live browser camera. The provenance assertion checks the named dataset ID and exact row/category digest. The origin token is an author declaration. Whole-scene data bounds, printed-label, device and other native assertions remain in the native fixture; their names appear in `native_only` for mixed fixtures. A portable pass covers the listed assertions on that dataset. Native preview and apply still enforce the complete requirements independently.

The unsigned `review_id` fingerprints the packet’s content. It detects changed values against the exported ID, but does not authenticate the packet’s author or prove that a project currently requires those checks. Forward the original JSON strings for the packet and its input to the evaluator to preserve numeric identity. Packets with layout expectations declare `viz-lang:reference-layout-fixture@1` as part of the fingerprint. Camera or provenance assertions use `viz-lang:reference-layout-fixture@2`. Older compatible packets still use their original identity. A portable evaluation can review an unpublished draft. Changing the packet has no effect on the stored requirements or the project’s publication guards.

## Review native fixtures without publishing

Run `viz --db PROJECT review-fixtures PATCH CHART` to compare one chart’s stored visual fixtures on the current project and a private candidate. The command uses each fixture’s own rows and viewport. The response names the patch’s base, the observed head, both definition IDs, and each fixture’s rule and dataset fingerprints. Each lane reports its evidence or the original diagnostic, so a valid typed edit that fails a fixture still produces a comparison. Read the top-level `status` for the verdict. A failed fixture still returns the report on stdout. A chart with no stored fixtures reports `no_fixtures`.

Fixture review accepts implementation proposals and checks typing, patch guards, and architecture before comparing the scoped fixtures. It performs no writes and runs no GPU draw. A fixture pass has the scope of those named finite checks. Use `viz preview` for the full publication gate and `viz review PATCH CHART DATA` for native draw comparison. The draw comparison uses the exact before and after snapshots from one full preview transaction.

## Change an assertion separately

Use [guarded requirement fields](requirement-review.md#discover-the-exact-guard-from-a-project) to inspect and change existing numeric expectations. The [Studio lesson](../viz/docs/studio-edits.md#changing-a-requirement) exercises a passing and a failing selection without changing chart code. The store resolves each field against the exact current definition, checker, complete set of chart rules, input dataset and named rule. A stale base, an altered field hash or a batch mixing chart and requirement edits fails before publication.
