# Plot inputs

[iris.json](iris.json) contains the 150 rows of `bezdekIris.data` from Fisher's [Iris dataset at UCI](https://doi.org/10.24432/C56C76), distributed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The JSON fields `sepal` and `petal` are lengths and the corresponding `_width` fields are widths, all in centimetres. Species names omit the Iris prefix. The [specimen links](../docs/iris.md) use the bundled record order and preserve the original measurements when another plot shows standardized values.

The [lunar studies](../docs/lunar.md) use two [declared catalogue frames](../../docs/research/atlas-data.md). Atlas combines the display with [surface imagery](../../docs/research/planet-maps.md). The globe is spherical. The [orbital views](../docs/orbit.md) use educational trajectories. The [aircraft instruments](../docs/instruments.md) follow fictional paths in declared local frames.

The [shelf and plume](../docs/volume.md) are synthetic scalar fields. The [flow demonstrations](../docs/flow.md) integrate checked velocity functions. The ridge, station and tidal studies, the latency sample and the large generated tables are synthetic too. Review the [Arrow input profiles](../../arrow/fixtures/README.md) and [sample factories](../web/samples.js) for construction details. The [gallery index](../docs/gallery.md) associates each study with its checked definitions, applicable inputs, units, provenance notes and local commands.

From the repository root, run `node viz/serve.mjs` and open [the gallery](http://127.0.0.1:4173/examples). Use **Details** beside an example to download source and inputs. To initialize a private project from one checked closure, see the [native gallery guide](../../docs/gallery-query.md).
