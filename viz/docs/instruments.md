# Flight dynamics instrument playground

`viz/web/instruments.html` is an offline synthetic research flight scene. It embeds the original self-authored `viz/examples/aircraft/research_aircraft.glb`, decoded at runtime through the Rust/WebAssembly glTF importer. When WebGPU is available the imported, indexed mesh is drawn on the spatial canvas. A small local vector preview keeps the scene usable on browsers without WebGPU.

The altitude profile and playhead share one simulation parameter. Drag the line chart or move its range control to update the altitude, climb rate, speed, pitch and bank instruments. Instrument cards can be repositioned independently; **Reset view** restores their layout and the initial playhead. Drag the spatial view to orbit and scroll to zoom.

All displayed flight values are deterministic synthetic values. The coordinates are illustrative labels, and the page is not an operational or navigation tool. The page uses only local source and assets and requires no network connection.

The spatial renderer centers and scales the imported mesh from its decoded bounds, then uses a depth buffer so the aircraft's indexed surfaces occlude correctly. The timeline runs from `00:00` to the `07:42` duration shown in the header.
