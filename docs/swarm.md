# Concurrent store integration test

`tests/swarm.rs` exercises SQLite concurrency through separate `Store` handles
and a shared temporary on-disk database. The always-on cases synchronize workers
at a barrier and check that independent chart channel edits from one base all
commit, competing writes to one channel yield one commit and one `E_STALE`, and
two disjoint source edits cannot jointly violate a law (`E_LAW`). Assertions
check final revisions and outcomes rather than thread scheduling or timing.

Run the correctness cases with:

```sh
cargo test --test swarm
```

The ignored 32-agent run reports aggregate throughput and per-submit p50/p95
latency. Run it with optimization enabled:

```sh
cargo test --release --test swarm -- --ignored --nocapture
```

The benchmark is a contention measurement, not a stable performance threshold;
its numbers depend on the host and SQLite build. Test charts are ordinary
non-kernel charts, so no external solver is needed.
