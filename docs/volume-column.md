# Native volume column

A checked column follows one X, Y, or Z axis through a selected voxel. The
other two voxel indices stay fixed. The device reads the same resident
R32Float texture used by the volume renderer and draws the checked physical
profile without mapping samples or pixels. Position labels use Float64
sample centres in the grid's spatial units. Samples are the original
Float32 words in the declared value units. The line uses normalized
Float32 positions for drawing.

The request requires a zero-based axis (0 for X, 1 for Y, 2 for Z) and one
zero-based voxel index per dimension. An optional `viewport` defaults to
480 × 260. Both sides must be at least 128 pixels. The request can be a
JSON file or `-` for stdin. Use `plume` or `strata` for the checked
public studies, or supply an original `viz-volume@1` JSON file.

```sh
printf '%s\n' '{"axis":2,"voxel":[10,7,7]}' > target/column-request.json
viz volume-column-plan strata target/column-request.json > target/column-plan.json
jq .request target/column-plan.json > target/column-replay.json
viz volume-column strata target/column-replay.json
viz volume-column strata target/column-replay.json --inspect 7 --png target/shelf-column.png
viz volume-column strata target/column-replay.json --inspect
```

The plan checks the admitted grid, exact chart units and identity projection,
shader, viewport, and voxel bounds before any device is opened. It returns
a replay request with `expected_grid` and `expected_identity`. The
expected grid pins the admitted metadata and sample bytes. The column
identity pins the checked chart, grid, axis and two fixed voxel indices.
Choosing another sample on the same line preserves the column identity.
A changed fixed index or stale grid causes a guarded replay to fail.
`sample_sha256` identifies the original little-endian Float32 payload.

`volume-column` uploads the texture and normalized axis positions, then
submits one sample pass and one profile draw. Its receipt separates
texture ingestion and upload, axis, selector and settings bytes,
queue-complete drawing, explicit inspection, and pixel export. The memory
report includes the retained producer texture and the volume runtime's
allocated color target and uniform. No parent ray or surface pass runs.
The child uses the immutable grid value range for its vertical scale.

`--inspect INDEX` explicitly maps one original sample and the device guard
for eight bytes. `--inspect` maps four guard bytes plus four bytes per
column sample. The command compares mapped words against their original
grid bits before returning indices, physical positions, values and bits.
Without inspection, the device checks the sampled column before rendering
and the receipt records no guard readback. `--png` separately maps the
rendered RGBA pixels and reports the padded copy. Give it a new path.
The command does not overwrite an existing file.

Use `viz volume-profile` for the independent portable CPU profile.
