# Follow an Iris specimen

Choose a specimen in Petal dimensions, Iris morphology, Iris scores, Sepals and petals, or Compare. The plots use the ordered Fisher’s Iris table bundled from the UCI Machine Learning Repository (CC BY 4.0). Keys such as `Iris-051` are assigned by the one-based position in that table. The key identifies that record within this bundle. Measurements may repeat across different records.

On a plot, arrow keys inspect a mark. Use Shift with the arrows in the 3D plot, then press Enter to keep the inspected specimen. You can also tap a mark or choose a specimen by key. The study links include the key and a fingerprint of the bundled measurements and their order. A hand-typed `?specimen=Iris-051` opens that row in the current bundle. Back and reload preserve the specimen. Comparison links the original key even though the right table is reversed.

The checked projections preserve source order and leave an empty slot in each species series for rows outside that species. A study exposes links only when every stock row has exactly one materialized plotted observation. Iris scores reports standard deviations from the full dataset’s mean. The other eligible plots show centimetres. The specimen strip reports the original measurements in centimetres in every view.

In [Petal range](https://cahaber.github.io/viz-lang/viz-lang-Studio.html?specimen=Iris-025#extrema), each interval represents one species. Choose a flower to see its measurements and that species’ range. Tap the upper or lower half of an interval, or use **Longest** and **Shortest**. Repeat to visit every tied flower. For example, Iris-025 and Iris-045 both have a 1.9 cm petal. The [range check](../../docs/extrema.md) compares the displayed endpoints, group sizes and labels against the public measurements before enabling the links.

Other summary charts, filtered legends, draft edits and private files cannot publish a specimen link. Invalid and repeated query values, including fingerprints from a different table, are cleared. Selecting several specimens in Compare clears the single-specimen link. Restoring a stock example makes its specimen picker available again.
