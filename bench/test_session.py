import os
from pathlib import Path
import tempfile
import unittest

from session import exercise


class SessionTest(unittest.TestCase):
    @unittest.skipUnless(os.environ.get("VIZ_BENCH_TEST_BINARY"), "set VIZ_BENCH_TEST_BINARY for native smoke")
    def test_smoke(self):
        binary = Path(os.environ["VIZ_BENCH_TEST_BINARY"]).resolve()
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            report = exercise([str(binary)], {"HOME": tmp, "PATH": ""}, work, 3)
            self.assertEqual(list(work.iterdir()), [])
            ms = report["results_ms"]
            self.assertEqual(len(ms["warm_check"]["raw"]), 3)
            for target in ("wasm", "webgpu"):
                for i, elapsed in enumerate(ms["edit_to_"+target]["raw"]):
                    self.assertEqual(elapsed, ms["edit_check"]["raw"][i] + ms["emit_"+target]["raw"][i])


if __name__ == "__main__":
    unittest.main()
