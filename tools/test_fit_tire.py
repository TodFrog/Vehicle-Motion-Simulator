"""Run with: python -m unittest discover -s tools -p test_fit_tire.py"""
import contextlib
import csv
import io
import json
from pathlib import Path
import tempfile
import unittest

import fit_tire as ft


def rows():
    return [list(map(str, row)) for row in ft.example_rows()]


class FitTire(unittest.TestCase):
    def setUp(self):
        scratch = ft.ROOT / "target/vms03-userfit"
        scratch.mkdir(parents=True, exist_ok=True)
        holder = tempfile.TemporaryDirectory(dir=scratch)
        self.addCleanup(holder.cleanup)
        self.dir = Path(holder.name)

    def call(self, *args):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = ft.main([str(a) for a in args])
        return code, json.loads(out.getvalue())

    def run_rows(self, table, *args):
        path = self.dir / "in.csv"
        with open(path, "w", encoding="utf-8", newline="") as file:
            csv.writer(file).writerows(table)
        return self.call(path, *args)

    def reject(self, table, word):
        code, report = self.run_rows(table)
        self.assertEqual((code, report["status"]), (2, "rejected"), word)
        self.assertIn(word, report["error"])

    def test_example_recovers_known_coefficients_and_writes_a_checked_case(self):
        path, case = self.dir / "example.csv", self.dir / "case.json"
        code, made = self.call("--example", path)
        self.assertEqual(code, 0)
        self.assertEqual(self.call("--example", path)[0], 2)  # never overwrites
        code, report = self.call(path, "--out-case", case)
        self.assertEqual(code, 0, report)
        for name, value in made["true_coefficients"].items():
            self.assertAlmostEqual(report["tire"][name], value, delta=2e-3 * max(1, abs(value)))
        for axis in "xy":
            for entry in report["axes"][axis]["validation"]:
                self.assertLess(entry["fitted"]["rmse_n"], 0.01)
                self.assertGreater(entry["default"]["rmse_n"], 10)
        saved = json.loads(case.read_text(encoding="utf-8"))
        self.assertEqual(saved["vehicle"]["tire"], [report["tire"]] * 2)
        self.assertEqual(saved["vehicle"]["mu"], 1)
        before = case.read_bytes()
        self.assertEqual(self.call(path, "--out-case", case)[0], 2)
        self.assertEqual(case.read_bytes(), before)

    def test_other_nominal_load_describes_the_same_force(self):
        _, a = self.run_rows(rows())
        _, b = self.run_rows(rows(), "--nominal-load", 5000)
        self.assertNotAlmostEqual(a["tire"]["stiffness_y"], b["tire"]["stiffness_y"], places=1)
        self.assertLess(b["axes"]["y"]["validation"][0]["fitted"]["rmse_n"], 0.01)

    def test_rising_branch_gap_is_not_counted_as_post_peak_drop(self):
        # The last sampled force can be 95% of the peak and still rising.
        coef = [1.0, 0.0, 20.0, 0.0, 1.5, 0.0]
        reached, drop = ft.peak_coverage(coef, 4000, 0.085, 4000)
        self.assertTrue(0.95 < reached < 0.97)
        self.assertEqual(drop, 0)
        reached, drop = ft.peak_coverage(coef, 4000, 0.30, 4000)
        self.assertEqual(reached, 1)
        self.assertGreater(drop, 0.03)
        # E=1 and C=1 approach a limit strictly below the amplitude.
        coef[-2:] = [1.0, 1.0]
        reached, drop = ft.peak_coverage(coef, 4000, 2, 4000)
        self.assertTrue(0.99 < reached < 1)
        self.assertEqual(drop, 0)

    def test_low_load_rejected_before_fitting_or_invoking_bench(self):
        with self.assertRaisesRegex(ft.Rejected, "at least 500 N"):
            ft.fit_table([("calibration", "x", 300.0, 0.01, 25.0)], None, 10_000)

    def test_validation_rows_never_change_the_fit(self):
        table = rows()
        _, first = self.run_rows(table)
        for row in table[1:]:
            if row[0] == "validation":
                row[2] = "3500"
                row[5] = str(1.3 * float(row[5]))
        _, second = self.run_rows(table)
        self.assertEqual(first["tire"], second["tire"])
        self.assertEqual(first["axes"]["x"]["fit"], second["axes"]["x"]["fit"])
        self.assertGreater(second["axes"]["x"]["validation"][0]["fitted"]["rmse_n"], 100)

    def test_bad_input_is_rejected(self):
        def changed(column, value, line=1):
            table = rows()
            table[line][column] = value
            return table

        self.reject([["fz", "force"]], "first line")
        self.reject(changed(0, "train"), "split")
        self.reject(changed(1, "z"), "axis")
        self.reject(changed(2, "4.0"), "fz_n")
        self.reject(changed(3, "28"), "percent")
        self.reject(changed(4, "0.1"), "pure slip")
        self.reject(changed(5, "nan"), "finite")
        self.reject(changed(5, ""), "numbers")
        self.reject(changed(5, "9e4"), "times the load")
        self.reject([row[:5] for row in rows()[:1]] + rows()[1:], "first line")
        flipped = [r[:5] + [str(-float(r[5]))] if r[1] == "y" else r for r in rows()[1:]]
        self.reject([rows()[0]] + flipped, "sign convention")
        (self.dir / "wide.csv").write_text(",".join(ft.COLUMNS), encoding="utf-16")
        self.assertEqual(self.call(self.dir / "wide.csv")[0], 2)

    def test_argument_errors_are_json_for_command_line_clients(self):
        for args in [(), ("--nominal-load", "bad"), ("--unknown",),
                     ("--example", "unused", "--out-case", "unused")]:
            code, report = self.call(*args)
            self.assertEqual((code, report["status"]), (2, "rejected"))
            self.assertTrue(report["error"])

    def test_data_that_cannot_identify_the_coefficients_are_rejected(self):
        table = rows()
        head, body = table[0], table[1:]
        keep = lambda test: [head] + [r for r in body if test(r)]
        self.reject(keep(lambda r: r[0] == "calibration"), "validation rows")
        self.reject(keep(lambda r: r[0] == "validation" or r[2] == "4000"), "two loads")
        self.reject(keep(lambda r: abs(float(r[3])) < 0.08), "different slips")
        self.reject([head] + [r[:2] + ["4001"] + r[3:] if r[0] == "validation" else r
                              for r in body], "within 5%")
        # Three bands are present but a soft tire is still far from its peak.
        soft = [1.0, 0.1, 5.0, 0.1, 1.3, 0.0]
        scaled = [r[:5] + [str(float(ft.force(soft, float(r[2]), float(r[3]), 4000.0)))]
                  for r in body if r[1] == "x"]
        self.reject([head] + scaled, "larger slip")

    def test_one_axis_and_one_direction_are_reported(self):
        table = rows()
        one = [table[0]] + [r for r in table[1:] if r[1] == "y" and float(r[4]) > 0]
        code, report = self.run_rows(one)
        self.assertEqual(code, 0, report)
        self.assertNotIn("peak_x", report["tire"])
        self.assertTrue(any("one slip direction" in w for w in report["warnings"]))
        code, report = self.run_rows(one, "--out-case", self.dir / "no.json")
        self.assertEqual(code, 2)
        self.assertFalse((self.dir / "no.json").exists())


if __name__ == "__main__":
    unittest.main()
