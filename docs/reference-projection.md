# Reference projection of direct columns

The reference evaluator resolves direct f64 coordinate names once and projects from a reusable row buffer. It still validates every non-null column in input order, including columns that no mark uses. Empty rows produce gaps in every series. A missing coordinate ends that mark and consumes the same evaluation budget as the corresponding interpreter lookup. Expressions, guards, grouped charts, uncertainty and ambiguous column declarations use the general interpreter.

The native comparison uses separate release executables built from one frozen compiler source tree. Only the evaluator differs. Each workload uses a prebuilt table of 131,072 rows, and the measurement covers projection and output construction. Parsing, verification, table construction, and output disposal occur outside timed samples. Both executables compare every output coordinate's f64 bits against a separately calculated expectation.

The fixture assigns row `i` coordinates `x = (i % 512) / 8 - 31`, `y = (i / 512) / 8 - 17` with integer division for the row index, and `z = (i % 127) / 2`. Every seventeenth row uses negative zero for Z. The gapped line passes those rows as empty and sets Y null every nineteenth remaining row. The comparison covers an X/Y scatter, a three-series scatter with X/Y, X/Z and Z/Y, an X/Y/Z surface, the gapped line and an expression scatter using X + 1 and Y − Z.

The comparison ran on an arm64 Cortex-A76 host pinned to CPU 2 on December 16, 2026. After two warm-ups per process, three rounds alternated executable order and collected eight timed samples per executable and workload in each round. Each pair started at or below 79 °C. The host sampled at 2.4 GHz and ended at 81.5 °C with no active throttle flag. An exploratory run that hit the soft temperature limit had wider tails, including for the expression fallback.

| Workload | Baseline p50 / p95 (ms) | Direct path p50 / p95 (ms) |
| --- | ---: | ---: |
| Scatter | 28.83 / 29.51 | 5.17 / 5.37 |
| Three-series scatter | 45.64 / 46.19 | 8.15 / 8.62 |
| Surface | 32.59 / 34.65 | 5.20 / 5.42 |
| Gapped line | 28.24 / 28.45 | 5.12 / 5.47 |
| Expression scatter | 44.60 / 44.74 | 43.25 / 43.37 |

Eligible workloads improved 5.5–6.3× at p50. The candidate pays a declaration check before falling back to the interpreter. The expression result measures that combined path for one workload. The direct path still pays for column validation, row-buffer updates and output allocation. These timings cover native CPU projection on prebuilt input, so they describe neither input ingestion nor chart rendering.
