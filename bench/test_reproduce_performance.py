import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest

import reproduce_performance as repro

FIXTURES = Path(__file__).parent / "fixtures"


def recorded():
    # A real five-library comparison that bench/browser/compare.mjs wrote on a
    # Raspberry Pi 5 with Chrome's software WebGPU adapter, 2,000 points.
    return json.loads((FIXTURES / "scatter-swiftshader.json").read_text(encoding="utf-8"))


def report():
    # Fixture digest and selected count taken from the benchmark's 12,000-row
    # fixture. Timing and parity records below are synthetic.
    rows = 12000
    selected = 3003
    order = [["viz", "vega"], ["vega", "viz"]]
    runs, parity_rounds = [], []
    for index, systems in enumerate(order, start=1):
        parity = {"round": index}
        for stage in ("first", "recolor", "brush"):
            parity[stage] = {
                "nearbyForeground": [.995, 1], "foregroundUnionPixels": 8000,
                "rgbPigmentDelta": .1, "rgbMeanAbsoluteError": 0, "foregroundIoU": .99,
            }
        parity_rounds.append(parity)
        for system in systems:
            runs.append({
                "system": system, "round": index, "browserVersion": "160.0.8195.19",
                "first": {"rendererMs": index, "readyMs": 3, "initMs": 4,
                          "totalReadyMs": 7, "nodeCaptureMs": 8},
                "warm": {stage: [{"rendererMs": 1, "readyMs": i} for i in (3, 2)]
                         for stage in ("recolor", "brush")},
                "validation": {"rows": rows, "selected": selected, "maxDelta": .0001},
                "displayHashes": {"first": "1" * 64, "recolor": "2" * 64, "brush": "3" * 64},
            })
    metrics = {
        system: {
            "firstTotalReady": dict(n=2, p50Ms=7, p95Ms=7, rawMs=[7, 7]),
            "firstNodeCapture": dict(n=2, p50Ms=8, p95Ms=8, rawMs=[8, 8]),
            "init": dict(n=2, p50Ms=4, p95Ms=4, rawMs=[4, 4]),
            "firstRenderer": dict(n=2, p50Ms=1, p95Ms=2, rawMs=[1, 2]),
            "recolorReady": dict(n=4, p50Ms=2, p95Ms=3, rawMs=[3, 2, 3, 2]),
            "recolorRenderer": dict(n=4, p50Ms=1, p95Ms=1, rawMs=[1, 1, 1, 1]),
            "brushReady": dict(n=4, p50Ms=2, p95Ms=3, rawMs=[3, 2, 3, 2]),
            "brushRenderer": dict(n=4, p50Ms=1, p95Ms=1, rawMs=[1, 1, 1, 1]),
        } for system in ("viz", "vega")
    }
    return {
        "schemaVersion": 1,
        "reproduction": {
            "protocol": "matched-canvas-scatter@1", "transport": "rows",
            "completion": "renderer-then-two-animation-frames", "harnessSha256": "4" * 64,
            "workloadSha256": "5" * 64, "documentSha256": "6" * 64,
        },
        "fixture": {
            "rows": rows, "bytes": rows * 8,
            "sha256": "daf83fe081b6179c9f450cc7a1f1f7e12243798b87fb4d1da22ca3a87506e3b7",
            "encoding": "little-endian interleaved f32 x,y",
            "xDomain": [0, 1], "yDomain": [0, 1], "geometry": repro.GEOMETRY.copy(),
        },
        "environment": {
            "platform": "linux", "architecture": "arm64", "node": "v22.1.0",
            "renderer": "Canvas 2D", "devicePixelRatio": 1,
            "overrides": {"args": ["--user-data-dir=/private/profile"], "headful": False},
        },
        "systems": {
            "viz": {"engineSha256": "7" * 64, "wasmSha256": "8" * 64},
            "vega": {"version": "6.3.1", "bundleSha256": "9" * 64},
        },
        "order": order, "rounds": 2, "samples": 2, "warmup": 4,
        "runs": runs, "metrics": metrics, "parity": parity_rounds,
    }


def webgpu_report():
    result = report()
    renderer, completion = repro.PROTOCOLS[repro.WEBGPU_PROTOCOL]
    result["reproduction"].update(protocol=repro.WEBGPU_PROTOCOL, completion=completion)
    adapter = dict(vendor="example", architecture="test", device="", description="", software=False)
    identity = dict(name="scatter", checker="b" * 64, definition="c" * 64)
    result["environment"].update(renderer=renderer, adapter=adapter)
    result["systems"]["viz"]["chart"] = identity
    for run in result["runs"]:
        run.update(adapter=adapter.copy() if run["system"] == "viz" else None,
                   identity=identity.copy() if run["system"] == "viz" else None)
    return result


