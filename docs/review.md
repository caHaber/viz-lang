# Native proposal review

`viz preview PATCH` and `viz apply PATCH` include a static review receipt. It
reports edited and semantically affected definitions, their signatures and
resolved dependency identities, invalidated cached evidence keys, graph
changes, and device-plan changes for charts with attached visual rules. A
proposal without an attached fixture still gets the static receipt. This path
does not start timers or a GPU device.

Use `viz review PATCH CHART DATA` when a concrete comparison is useful. The
command resolves the patch in memory and leaves the store unchanged. For each
version it measures artifact construction and native dispatch plus drawing
against the same data file. Cold timings cover the first dispatch and draw;
warm timings run three more submits on the same runtime, device, queue, and
uploaded input. Each timing waits for queue completion. The report also gives
the renderer's transfer and residency plan, upload time, pixel byte count,
adapter, artifact size, and before/after deltas. If a version cannot compile,
plan, or render, its lane says `unsupported` and includes the reason; the other
lane is still reported. Data upload and pixel readback are reported separately
from the queue-complete dispatch and draw timings.

Example:

```sh
viz --db .viz-lang/store.sqlite review proposal.json scatter fixtures/scatter.json
```

Input data accepts the same JSON and Arrow forms as `render`.
