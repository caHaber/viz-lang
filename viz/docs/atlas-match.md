# Across the date line

Open **Across the date line** or choose **Match** in Atlas. Two authored synthetic point sets illustrate nearest-neighbour matching in the South Pacific. Circles are observations and diamonds are reference points. Choose an observation on the globe or in the list. The map shows the selected observation’s maximum-distance ring and the checked connections. Dashed connections identify equal nearest candidates, and a hollow observation marker means no reference is within the radius. A match can connect points at 179.15° east and 179.55° west without crossing the long way around the globe.

The position fields follow OGC:CRS84 order, longitude then latitude, in decimal degrees. East-positive longitude and the WGS84 geographic frame are declared to the matcher. Distances are spherical great-circle distances using a 6,371.0088 km Earth radius. The model ignores height and ellipsoidal corrections. Each observation is considered independently. Equal closest distances within the radius remain ties.

Use arrow keys in the observation list to choose a row, or tap a circular marker. The maximum-distance slider works with keyboard or touch. **Fit study** restores the regional view. The Match tab starts with the Atlas land mask. Switch it off for satellite imagery. The other Atlas tabs return to their separately declared data and models.

**Save match request** downloads the two synthetic sets, their frames and the current radius. Pass the downloaded request to the native CLI using the command shown in Atlas, viz match dateline-match.json.

The [bundled request](../examples/atlas/data/dateline-match.json) starts at 160 km. Atlas uses the same checked CPU operation in Wasm for the results. Globe arcs and the radius ring are sampled in angular coordinates and projected into the existing Atlas camera. Tests compare the returned distances against an independent spherical formula and verify the native CLI when a paired binary is supplied.