class ComparisonTests(unittest.TestCase):
    def compare(self, right, *extra, left=None):
        with tempfile.TemporaryDirectory() as temporary:
            left_path = Path(temporary) / "left-private.json"
            right_path = Path(temporary) / "right-private.json"
            left_path.write_text(json.dumps(left or report()), encoding="utf-8")
            right_path.write_text(right if isinstance(right, str) else json.dumps(right), encoding="utf-8")
            with contextlib.redirect_stdout(io.StringIO()) as output:
                code = repro.main([
                    str(left_path), str(right_path),
                    "--left-machine", "arm-host", "--right-machine", "host-2",
                    "--left-adapter", "canvas2d", "--right-adapter", "canvas2d", *extra,
                ])
        raw = output.getvalue()
        self.assertNotIn("/private/", raw)
        self.assertNotIn("-private.json", raw)
        return code, json.loads(raw)

    def assert_rejected(self, right, code, field, side="right", left=None):
        status, response = self.compare(right, left=left)
        self.assertEqual(status, 1)
        self.assertEqual(response["status"], "non_comparable")
        self.assertIn({"side": side, "code": code, "field": field}, response["reasons"])
        self.assertNotIn("observations", response)

    def test_matched_runs_keep_observed_counts_and_explicit_attestation(self):
        other = report()
        other["environment"].update(architecture="x64", platform="darwin")
        for flag, attested in (((), False), (("--independent-hosts",), True)):
            code, response = self.compare(other, *flag)
            self.assertEqual(code, 0)
            self.assertEqual(response["independent_hosts"], {"caller_attested": attested, "verified": False})
            for sha in response["fingerprints"].values():
                self.assertRegex(sha, r"^[0-9a-f]{64}$")
            metrics = response["observations"]["right"]["metrics"]["viz"]
            self.assertEqual(metrics["brushReady"], {"n": 4, "p50Ms": 2, "p95Ms": 3})
            self.assertEqual(metrics["firstRenderer"]["n"], 2)
            self.assertEqual(response["selected_rows"], 3003)

    def test_fixture_labels_and_results_cannot_share_an_unrelated_digest(self):
        other = report()
        other["fixture"].update(rows=11000, bytes=88000)
        self.assert_rejected(other, "fixture_identity_mismatch", "fixture.sha256")
        other = report()
        for run in other["runs"]:
            run["validation"]["selected"] = 0
        self.assert_rejected(other, "parity_failed", "runs.validation")

    def test_checkpoint_differences_and_failed_completion_gate(self):
        other = report()
        other["parity"][1]["brush"]["nearbyForeground"] = [.994, 1]
        self.assert_rejected(other, "parity_failed", "parity.brush")
        other = report()
        other["runs"][1]["warm"]["brush"][0]["readyMs"] = 0
        self.assert_rejected(other, "completion_failed", "readyMs")
        other = report()
        other["reproduction"]["completion"] = "renderer-only"
        self.assert_rejected(other, "completion_failed", "reproduction.completion")

    def test_incomplete_or_inconsistent_raw_samples(self):
        other = report()
        other["runs"][1]["warm"]["brush"].pop()
        self.assert_rejected(other, "sample_count_or_order", "warm.brush")
        other = report()
        other["metrics"]["viz"]["brushReady"]["rawMs"].reverse()
        self.assert_rejected(other, "sample_count_or_order", "metrics.viz.brushReady")
        other = report()
        other["metrics"]["viz"]["brushReady"]["p95Ms"] = 20
        self.assert_rejected(other, "invalid_aggregate", "metrics.viz.brushReady")

    def test_different_toolchains_transports_and_sampling_metadata(self):
        other = report()
        other["environment"]["overrides"]["args"].append("--flag")
        self.assert_rejected(other, "metadata_mismatch", "toolchain.browserArgs", "pair")
        other = report()
        other["systems"]["viz"]["wasmSha256"] = "0" * 64
        self.assert_rejected(other, "metadata_mismatch", "toolchain.wasmSha256", "pair")
        other = report()
        other["reproduction"]["transport"] = "typed"
        self.assert_rejected(other, "metadata_mismatch", "workload.transport", "pair")
        other = report()
        other["warmup"] = 5
        self.assert_rejected(other, "metadata_mismatch", "measurement.warmup", "pair")

    def test_legacy_and_ambiguous_json(self):
        other = report()
        del other["reproduction"]
        self.assert_rejected(other, "unsupported_report", "reproduction")
        self.assert_rejected('{"schemaVersion":1,"schemaVersion":1}', "invalid_json", "report")
        self.assert_rejected('{"value":NaN}', "invalid_json", "report")

    def test_queue_complete_webgpu_protocol_and_historical_boundary(self):
        left, right = webgpu_report(), webgpu_report()
        right["environment"]["adapter"]["software"] = True
        for run in right["runs"]:
            if run["system"] == "viz":
                run["adapter"]["software"] = True
        code, result = self.compare(right, left=left)
        self.assertEqual(code, 0)
        self.assertEqual(result["protocol"], repro.WEBGPU_PROTOCOL)
        self.assertEqual(result["workload"]["chart"]["definition"], "c" * 64)
        self.assertEqual(result["observations"]["right"]["reported_adapter_class"], "software")
        self.assert_rejected(right, "metadata_mismatch", "workload.protocol", "pair")

    def test_webgpu_reports_reject_mixed_adapters_and_wrong_chart_identity(self):
        other = webgpu_report()
        other["runs"][0]["adapter"]["device"] = "wrong"
        self.assert_rejected(other, "mixed_adapters", "runs.adapter")
        other = webgpu_report()
        other["runs"][0]["identity"]["definition"] = "f" * 64
        self.assert_rejected(other, "chart_identity_mismatch", "runs.identity")

    # The intent: reports the current harness writes stay comparable, which the
    # newer protocol broke until this script learned it.
    def test_current_protocol_reports_from_the_harness(self):
        code, result = self.compare(recorded(), left=recorded())
        self.assertEqual(code, 0)
        self.assertEqual(result["protocol"], "matched-scatter@2")
        self.assertEqual(result["workload"]["systems"], ["viz", "vega", "echarts", "plotly", "chartjs"])
        self.assertEqual(result["selected_rows"], 505)
        metrics = result["observations"]["right"]["metrics"]
        self.assertEqual(sorted(metrics), ["chartjs", "echarts", "plotly", "vega", "viz"])
        self.assertEqual(metrics["plotly"]["firstTotalReady"]["n"], 2)
        self.assertEqual(metrics["chartjs"]["brushReady"]["n"], 4)
        self.assertEqual(result["observations"]["right"]["reported_adapter_class"], "software")

    def test_current_protocol_parity_samples_and_versions(self):
        # Vega's ink allowance is 10%; Plotly's is 20%.
        other = recorded()
        vega = next(entry for entry in other["parity"] if entry["system"] == "vega")
        vega["first"]["rgbPigmentDelta"] = .11
        self.assert_rejected(other, "parity_failed", "parity.first")
        other = recorded()
        plotly = next(entry for entry in other["parity"] if entry["system"] == "plotly")
        plotly["brush"]["rgbPigmentDelta"] = .21
        self.assert_rejected(other, "parity_failed", "parity.brush")
        other = recorded()
        other["parity"].pop()
        self.assert_rejected(other, "parity_failed", "parity")
        other = recorded()
        other["runs"][3]["validation"]["maxDelta"] = .02
        self.assert_rejected(other, "parity_failed", "runs.validation")
        other = recorded()
        other["runs"].pop()
        self.assert_rejected(other, "sample_count_or_order", "runs")
        other = recorded()
        other["systems"]["echarts"]["version"] = "6.0.0"
        self.assert_rejected(other, "metadata_mismatch", "toolchain.echartsVersion", "pair", left=recorded())
        self.assert_rejected(recorded(), "metadata_mismatch", "workload.protocol", "pair")

    def test_path_labels_are_rejected_without_echo(self):
        code, result = self.compare(report(), "--right-machine", "/private/workstation")
        self.assertEqual(code, 1)
        self.assertIn({"side": "right", "code": "invalid_label", "field": "machine"}, result["reasons"])
        code, result = self.compare(report(), "--independent-hosts", "--right-machine", "arm-host")
        self.assertEqual(code, 1)
        self.assertIn({"side": "pair", "code": "duplicate_host_label", "field": "machine"}, result["reasons"])


if __name__ == "__main__":
    unittest.main()
