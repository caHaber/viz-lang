# Checked flight data

The Instruments scenes and their Studio charts use the [Coastal transect](../examples/aircraft/coastal.json) and [Basin survey](../examples/aircraft/basin.json) profiles. Both declare synthetic, CC0-1.0 data. Coastal has 34 records in a fictional local East–North–Up frame. Basin has 13 records in a different fictional local North–East–Down frame. A declared `observed` source is preserved as supplied.

`viz_runtime::flight::check_flight_scene(raw, expected_frame)` accepts UTF-8 JSON up to 1 MiB and decodes 2 through 4,096 typed rows. It checks the `viz-flight-scene@1` format, provenance, units, attitude conventions, model axes, camera, light, row shape, and numeric ranges in the [profile contract](instruments.md#flight-scene-json). Text fields use the existing 220 UTF-16-unit bound. Unknown fields can accompany the profile and remain in the exact input returned by `raw()`. Time must begin at zero and increase by 0.1 s or more, with a 1 ns tolerance at the interval boundary. It has an upper bound of 86,400 s. Positions must remain within ±100 km on each source axis.

The original frame is available under `scene.metadata().profile.frame`. Normalized `timeline()` positions use local ENU metres above that same origin. The NED conversion is the exact permutation and sign change `[N, E, D] → [E, N, −D]`. Heading and wind-from bearing already refer to grid north in both inputs. For callers that require a known source frame, the optional `expected_frame` checks the exact axis declaration, origin string and vertical reference. Serde rejects additional fields in this constraint. Extensions in the source profile remain available through `raw()`. Geodetic placement and registration between origins require a separate operation.

## Sampling and projection

`scene.sample(elapsed)` accepts finite f64 seconds and clips finite requests to the first and last samples. It linearly interpolates ENU position, pitch, bank and speeds. Heading and wind-from bearing follow the short arc in degrees, with an exact half-turn taking the negative arc and the output in [0°, 360°). Vertical rate is the Up slope in m/s on the active segment. At an interior timestamp it uses the following segment, and at the last timestamp it uses the preceding one. At an authored timestamp the sample keeps the authored floating-point values, including signed zeros after the ENU axis conversion. Bearing zeros use positive zero. The profile decoder rounds decimal numbers directly to f64.

`scene.project(FlightProjection::CoastalSpeed)` returns the `coastal_speed` columns `elapsed`, `airspeed` and `wind` in seconds, m/s and m/s. `scene.project(FlightProjection::BasinPath)` returns the `basin_path` columns `east`, `north` and `up` in local ENU metres. Each table uses original row order and includes the authored elapsed times, declared source frame and identities. Each projection operates on one validated profile and applies to any profile conforming to the same input contract.

## Inspecting identity

The compact `metadata()` reply includes validated declarations, a normalized ENU light, the duration, row count and identities. Retrieve the timeline via `timeline()` and the exact original input via `raw()`.

- `raw_sha256` hashes the exact original UTF-8 bytes, including whitespace.
- `source_id` hashes the declared provenance and exact original frame under a versioned namespace. It identifies the declaration even if file formatting changes.
- `request_id` hashes the raw digest and optional expected-frame constraint under a separate versioned namespace. Reformatting or adding a frame constraint produces a different request.
- `sample_request_id(elapsed)` includes the exact f64 query bits before endpoint clipping. Table request identities include the chosen projection.

The native test checks both bundled datasets and their chart parameter names, point and rate parity with an independently calculated reference, table rows, original SHA-256, origin mismatch, signed zeros, bearing ties and bounds on input bytes and rows.

```sh
cargo test --locked -p viz-runtime --test flight_scene
```
