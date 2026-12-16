# Checked lunar catalogues

Atlas and Studio use two real lunar catalogues from the [bundled Atlas fixtures](../../docs/research/atlas-data.md). The reusable Rust and Wasm validator checks the declaration and records for each source before producing the marker index or either chart's table.

| Collection | Frame as declared | Table | Missing policy |
| --- | --- | --- | --- |
| [USGS Gazetteer IAU features](https://planetarynames.wr.usgs.gov/GIS_Downloads) | IAU/LOLA 2011; planetocentric latitude, east longitude | `lunar_features`: centre latitude in degrees and catalogue diameter in kilometres | A named feature must have a positive diameter. |
| [NASA NSSDC Apollo sites](https://nssdc.gsfc.nasa.gov/planetary/lunar/lunar_sites.html) | NASA NSSDC, planetocentric Mean Earth/Polar Axis, DE421; east longitude | `apollo_sites`: east longitude and planetocentric latitude in degrees | Landing records have no diameter. The Apollo chart uses only coordinates. |

Both charts state axis units in [lunar.viz](../examples/lunar.viz). The validator preserves latitude and signed east longitude as f64 values. It checks the Moon body label, frame and coordinate units, the Gazetteer longitude and diameter declarations, and the NASA source URL. Each Gazetteer feature keeps its original row frame, source URL, approval and quadrangle. Each Apollo landing inherits its catalogue's exact source frame and URL. Coordinates outside the declared ranges, duplicate identities, unexpected record fields and collapsed frame declarations fail validation. A same-frame comparison requires compatible catalogues.

Atlas indexes both sources for search. Its spherical overlay displays one marker source at a time, shown in **Surface marker source**. Selecting a result changes the source layer, centres the marker and shows the full reference frame and original source link. The diameter ring is a scale guide on the display sphere. Coordinates are used as supplied. The texture and marker layers have no precision registration or physical conversion.

## Links and typed tables

The reusable `viz_runtime::lunar::check_catalogues` function accepts the two JSON profiles and returns separate collections. Each table includes its chart name, column names, numeric rows, and one stable feature ID per row. USGS IDs use the source feature number, such as `usgs-380` for Aristarchus. NASA IDs use the mission number, such as `apollo-11`. The same identifiers survive changes in input ordering.

Atlas tabs accept `?feature=usgs-380#moon` or `?feature=apollo-11#moon`. The lunar toolbar opens Studio with the selected feature and the appropriate chart, for example `?feature=usgs-380#lunar_features` or `?feature=apollo-11#apollo_sites`. Studio links back to the Moon view with the same ID. Atlas removes a feature selection when leaving the Moon or resetting its view. A named lunar feature does not set the model clock. Local-file and Earth entries use their own in-page identities.

## Verification and measurement

```sh
cargo test --locked -p viz-runtime --test lunar_catalogue -- --nocapture
node viz/build.mjs
node viz/tests/atlas.mjs
```

The native check compares both tables with the original rows, independently checks known Apollo and Gazetteer values, and exercises malformed frames, units, diameters, URLs and identifiers. It also verifies both chart unit declarations. The Atlas check covers source-layer separation, desktop selection and toolbar links, mobile direct-link focus, and route clearing.

The native test records catalogue check and projection time separately from an already-checked ID lookup. The Atlas browser test records the timed Wasm validation call separately from a selection's centring, details update and frame request. These timings describe host work for this small 21-record fixture. They exclude data download, basemap initialization and presentation time.

One local debug run measured 0.475 ms for the native check and table projections and 0.0025 ms for an in-memory ID lookup. The Chromium Atlas test measured 17.0 ms through Wasm validation and reply decoding and 2.6 ms for selection through the frame request. The CPU lookup and browser interaction cover different work.
