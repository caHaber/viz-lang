# Planetary atlas

[Earth](https://cahaber.github.io/viz-lang/viz-lang-Atlas.html#earth) · [Moon](https://cahaber.github.io/viz-lang/viz-lang-Atlas.html#moon) · [Lunar orbit](https://cahaber.github.io/viz-lang/viz-lang-Atlas.html#orbit) · [Illustrated launch](https://cahaber.github.io/viz-lang/viz-lang-Atlas.html#launch) · [Placed aircraft](https://cahaber.github.io/viz-lang/viz-lang-Atlas.html#placement)

The standalone page bundles the compiler, map textures, named places and a checked [orbit example](../examples/atlas/orbits.viz). The scene is rendered locally. It does not use a network tile service or a live ephemeris.

## Explore

- On a globe, drag to place a surface point under the pointer. Wheel, double-click or pinch around that point. Switch between an orthographic globe and a plate carrée map. The flat map pans through the date line and clamps at the poles.
- Use **Grid** for adaptive graticules and **Land mask** to substitute Natural Earth geometry for Blue Marble. Use **N** to bring north up, **Home** to fit, **F** to expand and **Esc** to leave the expanded view. The arrow and plus/minus keys move and scale a focused chart.
- Search the field index with **/**. A selection resolves the matching record and centres its coordinates. A dashed circle on selected craters illustrates the catalogue diameter on the reference sphere. It does not trace an observed crater boundary.
- In Orbit and Launch, drag to rotate the perspective camera. Shift-drag, right-drag or use two fingers to move the target in the viewing plane. Scroll to change distance. The camera picks the visible surface under the pointer for zooming. Follow a moving target and scrub the linked profile or use the time slider.
- In Orbit, the initial body radii are 12 times their physical radii for legibility. The distances are unchanged. **True scale** uses physical radii. The launch uses an enlarged vehicle symbol over an Earth with physical radius. Its ascent is a synthetic interpolation followed by a circular motion example.

## Coordinates and provenance

Earth place coordinates use WGS 84, east-positive longitude and degrees. The display uses a sphere of radius 6,371 km. Lunar gazetteer records retain IAU/LOLA 2011 planetocentric latitude and east longitude. Apollo sites retain the NASA Mean Earth/Polar Axis reference with DE421. The Moon index searches both sources and displays one marker layer at a time on the approximate display sphere. The active frame remains labelled in the field index and the record shows its exact frame and source. See the [checked lunar catalogues](lunar.md) and the [matching API](data-matching.md) for their frame policies.

The lunar orbit is an idealized Kepler ellipse sampled from a perigee origin, with one phase marker at the current model time. The renderer uses simplified illumination and spin. The selected time has no civil epoch. See the [orbital model](orbit.md), [NASA imagery and attribution](../../docs/research/planet-maps.md) and [USGS, Natural Earth and landing records](../../docs/research/atlas-data.md).

## Local scenes

Open **Local data** to load GeoJSON Point and MultiPoint coordinates in longitude-first CRS84. Atlas checks the declared frame, decimal-degree units and bounds, then computes an antimeridian-aware extent from the points. The optional ellipsoidal height remains available in the record details. Marker placement uses the spherical display. The training scene is fictional, and contributed files carry their supplied provenance or an unspecified label. **Save scene** exports the checked points and metadata as GeoJSON. [RFC 7946, §4](https://www.rfc-editor.org/rfc/rfc7946.html#section-4)

**Placed glTF model** opens an embedded GLB and a [placement manifest](../examples/atlas/data/placement.json). Choose both files together, or choose a single portable placement JSON exported from Atlas. The bundled aircraft is an original model placed at a fictional height and heading above the Pacific. The schema defines the Earth display sphere, an east-positive spherical origin, height in metres above that sphere, metres per model unit, model basis and clockwise heading from true north. The model basis and heading resolve to a right-handed east, north and up tangent frame. Atlas accepts the standard glTF basis and the aircraft generator's authored +X-forward, +Z-up basis. [glTF 2.0 coordinate system and units](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html#coordinate-system-and-units) · [Aircraft generator](../examples/aircraft/generate.py)

The reference surface has a radius of 6,371 km. Its imagery supplies colour. The current placement schema supports heights above that sphere. Terrain heights, geoid heights and ellipsoidal heights require a conversion before import. The flat map shows the surface location of the anchor. The globe draws the geometry on a Canvas overlay over either basemap renderer, rejecting triangles whose vertices are occluded by the sphere. This conservative test can clip an otherwise visible part of a triangle near the limb.

**Object display scale** changes the geometry size around the anchor. It leaves the anchor coordinates, physical height, declared metres per unit and heading intact. Very small physical models can be smaller than a pixel at Atlas zoom levels. The embedded synthetic example starts at 10,000× for inspection. Portable placement exports retain the original GLB bytes and record the display setting separately. Atlas supports up to 4 MiB of static, untextured GLB geometry and checks decoded limits of 32,768 vertices and 8,192 triangles.

At close placement zoom on the Canvas globe, bilinear sampling smooths the existing Earth photo. It uses the same 8 MiB photo buffer and adds no source detail. The focused placement label leaves room for the visible model. `bench/atlas-placement.mjs` compares a pair of standalone Atlas files with matching inputs. It checks overview pixels, close-up discontinuities, model placement and photo allocation before timing warmed Canvas basemap draws. Set `VIZ_ATLAS_PLACEMENT_VERIFY=1` to run the checks alone.

## Implementation and checks

- [orbits.viz](../examples/atlas/orbits.viz) defines the scalar height kernel, timeline charts and the 3D path. The Wasm runtime evaluates the scalar kernel and binds the chart rows. The Rust orbit helper supplies the coordinates and velocity.
- [planet.wgsl](../../compiler/src/planet.wgsl) intersects camera rays with the spheres, computes texture coordinates and samples the maps. [planets.js](../web/planets.js) uploads textures once, builds filtered mip levels and updates a 160-byte camera uniform. The labels, trails and linked timeline are lightweight host-side overlays. A reduced-resolution CPU path samples the same map sources if WebGPU is unavailable.
- [navigation.js](../web/navigation.js) holds the camera and gestures. [space.js](../web/space.js) links body positions, time and the profile. Inspect the live page with `window.vizAtlas`. For example, `vizAtlas.focus("Aristarchus")` selects that marker on the Moon.
- Run `node viz/build.mjs`, `node viz/tests/navigation.mjs`, `node viz/tests/atlas.mjs` and `node viz/tests/placement.mjs`. The browser test includes a real touch sequence through Chrome's input API, metadata lookups, projection switching, orbital scrubbing, scale selection and forced software rendering.
- Placement checks cover the two right-handed bases, heading, height and scale, sphere occlusion, texture and datum rejection, the actual embedded GLB, and local export/reload on the WebGPU and mobile software basemaps.

The gallery’s Across the Pacific link opens `/atlas#local` with the bundled training points already visible. `/atlas#placement` opens the bundled aircraft and links to its Instruments view. Loading a user GeoJSON or placement file changes the URL to `#local-file`. This route can reuse a file opened earlier in the same tab. In a fresh tab it opens the file controls and asks for the original input. Use **Save scene** or **Save placement** for data transfer.

### Coastline detail

WebGPU uses the land mask texture's own width to choose its mip level. On the CPU, the first Land mask view rasterizes a 2,048 × 1,024 overview. If the projected equatorial span exceeds 2,048 pixels in the software raster, an embedded worker prepares a 4,096 × 2,048 mask while the overview stays visible. Atlas repaints with bilinear sampling once detail arrives. Longitude wraps across the date line and latitude clamps at the poles. The worker runs from the bundled page on disk, too. Browsers that block the worker continue to display the overview.

Each mask stores one byte per texel for land and outline coverage, with two 4-bit weights. The CPU retains 2 MiB for the overview and another 8 MiB after detail arrives. Rasterization and strip-wise Canvas pixel extraction run once per level. Camera movement reuses the indexed masks, and the worker transfers ownership of the detailed buffer. The added detail smooths the display of the existing Natural Earth geometry.

A paired Canvas check isolated the coastline change with the same Wasm and assets at 1,280 × 840. It alternated each renderer over three fresh pages and collected 15 warmed base frames per view. Opening Earth with imagery performed zero coastline polygon fills, down from 127. Both versions in that check mounted both photos. The whole-page timings were noisy on the test host. Warmed base-frame medians were 80 → 116 ms in Match and 48 → 59 ms in Earth overview, with p95s of 107 → 207 ms and 74 → 89 ms respectively. These timings include Canvas submission and exclude the marker overlay and browser presentation.

### Map preparation on entry

Earth and the local scenes prepare Blue Marble. Moon prepares lunar imagery. Orbit and Launch use both maps. The date-line study starts with the Natural Earth mask and loads Blue Marble only when requested. All source assets remain embedded for standalone use. Camera movement and revisiting a loaded view reuse its prepared assets. If an image is still loading, Atlas displays the current view's loading status and keeps the navigation available. An earlier load finishing after the user switches views does not change the active route.

Inspect `vizAtlas.renderer.materials()` for preparation counts, state, raster size and logical bytes. Canvas retains a bounded 2,048 × 1,024 photographic sample for each loaded photo. WebGPU reports logical RGBA8 mip bytes for each loaded map. Its unused bindings share one four-byte placeholder. These byte counts exclude driver overhead, temporary decoding buffers and the browser's memory for the embedded HTML. The high-detail Canvas coastline mask is reported separately.

Run `node viz/tests/atlas-startup.mjs` to check direct routes, cached revisits and recovery from a delayed or failed image. Set `VIZ_ATLAS_STARTUP_GPU=1` to also exercise the texture path. Run `node bench/atlas-startup.mjs BEFORE.html AFTER.html` with frozen standalone Atlas pages to compare first usable frames and warm transitions. The benchmark requires byte-identical Wasm and source maps in both files and alternates the order across three fresh pages for each route. It records CPU photo extraction or GPU texture sizes separately from frame timings.

The paired Canvas run used Chromium at 1,280 × 840, the same embedded Wasm and assets, and three pairs per route. Cold time includes document and Wasm setup through the first usable map. Warm time starts at the view switch and ends after its first CPU map paint. For three observations, the nearest-rank p95 is the largest observed value.

| View | Before median / p95 (ms) | After median / p95 (ms) | Photographic snapshots after first paint |
| --- | ---: | ---: | --- |
| Earth direct | 1,182 / 1,211 | 1,153 / 1,213 | 16 → 8 MiB |
| Moon direct | 1,217 / 1,299 | 931 / 959 | 16 → 8 MiB |
| Match direct | 1,339 / 1,357 | 942 / 1,005 | 16 → 0 MiB |
| Orbit direct | 1,197 / 1,315 | 1,308 / 1,326 | 16 MiB in both |
| Earth to first Moon | 110 / 127 | 137 / 165 | 16 MiB after the transition in both |
| Moon to cached Earth | 107 / 127 | 109 / 128 | 16 MiB in both |

Match's first paint uses the 2 MiB land overview. The 8 MiB detail mask arrives separately. This run showed the largest startup gains when opening Moon and Match directly. Loading Moon for the first time from Earth took longer because that work moved out of startup. Orbit still needs both photos and was slower in this run. A cached Earth return was similar across both versions.
