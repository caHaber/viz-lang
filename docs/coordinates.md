# Coordinate transforms

`viz::coordinates` uses explicit longitude/latitude degrees, positive-east
longitude, and planetocentric latitude. `SurfacePoint` tags coordinates with a
body frame: Earth WGS84, Moon mean-Earth/polar-axis, or a named custom body.
Moon data in principal-axis frames, planetographic latitude, and product
specific realizations must be transformed upstream; this module does not infer
or reconcile them. A `Length` carries meters or kilometers, and the custom
frame radius is mandatory.

The internal body sphere basis is `[sin(lon) cos(lat), -cos(lon) cos(lat),
sin(lat)]`: east, local right, local back, north/up. `spherical` multiplies
this basis by an explicitly supplied radius; outputs are in that radius's
specified unit. It deliberately does not select a radius from a body tag.
`BodyFrame::radius_km` reports reference radii (Earth 6378.137 km; Moon
1737.4 km; custom value converted to kilometers). These are spherical
visualization references, not an ellipsoidal height model.

`orthographic` centers a view on a geographic coordinate. Its x axis points
right, y points up, and depth is positive toward the viewer; points behind the
visible hemisphere return an error. `equirectangular` returns normalized
longitude and latitude in `[-1,1]` (longitude wraps at the dateline). The
north-polar `polar` projection returns normalized radial distance and has its
origin at the north pole. `web_mercator` is Earth-only and clips latitude to
±85.0511287798066 degrees; its output is normalized to the conventional
Web-Mercator world square. Great-circle arcs are spherical, use the short arc
across the antimeridian, and reject antipodal endpoints because their arc is
not unique. `cylindrical` takes longitude, radial distance, and explicit
height, returning `[radius, longitude radians, height]`. It does not infer
height from latitude.

All angular conversion inputs reject non-finite values and latitudes outside
[-90,90]. Unit-vector inversion normalizes nonzero vectors. The Earth and Moon
frame labels document source semantics; only Web Mercator currently enforces a
specific frame. This small module does not perform datum, epoch, ellipsoid,
topographic, or Moon ME/PA transformations.
