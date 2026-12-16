# Metadata matching

`viz_runtime::matching::match_data` accepts a JSON object with `left` and `right`
arrays (or GeoJSON `FeatureCollection`s). It returns `rows`, `matched`,
`unmatched`, `ambiguous`, and `unused_right`. Row indices refer to the original
input order. Ambiguous rows have `right: null` and `right_candidates` indices;
the implementation never chooses one candidate arbitrarily. Missing keys do
not match. Key paths can be dotted, and a GeoJSON feature property is also
available by its property name. Records are returned intact, including nested
metadata.

Typed joins use `on: {"left":"id", "right":"code"}`. Either path can be an
array of paths for a composite key, for example `{"left":["site","year"],
"right":["station","year"]}`. JSON value types are significant.

Spherical nearest joins use `nearest: {"left":["lon","lat"],
"right":["lng","lat"],"max_m":250}` and require explicit `left_frame` and
`right_frame` objects with `body`, `frame`, `longitude`, and `units`. Supported
pairs are Earth/WGS84 and Moon/ME; directions are `east` or `west`, and units
are `degrees` or `radians`. The frame policies, direction, and units must
match on both sides. Radius constants are mean Earth sphere 6,371,008.8 m and
Moon sphere 1,737,400 m. Great-circle distance wraps longitude and naturally
handles poles. These distances are spherical metadata matching estimates, not
navigation claims. Maximum input size is 50,000 records and nearest matching
uses a 5-degree latitude/longitude bucket index (with wrap and polar query
expansion) and an exact spherical distance check. It caps examined candidate
pairs at 20,000,000 and total input at 50,000 records.
