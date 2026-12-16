# Faceted lines and uncertainty bands

[Faceted bands](../viz/examples/faceted_bands.viz) groups a sensor trace by its typed station label. Each panel shows the estimate and an interval supplied with the same observation.

```viz
pub chart faceted_bands(station: String, sample: f64, estimate: f64, lower: f64, upper: f64) {
    missing gap;
    axes "Sample", "Signal";
    units "sample", "mV";
    facet by(station);
    uncertainty(lower, upper);
    line(sample, estimate) as "Estimate";
}
```

Use `facet by(column);` with a declared `String` input column. Facets are limited to four groups and ordered by their first retained observation. Panels use the same numeric x and y domains and axis units. At widths of 560 CSS px and above, up to two panels share a row. At smaller widths, panels stack. A view must provide at least 240 CSS px per panel row.

A retained row needs a named facet even if its mark is a gap. Under `missing gap`, a row with a null facet value fails with `E_FACET`. Under `missing drop`, ingestion may discard the row. Names must contain a non-whitespace character and at most 120 bytes. A numeric null used by the mark or band creates a gap under `missing gap`; a mark guard also creates a gap. A group keeps its panel and its retained gap slots even when a mark is absent. Layout needs at least one visible point across the chart.

Use `uncertainty(lower, upper);` with two expressions in the same scope as the line. Every visible point must have finite bounds ordered as lower ≤ center ≤ upper. Projected x must be nondecreasing within each line. The band shares the center line's domain, extends the y extent to contain its bounds, and respects the same gaps. Bounds are expressed in the declared vertical axis unit. Their source and statistical interpretation belong to the chart author. For example, a summary line can use two grouped quantiles as descriptive bounds around a median.

Both clauses require one CPU reference line. Facets require a numeric x axis and original rows, so sampling, grouped summaries and supplied category labels are outside their scope. An unsampled band can use summary outputs, including a categorical `group_index` x coordinate. For a single numeric line over original rows, [sampling](sampling.md) can retain the band and line together, including their distinct extrema and original source rows. Linked views and explicit device requirements are outside the layer policies. The ordinary 50,000 row-series bound applies without sampling.

Run `viz plot viz/examples/faceted_bands.viz faceted_bands DATA --json-chart` to inspect the bound chart. Each `facets` entry contains its label, `slots` pointing into the projected series, and zero-based `source_rows` pointing into the original input. The optional `uncertainty` array aligns with the resulting series, after sampling when enabled, and stores bounds or a null gap. The visual graph records CPU placement, shared domains, and the interval guard. These records describe checked declarations, bound data, and scene semantics.
