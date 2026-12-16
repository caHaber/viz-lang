from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import tempfile
import unittest

from collaboration import (
    BenchmarkError,
    WORK,
    ChildResult,
    Proposal,
    SHARED_LAW,
    Viz,
    benchmark,
    outcomes,
    summary,
    table_state,
    verify_bindings,
)


def reply(body, *, code=0, ms=1.0):
    output = json.dumps(body)
    return ChildResult(code, output if not code else "", output if code else "", ms)


class ProtocolTests(unittest.TestCase):
    def test_percentiles_use_sample_median_and_nearest_rank_p95(self):
        self.assertEqual(summary([3, 1, 4, 2]), {"count": 4, "p50": 2.5, "p95": 4})
        self.assertIsNone(summary([]))

    def test_contended_only_accepts_one_commit_and_stale_losers(self):
        patches = [Proposal({"base": 1}, {}), Proposal({"base": 1}, {})]
        accepted = reply({"base": 1, "committed": 2})
        stale = reply({"code": "E_STALE"}, code=1)
        attempts, commits = outcomes([stale, accepted], patches, "contended")
        self.assertEqual([attempt["status"] for attempt in attempts], ["stale", "accepted"])
        self.assertEqual(commits, [(2, patches[1])])
        with self.assertRaisesRegex(BenchmarkError, "wrong revisions"):
            outcomes([accepted, accepted], patches, "contended")
        with self.assertRaisesRegex(BenchmarkError, "unexpected independent rejection"):
            outcomes([accepted, stale], patches, "independent")
        with self.assertRaisesRegex(BenchmarkError, "E_DB"):
            outcomes([accepted, reply({"code": "E_DB"}, code=1)], patches, "contended")

    def test_shared_law_requires_an_invariant_failure_and_correct_cache_claim(self):
        law = {"key": "sample-key", "cases": 128, "reused": True}
        patches = [Proposal({"base": 5}, {}, law) for _ in range(2)]
        accepted = reply({"base": 5, "committed": 6, "laws": {SHARED_LAW: law}})
        failed = reply({"code": "E_LAW", "definition": SHARED_LAW}, code=1)
        attempts, _ = outcomes([accepted, failed], patches, "shared_law_reused")
        self.assertEqual([attempt["status"] for attempt in attempts], ["accepted", "law_failed"])
        with self.assertRaisesRegex(BenchmarkError, "E_STALE"):
            outcomes([accepted, reply({"code": "E_STALE"}, code=1)], patches, "shared_law_reused")
        uncached = dict(law, reused=False)
        wrong = reply({"base": 5, "committed": 6, "laws": {SHARED_LAW: uncached}})
        with self.assertRaisesRegex(BenchmarkError, "law evidence"):
            outcomes([wrong, failed], patches, "shared_law_reused")

    def test_binding_verification_checks_all_targets_after_each_commit(self):
        accepted = [(2, Proposal({"base": 1}, {"a": {"before": {"id": "a0"}, "after": {"id": "a1"}}}))]
        state = {"binding": [(1, "a", "a0"), (1, "b", "b0"), (2, "a", "a1"), (2, "b", "b0")]}
        verify_bindings(state, accepted)
        state["binding"][-1] = (2, "b", "b1")
        with self.assertRaisesRegex(BenchmarkError, "published definitions"):
            verify_bindings(state, accepted)

    def test_table_comparison_includes_optional_architecture_policy(self):
        WORK.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix="architecture-test-", dir=WORK) as directory:
            paths = [Path(directory) / f"{scenario}.sqlite" for scenario in ("measured", "replay")]
            for path in paths:
                with closing(sqlite3.connect(path)) as db:
                    db.executescript("""
                        CREATE TABLE architecture_policy (rev INTEGER PRIMARY KEY, policy TEXT NOT NULL);
                        INSERT INTO architecture_policy VALUES (1, '{"duplicates":"allow"}');
                    """)
            self.assertEqual(table_state(paths[0]), table_state(paths[1]))
            with closing(sqlite3.connect(paths[0])) as db, db:
                db.execute("UPDATE architecture_policy SET policy = ?", ('{"duplicates":"forbid"}',))
            self.assertNotEqual(table_state(paths[0]), table_state(paths[1]))

    @unittest.skipUnless(os.environ.get("VIZ_BENCH_TEST_BINARY"), "set VIZ_BENCH_TEST_BINARY for native smoke")
    def test_native_common_base_protocol(self):
        binary = Path(os.environ["VIZ_BENCH_TEST_BINARY"]).resolve()
        report = benchmark(Viz(binary, timeout=60), agents=2, samples=1)
        self.assertEqual(report["schema_version"], 2)
        self.assertEqual(len(report["runs"]), 8)
        self.assertNotIn(str(binary), json.dumps(report))
        for run in report["runs"]:
            independent = run["scenario"] == "independent"
            self.assertEqual(sum(a["status"] == "accepted" for a in run["attempts"]), 2 if independent else 1)
            self.assertEqual(run["verification"]["head"], run["common_base"] + (2 if independent else 1))
            if run["scenario"].startswith("shared_law_"):
                winner = next(a for a in run["attempts"] if a["status"] == "accepted")
                self.assertEqual(winner["law"]["cases"], 128)
                self.assertEqual(winner["law"]["reused"], run["scenario"] == "shared_law_reused")
                self.assertEqual(sum(a["status"] == "law_failed" for a in run["attempts"]), 1)
            self.assertEqual(run["verification"]["forged_preview"], "E_PREVIEW")
            self.assertTrue(run["verification"]["published_state_matches"])


if __name__ == "__main__":
    unittest.main()
