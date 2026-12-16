"""Read-only CPU comparison harness tests. No backend or compiler launches."""
import json
from pathlib import Path
import struct
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import cpu_lab


class NativeComparisonTests(unittest.TestCase):
    def test_frozen_header_matches_all_cases_and_signed_zero(self):
        _, cases, _ = cpu_lab.read_fixtures()
        header = cpu_lab.oracle_header(cases)
        self.assertEqual(header.count('    {"'), 25)
        self.assertIn('UINT64_C(0x8000000000000000), 0}', header)
        self.assertIn('UINT64_C(0x0000000000000000), 30}', header)
        self.assertIn('UINT64_C(0x0000000000000000), 37}', header)
        cases["guarded"][2][1] = "E_REQUIRES"
        with self.assertRaisesRegex(ValueError, "diagnostic"):
            cpu_lab.oracle_header(cases)

    def test_exact_batch_checksum_statuses_and_count(self):
        expected = cpu_lab.reference_checksum("contrast")
        self.assertEqual(expected, 3089.5274972972238)
        report = dict(name="contrast", batch=4096, warmups=8, samples_ns=[100, 200],
                      first_call_ns=80, checked_cases=6, checksum=expected,
                      nonfinite_cases=9, statuses=[0, 0, 30, 30, 27, 21])
        self.assertEqual(cpu_lab.batch_report(report, "contrast", 2, expected, jit=True), report)
        for change, error in (
            (dict(statuses=[0, 0, 29, 30, 27, 21]), "status sequence"),
            (dict(checksum=expected + .000001), "checksum"),
            (dict(samples_ns=[100]), "batch samples"),
            (dict(nonfinite_cases=8), "status sequence"),
        ):
            with self.assertRaisesRegex(ValueError, error):
                cpu_lab.batch_report(report | change, "contrast", 2, expected, jit=True)

    def test_object_symbol_and_machine_checks(self):
        root = cpu_lab.ROOT / "target"
        root.mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=root) as temporary:
            path = Path(temporary) / "kernel.o"
            header = bytearray(b"\x7fELF\x02\x01\x01" + b"\0" * 57)
            for machine in cpu_lab.MACHINES.values():
                struct.pack_into("<HHI", header, 16, 1, machine, 1)
                path.write_bytes(header)
                self.assertEqual(cpu_lab.elf_machine(path), machine)
            header[4] = 1
            path.write_bytes(header)
            with self.assertRaisesRegex(ValueError, "ELF64"):
                cpu_lab.elf_machine(path)
        defined = "  5: 0000000000000000 12 FUNC GLOBAL DEFAULT 2 viz_entry\n"
        cpu_lab.check_symbols(defined + "  6: 0000000000000000 0 NOTYPE GLOBAL DEFAULT UND other\n")
        for output in (defined.replace("viz_entry", "other"), defined + defined.replace("viz_entry", "extra")):
            with self.assertRaisesRegex(ValueError, "exports"):
                cpu_lab.check_symbols(output)

    def test_checked_response_omits_unrecognized_data(self):
        clock = dict(total_ns=8, stages_ns={"emit": 7})
        reply = dict(schema="viz-lang:cpu-lab@1", backend="llvm", action="object", name="window",
                     host="aarch64-unknown-linux-gnu", target="x86_64-unknown-linux-gnu", bytes=200,
                     checker="0" * 64, definition="1" * 64, steps=3, frontend=clock,
                     first_compile=clock, repeated=[clock], memory_before={}, memory_after={},
                     output_path="/private/scratch")
        result = cpu_lab.checked_lab_reply(reply, "llvm", "object", "window", reply["host"], 1)
        self.assertNotIn("/private", json.dumps(result))
        with self.assertRaisesRegex(ValueError, "stages"):
            cpu_lab.checked_lab_reply(reply | {"first_compile": {"total_ns": 1, "stages_ns": {"emit": 7}}},
                                      "llvm", "object", "window", reply["host"], 1)

    def test_compile_costs_keep_cold_warm_target_and_execution_separate(self):
        runs = []
        for name in cpu_lab.NAMES:
            for engine in cpu_lab.BACKENDS:
                for i in range(2):
                    jit = {"first_compile": {"total_ns": 100 + i}, "first_call_ns": 3 + i,
                           "repeated": [{"total_ns": 10 + i}, {"total_ns": 11 + i}],
                           "process": {"peak_rss_bytes": 2048}}
                    runs.append(dict(name=name, backend=engine, jit=jit,
                                     objects={key: jit | {"bytes": 51 + j}
                                              for j, key in enumerate(cpu_lab.TRIPLES.values())},
                                     aot={"link": {"wall_ns": 800 + i}, "first_call_ns": 6 + i,
                                          "runner_peak_rss_bytes": 117 + i,
                                          "process": {"peak_rss_bytes": 204}}))
        host = cpu_lab.TRIPLES["aarch64"]
        row = cpu_lab.compilation_metrics(runs, host)["contrast"]["llvm"]
        self.assertEqual(row["jit"]["first_ns"]["median"], 100.5)
        self.assertEqual(row["jit"]["repeated_ns"]["raw"], [10, 11, 11, 12])
        self.assertEqual(row["objects"][host]["bytes"], 51)
        self.assertEqual(row["linked_aot"]["first_call_ns"]["raw"], [6, 7])
        self.assertEqual(row["linked_aot"]["link_wall_ns"]["median"], 800.5)
        self.assertEqual(row["linked_aot"]["runner_peak_rss_bytes"]["raw"], [117, 118])


if __name__ == "__main__":
    unittest.main()
