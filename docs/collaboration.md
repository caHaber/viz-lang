# Collaboration benchmark

Run the driver with a prebuilt native executable. The driver creates fresh SQLite stores under `target/bench/collaboration` and removes them after the run.

```sh
python3 bench/collaboration.py --binary target/release/viz --agents 8 --samples 5 \
  --out target/bench/collaboration.json
```

Use this smaller check with a debug build.

```sh
VIZ_BENCH_TEST_BINARY=target/debug/viz python3 -m unittest discover -s bench -p test_collaboration.py
```

## Workload

The chart scenarios seed one synthetic reference chart per agent and use Studio guards from revision 1. The shared-law scenarios seed independent functions and one finite law. An untimed preview at each scenario’s common base establishes expected definition IDs and, for the law, its case count and cache status. Every timed operation is an `apply` in a fresh native process.

- **Independent.** Each agent edits a different chart's x projection. Serial and concurrent runs must accept every proposal, committing each one to the same store and rebasing independent edits from the common base.
- **Contended.** Every agent edits the same chart's x projection to a distinct expression. Both schedules must accept one proposal and reject all others as stale. The winning agent is determined by commit order.
- **Shared law, cold evidence.** Each agent sets a distinct function from zero to one. A 128-case law permits a combined sum of at most one. Each candidate passes on the common base. Exactly one publishes. The other candidates fail `E_LAW` after revalidation against the accepted winner.
- **Shared law, reused evidence.** The same body edits start from a base with the same definitions. Setup publishes and reverts each candidate separately to seed its valid law evidence. The winner must report reuse. The invalid combined evidence still fails. This store has additional history, so treat it as a different evidence workload rather than an isolated cache speedup.
- **Serial and concurrent.** Each schedule gets a fresh copy of the same seed, with identical proposals for that workload. Concurrent workers meet at a start barrier and then launch their processes. Sample pairs alternate the order of the two schedules.

Preparation, database copies, verification, subprocess JSON decoding, and the executable fingerprint run outside the measurements. Individual attempt latency includes native process launch and execution. Batch wall time includes launch scheduling and the wait for all attempts, including stale losers. The report contains raw attempt latencies and accepted revisions, batch wall time and accepted commits per second, and p50 and nearest-rank p95 for each measurement. Accepted, stale and law-failure attempt latencies have separate summaries. The report records each run’s common base and the accepted shared law’s case count, key and reuse status. Process startup, validation, SQLite admission and publication are included in per-attempt elapsed time.

## Publication checks

The driver requires contiguous committed revision numbers and checks each revision’s definition IDs against the expected changes from preview. Accepted-only replay independently checks the derived law identity and all table contents. It verifies the final head with `viz verify`. It also replays the accepted proposals in observed commit order on another fresh store and compares all persisted tables. Revision timestamps are excluded from that comparison. A forged preview fingerprint must fail with `E_PREVIEW`, and a second comparison confirms that the rejection leaves the logical database state unchanged.

The JSON report contains the executable SHA-256, operating system, architecture, logical CPU count, and Python version. Run timings on the same device and executable profile with comparable load. This protocol measures local process and store contention on a fixed synthetic graph. Effects from model inference, network coordination, GPU dispatch, or editing different graphs require separate measurements.
