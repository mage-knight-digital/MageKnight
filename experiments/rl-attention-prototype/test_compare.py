import json
import subprocess
import sys
import unittest
from pathlib import Path


class BenchmarkOrderTest(unittest.TestCase):
    def test_samples_alternate_order_and_keep_raw_timings(self):
        result = subprocess.run(
            [
                sys.executable,
                str(Path(__file__).with_name("compare.py")),
                "--device",
                "cpu",
                "--iterations",
                "2",
                "--samples",
                "2",
            ],
            check=True,
            text=True,
            capture_output=True,
        )
        samples = json.loads(result.stdout)["samples"]
        self.assertEqual(
            [s["order"] for s in samples],
            [["candle", "pytorch"], ["pytorch", "candle"]],
        )
        for sample in samples:
            self.assertGreater(sample["candle_seconds"], 0)
            self.assertGreater(sample["pytorch_seconds"], 0)


if __name__ == "__main__":
    unittest.main()
