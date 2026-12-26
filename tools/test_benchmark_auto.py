"""Exercise the sweep checks without a GPU, using the original CLI receipts."""
import json
import unittest
from unittest.mock import patch

import benchmark_auto as auto
from common import ROOT


class AutoBenchmark(unittest.TestCase):
    def setUp(self):
        self.exe = ROOT / "docs/benchmarks/advanced-0.6.0.json"
        record = json.loads(self.exe.read_bytes())
        self.grid = next(r for r in record["results"] if r["count"] == 1024)
        self.trials = self.grid["fresh_cli"]

    def replay(self):
        report = {"exe_sha256": auto.digest(self.exe)}
        with (patch.object(auto, "cli", return_value=({}, 0)),
              patch.object(auto, "paired", return_value=(self.grid, [])),
              patch.object(auto, "fresh_sweep", side_effect=lambda *a: self.trials[a[-1]]),
              patch("builtins.print")):
            auto.measure(self.exe, report)
        return report

    def test_balanced_orders_and_auto_cpu(self):
        report = self.replay()
        modes = [t["compute"]["requested"]["backend"] for t in report["trials"]]
        self.assertEqual(len(modes), 18)
        orders = {tuple(modes[i:i+3]) for i in range(0, len(modes), 3)}
        self.assertEqual(len(orders), 6)
        self.assertTrue(all(set(order) == set(auto.MODES) for order in orders))
        for mode in auto.MODES:
            self.assertEqual(report["median_wall_ms"][mode], self.trials[mode]["wall_ms"])

    def test_tolerance_failure_stops_before_sweeps(self):
        self.grid["comparison"]["within_tolerance"] = False
        self.trials.clear()
        with self.assertRaisesRegex(ValueError, "outside tolerance"):
            self.replay()

    def test_gpu_failure_is_not_an_auto_timing_decision(self):
        self.trials["auto"]["compute"]["reason"] = "cpu_fallback: GPU_BUSY"
        with self.assertRaisesRegex(ValueError, "comparable pilot"):
            self.replay()

    def test_rejects_another_winner_even_when_the_sweep_is_consistent(self):
        gpu = self.trials["gpu"]
        gpu["compute"]["selected_index"] = gpu["candidate"]["index"] = 8
        with self.assertRaisesRegex(ValueError, "different top candidate"):
            self.replay()

    def test_rejects_missing_audit_and_changed_score(self):
        gpu = self.trials["gpu"]
        gpu["candidate"]["metrics"]["peak_az_mps2"] += 0.1
        with self.assertRaisesRegex(ValueError, "inconsistent score"):
            self.replay()
        gpu["compute"]["cpu_rechecks"].pop()
        with self.assertRaisesRegex(ValueError, "incomplete GPU audit"):
            self.replay()


if __name__ == "__main__":
    unittest.main()
