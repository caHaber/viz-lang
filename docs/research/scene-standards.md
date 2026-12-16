# Scene and coordinate standards for viz-lang

Research note, 16 December 2026. This records standards and design recommendations for a scene language intended to exchange plots, maps, positioned instruments, and 3D scenes. It makes no claim about current viz-lang support.

## Design target

Represent an object as geometry plus an explicit coordinate frame, units, transform, and visual properties. A scene should permit independent objects at arbitrary positions and orientations, with nested transforms and shared geometry. Coordinate frame identifiers and conversion provenance should survive interchange. Provide a 2D path for charts and maps and a general 3D scene path rather than making every object a chart mark.

Treat data coordinates, object-local coordinates, world coordinates, and screen coordinates as distinct frames. Never infer units, axis order, handedness, north reference, or angle direction from field names alone. Conversions should be named operations with explicit parameters and documented assumptions.

## Geographic coordinates and map geometry

The [GeoJSON RFC 7946](https://www.rfc-editor.org/rfc/rfc7946.html) fixes GeoJSON coordinates to WGS 84 longitude, latitude in decimal degrees, with optional altitude as a third ordinate. It does not provide a general per-object CRS mechanism. GeoJSON positions beyond three ordinates have unspecified semantics. Polygon exterior rings are specified counterclockwise, holes clockwise, and the first ring is the exterior. For compatibility, parsers are advised not to reject rings with opposite winding.

The axis order deserves explicit handling. GeoJSON and OGC `CRS:84` use longitude then latitude. The authority axis order of EPSG:4326 is latitude then longitude. A numeric pair without its CRS is ambiguous. Keep CRS84 and EPSG:4326 distinguishable in APIs and fixtures, even when an internal canonical representation is selected. See the [OGC WMS coordinate reference discussion](https://docs.ogc.org/is/06-042/06-042.pdf) and the [OGC Features JSON standard](https://docs.ogc.org/is/21-045r1/21-045r1.html).

Web Mercator is a projected coordinate system, not longitude and latitude in meters. Preserve its CRS identity and linear units. Specify the projection definition, axis order, datum assumptions, and valid latitude/clipping policy rather than labeling arbitrary projected values “mercator.” OGC CRS definitions and the EPSG registry are appropriate references for named projected CRSs.

RFC 7946 defines a GeoJSON line segment as Cartesian interpolation in the coordinate reference system, with dateline cutting rules. This can differ from a geodesic path on an ellipsoid or a rhumb line. A language that offers geographic interpolation should require a method such as coordinate-linear, geodesic, or rhumb-line. Projection rendering may need adaptive subdivision before projecting a segment. Test antimeridian crossing, polar locations, and projection clipping.

For local geometry, [OGC GeoPose](https://docs.ogc.org/is/21-056r11/21-056r11.html) specifies local tangent plane examples including ENU and NED. ENU names axes East, North, Up. Record its geodetic origin and reference frame, including origin height and datum. Local tangent frames are local approximations and need a stated origin and extent. ENU cannot be oriented at the poles. Distinguish ellipsoidal height from orthometric height when the source data makes that distinction.

## Lunar maps and planetary-body coordinates

GeoJSON RFC 7946 is specifically Earth geographic data using WGS 84. It is not a generic planetary coordinate format. Do not place lunar longitude and latitude in GeoJSON and label them as RFC 7946 coordinates. A viz-lang geomap can use a body-neutral geographic model, with export to GeoJSON restricted to compatible Earth data or clearly described as a nonconforming application profile.

Lunar coordinates require metadata that Earth GIS defaults cannot supply. The IAU Working Group's [2015 report](https://astropedia.astrogeology.usgs.gov/download/Docs/WGCCRE/WGCCRE2015reprint.pdf) recommends the lunar mean Earth/polar axis (ME) system for cartography. The [USGS lunar data standards](https://psdi.astrogeology.usgs.gov/moon/standards/data_standards/) describe products using a 1737.4 km reference sphere, ME orientation tied to an ephemeris, planetocentric latitude, and positive-east longitude in a stated domain. Older and specialized products may use different radii, principal-axis (PA) frames, longitude domains, latitude type, or map projections. IAU/USGS material reports that ME and PA coordinates differ by roughly a kilometer at the surface, enough to break joins if mixed.

Attach or join lunar datasets only after matching a coordinate metadata tuple: target body, body-fixed frame (ME or PA, with realization or ephemeris and epoch where relevant), latitude type (planetocentric or planetographic), longitude direction and domain, shape model or reference radius and vertical datum, coordinate units, projection definition, and source/product version. Preserve stable feature identifiers and source identifiers for joins. A longitude/latitude pair alone is not a join key. Reproject or transform explicitly when the metadata differs, and retain the transformation provenance. For non-lunar bodies, use that body's authoritative frame and shape metadata rather than reusing lunar conventions.

NASA's [PDS/USGS LOLA product documentation](https://stac.astrogeology.usgs.gov/docs/data/moon/lola/) gives a concrete example: IAU 2015 code 30100, Moon/Sphere/Ocentric, zero-centered longitude from -180 to 180 degrees, 1737.400 km sphere, ME system, and DE421 orientation. The USGS [2025 lunar grid report](https://pubs.usgs.gov/publication/tm11E1) documents lunar transverse Mercator and polar stereographic grids. These are product-specific definitions, not defaults to apply to every lunar layer.

## Heading and freely placed instruments

An instrument object should use a local frame and an explicit transform to its parent or world frame. A compass rose, gauge, or aircraft-style attitude indicator can then be positioned and rotated independently of map or plot coordinates. A rotation needs a declared axis and convention, plus a clear distinction between object orientation and displayed measurement.

For a compass-style display, define bearing convention as an explicit choice. Aviation materials commonly define direction as an angle measured clockwise from true, magnetic, or compass north. These references differ and magnetic variation changes by location and time. ICAO describes the role and variability of magnetic variation in its [magnetic variation guidance](https://www.icao.int/filebrowser/download/102641?fid=102641). This is a visualization data convention only, not an operational flight instruction. A generic angle called `heading` is underspecified. Prefer a typed value with reference north, direction of increase, range/wrapping rule, and units. Distinguish heading, track, bearing, and arbitrary screen rotation.

## 2D scenes, plots, and screen output

[SVG 2 coordinate systems](https://www.w3.org/TR/SVG/coords.html) provide a mature 2D interchange and rendering target. The initial SVG viewport has origin at top-left, positive X right, positive Y down, with user units mapped through the viewport. This differs from common mathematical and projected map frames where positive Y points north. Exporters should make the reflection or transform explicit, preserve text orientation, and avoid silently reversing polygon winding during a Y flip.

[Vega-Lite](https://vega.github.io/vega-lite/docs/) is a useful interchange and comparison point for declarative statistical charts. It has layered and multi-view composition, geographic channels, and projections, with projection semantics centered on longitude and latitude in degrees. It is a chart specification, not a general arbitrary 3D scene or coordinate-frame graph. viz-lang can target or import it for supported chart subsets while retaining a broader scene model for positioned objects.

For polygon interchange, consider [OGC Simple Feature Access](https://www.ogc.org/standard/sfa/) geometry and validity concepts alongside GeoJSON. Interchange needs to state whether polygon holes, multipart surfaces, self-intersections, and topology are preserved, normalized, or rejected. A path is not automatically a valid polygon, and triangulating a surface with holes requires topology-aware treatment.

## 3D scenes and geometry

The [Khronos glTF 2.0 specification](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html) is a practical asset interchange target. It specifies a right-handed coordinate system with +Y up, +Z forward, and -X right, linear distances in meters, angles in radians, and positive rotation counterclockwise. It supports hierarchical nodes and transforms, meshes, materials, cameras, animation, and scenes. Triangle facing and winding depend on vertex order and the determinant of the global transform. A mirror transform can therefore change front-face orientation.

Use glTF/GLB for mesh, material, camera, and animation interchange, not as the only semantic model for an interactive visualization. Keep data tables and coordinate reference metadata associated with scene nodes or linked resources. When converting, declare handedness, up axis, units, angle units, matrix convention, transform order, normal transformation, and front-face handling. Do not assume an engine’s conventions match glTF.

For large engineering or authored worlds, [OpenUSD](https://openusd.org/release/index.html) is another established 3D scene description ecosystem with composition and layer concepts. It is broad and extensible, so interoperability requires declaring the supported schema and composition subset. Avoid implying that reading a USD file means supporting every USD schema or plugin.

Topology and interpolation should be separate from rendering. Distinguish points, polylines, closed rings, surfaces, triangle meshes, and volumetric or implicit primitives. Define whether lines are straight in local Cartesian coordinates, geodesic, or sampled curves. Define normals and material behavior for generated surfaces. Require finite coordinates, valid index ranges, and a clear policy for degenerate triangles and non-manifold geometry.

## Columnar data and interchange boundaries

[Apache Arrow IPC](https://arrow.apache.org/docs/format/Columnar.html) defines language-independent columnar arrays, schemas, metadata serialization, and stream/file transport. It is suitable for exchanging large attribute tables and numeric arrays. IPC itself does not define the scene graph, geographic CRS semantics, rendering, or a complete geometry topology model. Use schema metadata or agreed extension types for coordinate frame, units, geometry encoding, and null semantics, and publish those conventions alongside the schema.

## Fixture and conformance recommendations

Build small fixtures before choosing a canonical internal convention. Give each fixture expected transformed coordinates and a rendered reference or structural assertion.

- CRS axis order: one CRS84 point and one EPSG:4326 point for the same place, with an assertion that conversion does not swap axes accidentally.
- Projection edges: Web Mercator near the equator and high latitude, antimeridian-crossing GeoJSON, a polar case, and clipping behavior.
- Surface topology: exterior plus hole, reversed rings, multipolygon, self-intersection, and a narrow feature that stresses tessellation.
- Local frame: known geodetic origin and nearby ENU points in each axis, plus documented rejection or limitation near a pole.
- Heading: zero and quarter-turn values for true north, magnetic north, and screen rotation, with clockwise/counterclockwise rendering assertions.
- 2D device conversion: SVG top-left/Y-down and a mathematical Y-up fixture, including text and polygon fill orientation.
- 3D import/export: glTF with +Y up, meter and radian values, parent-child transforms, a negative scale, indexed triangles, normals, and an animated node. Verify winding, handedness, and world positions after round trip.
- Data boundary: Arrow IPC round trip for nullable coordinates and geometry metadata, checking that schema metadata and values survive.

Conformance should report supported format versions, extensions, CRS identifiers, and intentionally unsupported geometry cases. Compare semantic values after transforms, not only serialized bytes or screenshots. Record tolerances and the coordinate frame in which each tolerance is measured.

## Source scope

These standards define interoperable formats or conventions within their stated scope. The choices above are design recommendations for a language that combines charting, geographic data, instrument-style objects, and general 3D scenes. They do not prescribe one universal internal coordinate system. viz-lang should document its own canonical conventions and conversion behavior once selected.
