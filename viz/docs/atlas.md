# Planetary atlas

[Earth](https://cahaber.github.io/viz-lang/viz-lang-Atlas.html#earth) · [Moon](https://cahaber.github.io/viz-lang/viz-lang-Atlas.html#moon) · [Lunar orbit](https://cahaber.github.io/viz-lang/viz-lang-Atlas.html#orbit) · [Illustrated launch](https://cahaber.github.io/viz-lang/viz-lang-Atlas.html#launch)

The standalone page bundles the compiler, map textures, named places and a checked [orbit example](../examples/atlas/orbits.viz). The scene is rendered locally. It does not use a network tile service or a live ephemeris.

## Explore

- On a globe, drag to place a surface point under the pointer. Wheel, double-click or pinch around that point. Switch between an orthographic globe and a plate carrée map. The flat map pans through the date line and clamps at the poles.
- Use **Grid** for adaptive graticules and **Land mask** to substitute Natural Earth geometry for Blue Marble. Use **N** to bring north up, **Home** to fit, **F** to expand and **Esc** to leave the expanded view. The arrow and plus/minus keys move and scale a focused chart.
- Search the field index with **/**. A selection resolves the matching record and centres its coordinates. A dashed circle on selected craters illustrates the catalogue diameter on the reference sphere. It does not trace an observed crater boundary.
- In Orbit and Launch, drag to rotate the perspective camera. Shift-drag, right-drag or use two fingers to move the target in the viewing plane. Scroll to change distance. The camera picks the visible surface under the pointer for zooming. Follow a moving target and scrub the linked profile or use the time slider.
- In Orbit, the initial body radii are 12 times their physical radii for legibility. The distances are unchanged. **True scale** uses physical radii. The launch uses an enlarged vehicle symbol over an Earth with physical radius. Its ascent is a synthetic interpolation followed by a circular motion example.

## Coordinates and provenance

Earth place coordinates use WGS 84, east-positive longitude and degrees. The display uses a sphere of radius 6,371 km. Lunar gazetteer records retain IAU/LOLA 2011 planetocentric latitude and east longitude. Apollo sites retain the NASA Mean Earth/Polar Axis reference with DE421. The two lunar sources are drawn on the same approximate display sphere with their source frames labeled. The atlas does not apply a precision frame conversion. The [matching API](data-matching.md) uses explicit frame policies.

The lunar orbit is an idealized Kepler ellipse sampled from a perigee origin, with one phase marker at the current model time. The renderer uses simplified illumination and spin. The selected time has no civil epoch. See the [orbital model](orbit.md), [NASA imagery and attribution](../../docs/research/planet-maps.md) and [USGS, Natural Earth and landing records](../../docs/research/atlas-data.md).

## Implementation and checks

- [orbits.viz](../examples/atlas/orbits.viz) defines the scalar height kernel, timeline charts and the 3D path. The Wasm runtime evaluates the scalar kernel and binds the chart rows. The Rust orbit helper supplies the coordinates and velocity.
- [planet.wgsl](../../compiler/src/planet.wgsl) intersects camera rays with the spheres, computes texture coordinates and samples the maps. [planets.js](../web/planets.js) uploads textures once, builds filtered mip levels and updates a 160-byte camera uniform. The labels, trails and linked timeline are lightweight host-side overlays. A reduced-resolution CPU path samples the same map textures if WebGPU is unavailable.
- [navigation.js](../web/navigation.js) holds the camera and gestures. [space.js](../web/space.js) links body positions, time and the profile. Inspect the live page with `window.vizAtlas`. For example, `vizAtlas.focus("Aristarchus")` selects that marker on the Moon.
- Run `node viz/build.mjs`, `node viz/tests/navigation.mjs` and `node viz/tests/atlas.mjs`. The browser test includes a real touch sequence through Chrome's input API, metadata lookups, projection switching, orbital scrubbing, scale selection and forced software rendering.
