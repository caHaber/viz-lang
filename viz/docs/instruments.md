# Flight instruments

Open `/instruments` for Coastal transect or `/instruments#basin` for Basin survey. Coastal transect samples the original synthetic altitude and instrument curves and adds an authored coastal track. Basin survey is a separate tabulated synthetic track with a closed horizontal loop, different altitude, attitude and wind data, and a local North–East–Down frame. Both demos are self-contained and ship the original research-aircraft GLB, decoded by the Rust/Wasm glTF importer.

The elapsed time slider and altitude chart set the same playhead. Height, attitude, airspeed, vertical rate, wind and the ground-track marker use the resulting time sample. Drag the model or use arrows to orbit, and pinch or use the buttons to zoom. The 3D viewport centres the model for attitude inspection. The ground track shows horizontal position at the declared local scale. Instrument handles support pointer and keyboard movement, with swaps on narrow screens.

The profile labels height in feet above the local origin and elapsed time in seconds. Its tick labels stay at the same text size as the chart narrows. The timeline slider has a 44 px touch area and announces elapsed time and height when adjusted with the keyboard.

## Checked flight charts

[Coastal flight speeds](../examples/coastal_speed.viz) compares true airspeed and wind speed in m/s across 34 authored times. Its inspector also gives height in metres above the fictional coastal origin. [Basin survey path](../examples/basin_path.viz) uses 13 authored positions as a rotatable 3D line in local ENU metres after converting from NED. Both charts use the same validated, CC0 synthetic descriptors and sample function as Instruments.

Open the corresponding Studio chart from Instruments at the current playhead. Studio selects the nearest authored mark and shows the interpolated values at the exact incoming time. Inspect a mark or use the **Flight record** slider to choose an authored instant. The **Instruments** link opens the matching scene at the selected time. The shared `t` query is elapsed seconds divided by the scene duration, from zero to one. Invalid or repeated time parameters use the default view. Local input stays in the tab, and Studio hides the time link when the checked chart or its data changes.

## Reproduce the playhead

The browser opens one checked Rust scene through Wasm and samples its compact f64 result at each playhead update. A requested climb trace adds 18 f64 samples. This avoids resending the whole timeline as JSON for every frame. An original file, a frame declaration and a chart projection have separate identities.

Use the [native study commands](../../docs/study-profiles.md) to reproduce a checked sample and chart on either route. The scene download keeps the original JSON. Keep the input private if you also export a local plan, which contains projected observations and the sampled values. Public chart links are disabled for local scenes.

## Flight scene JSON

**Download scene JSON** saves the current input in its original frame. **Open local scene JSON** accepts the documented `viz-flight-scene@1` profile. See the [coastal ENU example](../examples/aircraft/coastal.json) and the [basin NED example](../examples/aircraft/basin.json).

| Field | Contract |
| --- | --- |
| `format`, `title`, `provenance` | Version `viz-flight-scene@1`, title, source, licence, and a declared `synthetic` or `observed` provenance. The reader displays the declaration. |
| `frame` | `local_enu` with E, N, Up axes, or `local_ned` with N, E, Down axes. Give the source origin and declare `height_above_local_origin`. The display converts NED [N, E, D] to ENU [E, N, −D]. Geodetic coordinates, magnetic heading and datum transformations are outside the profile. |
| `units`, `angles` | Position in metres, elapsed time in seconds, true airspeed and wind speed in m/s, attitudes and bearings in degrees. Heading and wind-from increase clockwise from grid north. Pitch raises the nose, and positive bank lowers the right wing. |
| `geometry`, `camera`, `lighting` | Bundled `research_aircraft.glb`, authored +X forward and +Z up. The camera declares orthographic projection, initial azimuth/elevation in degrees, and display zoom. One directional key is specified in ENU with ambient and diffuse intensities. |
| `rows`, `interpolation` | 2–4,096 samples, starting at time zero, at least 0.1 s apart, within 24 h of elapsed time and 100 km in each local coordinate. Finite values, documented angle conventions and bounded speeds are required. `linear_short_arc` uses coordinate-linear samples and shortest-arc interpolation for heading and wind-from. |

Local files must be at most 1 MiB. Invalid inputs preserve the active scene and report the offending contract. The bundled fields keep even purported observed inputs in a local frame with no inferred map placement. Use the Atlas placement scene at `/atlas#placement` to inspect geometry at an explicitly declared Earth display-sphere location. The two live views link to each other.

The instruments display 1 ft = 0.3048 m and 1 kt = 1,852/3,600 m/s. The height profile and vertical rate share the interpolated Up coordinate. Vertical rate is the slope of the active segment. The 30 s rate compares height over the available window. Interpolated bearings wrap to [0°, 360°); an exact half-turn takes the negative arc. The page is a non-operational visualization.

## Rendering

The checked host descriptor gives the original model’s forward and up directions. Its body axes are forward, left and up. The renderer applies grid heading, pitch and bank to obtain a right-handed ENU pose, and uses the same pose and orthographic camera for WebGPU and Canvas 2D. The viewport centres and uniformly scales the decoded mesh for display. Original geometry and pose do not change with zoom.

The WebGPU mesh stays in a resident vertex buffer. Flat normals come from indexed face geometry, and the WGSL vertex shader applies ambient and directional diffuse terms with a world-fixed key transformed into body coordinates. The frame update writes 80 B of pose, lighting and projection uniforms. A device depth buffer resolves visibility. Canvas 2D uses the same pose and lighting calculation, with projected triangles painted in depth order. The mesh view requires no GPU readback. The lighting is geometric and diffuse. It uses a Coastal palette and does not implement glTF physically based materials.

The aircraft asset contains 198 vertices and 66 physical triangles across six material groups. The browser regression decodes it through Wasm, checks that no geometric triangle repeats across materials, and verifies that the broad wing, canopy and +X sensor use their assigned material. It also checks known ENU/NED samples, a wind bearing crossing grid north, signed attitude, the JSON round trip, rejection of an incompatible time unit, and direct Basin loading with WebGPU disabled on a phone-sized viewport.
