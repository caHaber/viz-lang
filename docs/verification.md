# Reviewing a viz-lang chart transform

A chart can draw a plausible curve from a handful of rows even when its helper fails on another input. viz-lang checks two separate questions. Can the helper violate its declared contract? Do these rows meet the assumptions of that contract?

## Try the latency example

The [source](../examples/statistics/latency.viz) caps a latency observation at one second. The [36 illustrative samples](../examples/statistics/latency.json) use integer milliseconds. The cap is a fixed policy choice. It limits the influence of large observations on the displayed series and hides their exact magnitude. Keep the raw values for investigating slow requests. No percentile was estimated from these data.

The helper accepts 0 through 60,000 milliseconds. It promises to preserve any value through 1,000 and return exactly 1,000 above that. A guarantee that the output merely lies between 0 and 1,000 would also permit returning zero every time.

Install [Z3](https://github.com/Z3Prover/z3/releases) on `PATH` or point `VIZ_Z3` to the executable. One local setup using a disposable Python environment is shown below. Run the commands from the repository root.

```sh
python3 -m venv target/solver
target/solver/bin/python -m pip install z3-solver==5.5.0.0
export VIZ_Z3="$PWD/target/solver/bin/z3"
"$VIZ_Z3" -version
cargo build --locked -p viz-lang
source_file=examples/statistics/latency.viz
data_file=examples/statistics/latency.json
target/debug/viz check "$source_file"
target/debug/viz prove "$source_file" capped_ms
target/debug/viz plot "$source_file" latency "$data_file"
```

Look for `proofs.proved.capped_ms` and `series[0].plotted` in the plot summary. The first records proof of the integer transform. The second counts 36 projected observations. At sample 8, the recorded 1,870 milliseconds display as 1,000. The following two commands expose the distinction between proving a function and validating the data.

```sh
printf '[[8,1870]]' | target/debug/viz plot "$source_file" latency - --json-chart
printf '[[8,-1]]'   | target/debug/viz plot "$source_file" latency -
```

The first returns the bound chart with a point at `[8,1000,0]`. The second intentionally exits with `E_REQUIRES` at row 0. The proof only promises behavior for admitted inputs. The chart still checks its inputs as it runs.

## Which definitions need a proof?

viz-lang traverses the resolved dependencies of every chart in the source or candidate snapshot. That includes calls in coordinates, guards, preconditions and postconditions. It follows calls through helpers even when those helpers return floating-point values. The native acceptance rule covers every reachable pure `fn` or `spec fn` returning `i64` whose parameters are all `i64` or `bool`. Each such definition must pass on its own declared domain, even if a particular chart filter only invokes it on a narrower subset.

| Evidence | What the result establishes |
| --- | --- |
| `proofs.proved` | For each listed integer helper, the SMT model has at least one admissible input and no counterexample to safe evaluation or its postconditions. With zero postconditions, only the safety and nonempty-domain claims apply. |
| `proofs.checked_only` | Reachable named helpers outside the automatic proof rule passed ordinary checks. They have no independent automatic proof. |
| `laws` | The interpreter checked every combination in each declared finite domain, or reused matching successful evidence. |
| Plot geometry | The supplied rows projected and reached layout at the reported viewport size. Floating-point calculations, conversions, aggregation, frame rendering and GPU execution are outside the scalar proof. |

The native gate runs during `viz check`, `viz plot`, `viz emit`, Cargo generation through `viz_lang_compiler::build`, `viz verify`, and store initialization, preview, import and application. Stored execution via `eval` and `plot-db` also checks the current evidence. The plot summary lists only dependencies of the selected chart. The whole source must still pass acceptance. A file without an eligible chart dependency needs no solver for ordinary checks. `viz prove FILE NAME` independently requests proof for one pure scalar function, including a boolean-returning function.

The standalone browser uses WebAssembly for exploration. It does not start Z3 or certify native publication. Embedders using `viz_lang_compiler::verify` directly get types and bounded laws. Native callers requiring the same acceptance policy should also call `prove::chart_gate(&program, &report.facts, &())` on that verified program, or use the native compiler entry point.

## Read the two solver queries

```sh
target/debug/viz smt "$source_file" capped_ms | "$VIZ_Z3" -in -smt2
```

The expected answers are `sat` then `unsat`.

1. The first query asks whether any input can evaluate all preconditions safely and satisfy them. An impossible domain fails with `E_VACUOUS`.
2. The second asks whether evaluating the preconditions can trap or whether any admissible input can trap, violate a callee contract or fail a postcondition. A satisfying witness yields `E_COUNTEREXAMPLE`, with arguments and an attempted replay through the interpreter.

The [translator](../compiler/src/prove.rs) uses mathematical integers with explicit signed 64-bit bounds. It guards intermediate arithmetic, including unary negation, division by zero and the minimum integer divided or reduced modulo −1. Division truncates toward zero. It tracks which branch runs, short-circuit conditions, ordered clauses and nested calls. These checks matter because [SMT integer operations](https://microsoft.github.io/z3guide/docs/theories/Arithmetic/) do not automatically reproduce Rust traps.

An eligible function whose implementation or contracts leave the integer and boolean model fails with `E_PROOF_SUBSET`. An inconclusive solver result, exhausted translation budget or unavailable solver also prevents acceptance. The model and solver remain trusted components. The result does not establish equivalence of machine code with this model, validate a business rule or prove inline chart expressions in isolation.

## See an edit rejected

```sh
db="$(mktemp -d)/latency.sqlite"
target/debug/viz --db "$db" init "$source_file"
target/debug/viz --db "$db" plot-db latency "$data_file"
target/debug/viz --db "$db" preview - <<'PATCH'
{"base":1,"bodies":{"capped_ms":"if ms > 1000 { 999 } else { ms }"}}
PATCH
target/debug/viz --db "$db" history
target/debug/viz --db "$db" verify
```

The preview intentionally fails. The new implementation stays within the numeric bounds but breaks the exact cap. The history still has one revision. The final command checks it again without trusting cached proofs.

Committed successes use a key derived from the checker fingerprint, model source, Z3 version, SMT query and transitive definition identity. A change to any of these inputs requires new evidence. Even a cache hit requires an identified solver version. Preview and read commands never publish proof rows. Failed transactions leave both the accepted revision and its evidence intact. The local SQLite store and the selected Z3 executable must be trusted.

Run the proof tests with the same solver environment. The tests that invoke Z3 are opt-in.

```sh
cargo test --locked -p viz-lang --test proof --test proof_gate -- --include-ignored
```
