import unittest
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from verify import comparable, make_deltas, headless_document


class CompareTests(unittest.TestCase):
    def report(self, median=100, env=None, datasets=None, unit="ms"):
        return {"environment": env or {"os": "linux", "arch": "x86_64", "rustc": "rustc 1", "cargo": "cargo 1", "node": "v1", "solver": "z3"},
                "datasets": datasets or {"fixture": {"sha256": "abc"}},
                "metrics": {"render": {"unit": unit, "median": median, "p95": median * 2}}}

    def test_compiler_build_changes_are_not_fixture_changes(self):
        before = self.report()
        after = self.report()
        before["environment"]["compiler_wasm_sha256"] = "old"
        after["environment"]["compiler_wasm_sha256"] = "new"
        self.assertEqual(comparable(before, after), (True, []))
        after["datasets"]["headless_definitions"] = 28
        self.assertEqual(comparable(before, after), (False, ["datasets"]))

    def test_normalized_delta(self):
        d = make_deltas(self.report(125), self.report(100))
        self.assertTrue(d["comparable"])
        self.assertEqual(d["metrics"]["render"]["median_delta_percent"], 25)

    def test_environment_and_fixtures_gate_comparison(self):
        baseline = self.report()
        current = self.report(env={**baseline["environment"], "rustc": "rustc 2"}, datasets={"fixture": {"sha256": "different"}})
        self.assertEqual(comparable(baseline, current), (False, ["rustc", "datasets"]))
        self.assertEqual(make_deltas(current, baseline)["metrics"]["render"]["status"], "environment_mismatch")

    def test_missing_metrics_and_units_are_explicit(self):
        current = self.report(unit="bytes")
        baseline = self.report()
        current["metrics"]["extra"] = {"unit": "ms", "median": 1}
        d = make_deltas(current, baseline)
        self.assertEqual(d["metrics"]["render"]["status"], "unit_mismatch")
        self.assertEqual(d["missing_in_baseline"], ["extra"])

    def test_nested_native_peak_rss_and_adapter_metadata(self):
        before = self.report(100)
        after = self.report(110)
        before["environment"]["gpu_adapter"] = "adapter A"
        after["environment"]["gpu_adapter"] = "adapter A"
        before["metrics"]["render"]["peak_rss_bytes"] = {"median": 1000, "p95": 1200}
        after["metrics"]["render"]["peak_rss_bytes"] = {"median": 1250, "p95": 1500}
        deltas = make_deltas(after, before)
        self.assertTrue(deltas["comparable"])
        self.assertEqual(deltas["metrics"]["render"]["peak_rss_bytes_median_delta_percent"], 25)
        after["environment"]["gpu_adapter"] = "adapter B"
        self.assertIn("gpu_adapter", make_deltas(after, before)["mismatches"])

    def test_missing_rss_is_unqualified(self):
        before = self.report()
        after = self.report()
        before["metrics"]["render"]["peak_rss_bytes"] = {"median": 100}
        self.assertEqual(make_deltas(after, before)["metrics"]["render"]["status"], "missing_peak_rss_bytes")

    def test_zero_byte_baseline_change_is_explicit(self):
        before = self.report(0, unit="bytes")
        after = self.report(1, unit="bytes")
        delta = make_deltas(after, before)["metrics"]["render"]
        self.assertTrue(delta["median_zero_baseline_changed"])
        self.assertNotIn("median_delta_percent", delta)

    def test_headless_metrics_are_adapted_for_suite_comparison(self):
        doc = {"node": "v25", "defs": 27, "proofs": ["p"], "metrics": {
            "wasm.warm.braid": {"raw_ms": [1.0, 2.0], "median_ms": 1.5, "p95_ms": 2.0, "n": 2}}}
        with tempfile.NamedTemporaryFile() as wasm:
            adapted = headless_document(doc, Path(wasm.name))
        metric = adapted["metrics"]["browser.headless.wasm.warm.braid"]
        self.assertEqual(metric, {"unit": "ms", "raw": [1.0, 2.0], "median": 1.5, "p95": 2.0, "n": 2})
        self.assertEqual(adapted["environment"]["headless_node"], "v25")


if __name__ == "__main__":
    unittest.main()
