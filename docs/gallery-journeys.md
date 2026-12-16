# Gallery browser journeys

The opt-in journey runs against `/examples` from the repository’s loopback server. Use the current browser bundle and published pages so the hosted routes and static links describe the same revision.

```sh
npm --prefix viz run bundle
node viz/tests/gallery-journey.mjs
```

The live journey requires a WebGPU adapter. For software testing only, configure SwiftShader in Chrome and set `VIZ_ALLOW_SOFTWARE_GPU=1` as described in the [handoff](../HANDOFF.md). It reuses one page per viewport and derives its destination list from the visible gallery’s real card links. For each destination it verifies the expected loaded data or WebGPU plot, a gallery return link and viewport fit. A separate phone pass disables the API and checks the text warning and absence of graphics in each plot area. The desktop viewport is 1,366 × 900 and the touch viewport is 390 × 844. Separate GPU-specific suites cover device computation and rendering.

The journey also follows a filtered Iris search into the comparison, selects a paired record with the keyboard, and checks that browser Back restores the search and topic. It switches Studio charts to verify draft retention and undo after Restore. It brushes the resident braid and inspects a histogram fraction, preserves an orbit instant and a lunar feature through Atlas and Studio, releases and steps Flow particles, scrubs flight data, and follows the reciprocal aircraft links. It also checks hosted flow and proof return links under a simulated Pages subpath and follows the adjacent standalone flight and Atlas pages over `file:`.

Set `VIZ_GALLERY_VIEWPORT=phone` or `desktop` to check one viewport. Set `VIZ_GALLERY_REPRESENTATIVE=1` to rerun the interaction journeys alone, `VIZ_GALLERY_TRACE=1` to print the destinations, or increase `VIZ_GALLERY_TIMEOUT` in milliseconds when running on a busy host. A single run reports the routes that failed and their last visible status.
