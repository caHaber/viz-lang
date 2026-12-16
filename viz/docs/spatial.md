# Read signed 3D bars

Open **Signed products** or **Radial pulse** in Studio. In Coastal, orange marks values above zero and navy marks values below it. A neutral outline marks the zero plane, and observations exactly at zero get a neutral cap. The legend names all three encodings in Studio and in exported PNGs.

Rotate with the arrow keys and inspect observations with Shift and an arrow key. A tap or click on a bar cap selects it. The readout gives the signed value with the chart's axis label and any declared unit. The checked layout supplies coordinates, hit indices and colors to the WebGPU view.

The sign encoding applies to a single `bar3d` series with both strictly positive and strictly negative observations. Single-sign data and grouped charts use their original series colors. The zero plane marks the same numerical baseline for every bar.
