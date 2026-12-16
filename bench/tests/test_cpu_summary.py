"""Exercise public reduction without loading a backend or reading private runs."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import cpu_lab as lab
from cpu_summary import summary


def fixture():
    _, _, artifacts = lab.read_fixtures()
    target = lab.TRIPLES["aarch64"]
    report = {
        "schema": "viz-lang:cpu-native-comparison@1",
        "environment": {"host_triple": target, "other": "not public"},
        "workload": {"rounds": 2, "samples_per_run": 1, "compiles_per_run": 1,
                     "batch": lab.BATCH, "warmups": lab.WARMUPS},
        "inputs": {**{key + "_sha256": "a" * 64
                      for key in ("cpu_lab", "cargo_lock", "harness", "control", "runner")},
                   "source_sha256": lab.SOURCE_SHA256, "cases_sha256": lab.CASES_SHA256,
                   "artifacts_manifest_sha256": artifacts},
        "runs": [], "c_controls": [],
    }
    for name in lab.NAMES:
        checksum = lab.reference_checksum(name)
        for index in (1, 2):
            timing = {"total_ns": index * 100, "stages_ns": {"compile": 75}}
            batch = dict(name=name, batch=lab.BATCH, samples_ns=[index * 1000], warmups=lab.WARMUPS,
                         first_call_ns=36, checked_cases=len(lab.STATUS[name]), checksum=checksum)
            aot = batch | {"link": {"wall_ns": 10}, "runner_peak_rss_bytes": 500}
            common = {"name": name, "round": index, "aot": aot}
            report["c_controls"].append(common | {"backend": "c"})
            for engine in lab.BACKENDS:
                measured = dict(name=name, backend=engine, host=target, steps=3,
                                schema="viz-lang:cpu-lab@1", first_compile=timing,
                                frontend=timing, repeated=[timing], checker="a" * 64,
                                definition="b" * 64, memory_before={}, memory_after={"peak_kib": 85})
                objects = {key: measured | dict(target=key, action="object", bytes=5, sha256="c" * 64,
                                                export="viz_entry", executed_on_host=key == target)
                           for key in lab.TRIPLES.values()}
                jit = measured | batch | dict(action="bench", memory_loaded={}, repeated_frontend=[timing],
                                              nonfinite_cases=9, statuses=list(lab.STATUS[name]))
                report["runs"].append(common | dict(backend=engine, objects=objects, jit=jit))
    return report


class SummaryTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.evidence = fixture()

    def test_extracts_raw_lanes_and_omits_host_data(self):
        report = summary(self.evidence)
        self.assertNotIn("not public", str(report))
        self.assertEqual(report["kernels"]["affine"]["cranelift"]["jit_repeat_ns"],
                         {"p50": 150, "p95": 200})
        self.assertEqual(report["kernels"]["guarded"]["c"]["aot_batch_ns"],
                         {"p50": 1500, "p95": 2000})

    def test_fail_closed_on_changed_inputs_and_samples(self):
        import copy
        for failure in ("duplicate", "missing", "status", "object", "identity", "foreign", "checksum"):
            with self.subTest(failure=failure):
                data = copy.deepcopy(self.evidence)
                row = data["runs"][-1]
                obj = row["objects"][lab.TRIPLES["x86_64"]]
                match failure:
                    case "duplicate":
                        data["runs"][0] = row
                    case "missing":
                        data["c_controls"].pop()
                    case "status":
                        row["jit"]["statuses"][0] = 1
                    case "object":
                        obj["sha256"] = "e" * 64
                    case "identity":
                        row["jit"]["checker"] = "d" * 64
                    case "foreign":
                        obj["executed_on_host"] = True
                    case "checksum":
                        data["c_controls"][0]["aot"]["checksum"] += 1
                with self.assertRaises(ValueError):
                    summary(data)


if __name__ == "__main__":
    unittest.main()
