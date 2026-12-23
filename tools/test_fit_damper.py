"""Run with: python -m unittest discover -s tools -p test_fit_damper.py"""
import contextlib
import csv
import io
import json
import math
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import fit_damper as fd

TEMPLATE = fd.ROOT / "examples/full/advanced.json"
DRIVING = fd.ROOT / "examples/full/driving.json"


def force(c, side, speed):
    """Damper of ADVANCED.md, written independently of the solver."""
    low, high, knee = (c[f"{side}_{name}"] for name in fd.NAMES)
    return speed * (high + (low - high) / math.sqrt(1 + (speed / knee) ** 2))


class FitDamper(unittest.TestCase):
    def setUp(self):
        (fd.ROOT / "target").mkdir(exist_ok=True)
        holder = tempfile.TemporaryDirectory(dir=fd.ROOT / "target", prefix="fit-damper-")
        self.addCleanup(holder.cleanup)
        self.dir = Path(holder.name)
        self.csv = self.dir / "example.csv"
        self.assertEqual(self.call("--example", self.csv)[0], 0)
        with open(self.csv, encoding="utf-8", newline="") as stream:
            self.rows = list(csv.reader(stream))

    def call(self, *args):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = fd.main([str(a) for a in args])
        return code, json.loads(out.getvalue())

    def fit(self, name="case.json", source=None, **change):
        options = {"calibration-repeats": "1,2", "validation-repeats": "3", "motion-ratio": 0.8,
                   "axle": "front", "template": TEMPLATE, "out-case": self.dir / name}
        options.update({key.replace("_", "-"): value for key, value in change.items()})
        flags = [part for key, value in options.items() if value is not None for part in (f"--{key}", value)]
        return self.call(source or self.csv, *flags)

    def table(self, rows):
        path = self.dir / "changed.csv"
        with open(path, "w", encoding="utf-8", newline="") as stream:
            csv.writer(stream).writerows(rows)
        return path

    def extracted(self):
        """The same table in the layout of extract_components.py."""
        rows = [list(fd.EXTRACTED)]
        for index, (repeat, speed, compression, rebound) in enumerate(self.rows[1:]):
            rows.append([repeat, str(index % len(fd.EXAMPLE_SPEEDS) + 1), speed, rebound, compression,
                         "validation" if repeat == "3" else "calibration"])
        return rows

    def rejected(self, word, **options):
        code, report = self.fit("never.json", **options)
        self.assertEqual((code, report["status"]), (2, "rejected"))
        self.assertIn(word, report["error"])
        self.assertFalse((self.dir / "never.json").exists())

    def test_known_damper_reaches_the_wheel_unrounded(self):
        for ratio in (0.55, 0.8, 1.0, 1.3):
            code, report = self.fit(f"{ratio}.json", motion_ratio=ratio)
            self.assertEqual(code, 0, report)
            for name, value in fd.EXAMPLE.items():
                self.assertAlmostEqual(report["damper"][name] / value, 1, delta=1e-6)
            saved = json.loads((self.dir / f"{ratio}.json").read_text(encoding="utf-8"))
            wheel = saved["vehicle"]["suspension"][0]
            self.assertEqual({name: wheel[name] for name in fd.EXAMPLE}, report["wheel"])
            for side in fd.FORCE:
                for wheel_speed in (0.001, 0.05, 0.3, 2.0):
                    at_damper = force(report["damper"], side, ratio * wheel_speed)
                    at_wheel = force(wheel, side, wheel_speed)
                    self.assertAlmostEqual(at_wheel / (ratio * at_damper), 1, delta=1e-12)
                    # The same power on both sides of the linkage.
                    self.assertAlmostEqual(at_wheel * wheel_speed / (at_damper * ratio * wheel_speed), 1,
                                           delta=1e-12)

    def test_only_six_numbers_of_one_axle_change(self):
        original = TEMPLATE.read_bytes()
        self.assertEqual(self.fit("front.json")[0], 0)
        code, report = self.fit("both.json", axle="rear", motion_ratio=0.9, template=self.dir / "front.json")
        self.assertEqual(code, 0, report)
        base, front, both = (json.loads(path.read_text(encoding="utf-8"))
                             for path in (TEMPLATE, self.dir / "front.json", self.dir / "both.json"))
        self.assertEqual(front["vehicle"]["suspension"][0], both["vehicle"]["suspension"][0])
        self.assertEqual(front["vehicle"]["suspension"][1], base["vehicle"]["suspension"][1])
        for axle in both["vehicle"]["suspension"]:
            for name in fd.EXAMPLE:
                axle.pop(name)
        self.assertEqual(both, base)
        self.assertEqual(TEMPLATE.read_bytes(), original)

    def created(self, name, *options):
        """A catalog case, written by the program itself."""
        path = self.dir / name
        report = fd.call([fd.program(None, "vms", "vms"), "create", *options, "--out", path, "--json"])
        expected = "full-car-14@1.4.0" if "ioniq5" in options else "full-car-14@1.2.0"
        self.assertEqual(report["model"], expected)
        return path

    def assert_only_the_damper_changed(self, template, axle, model="full-car-14@1.2.0"):
        original = template.read_bytes()
        name = f"fitted-{template.stem}-{axle}.json"
        code, report = self.fit(name, axle=axle, template=template)
        self.assertEqual(code, 0, report)
        self.assertEqual(template.read_bytes(), original)
        index = ("front", "rear").index(axle)
        before, after = json.loads(original), json.loads((self.dir / name).read_bytes())
        self.assertEqual({key: after["vehicle"]["suspension"][index][key] for key in fd.EXAMPLE}, report["wheel"])
        vms = fd.program(None, "vms", "vms")
        resolved = [fd.call([vms, "plan", "-"], case)["input"] for case in (before, after)]
        for old, new in ((before, after), resolved):
            for key in fd.EXAMPLE:
                self.assertNotEqual(old["vehicle"]["suspension"][index].pop(key),
                                    new["vehicle"]["suspension"][index].pop(key))
            self.assertEqual(old, new)
        self.assertEqual(report["case"]["model"], model)
        self.assertEqual(report["case"]["case_id"], before["case_id"])
        self.assertEqual(report["case"]["changed"], [f"/vehicle/suspension/{index}/{key}" for key in report["wheel"]])
        return self.dir / name

    def test_driving_case_keeps_the_vehicle_and_the_commands(self):
        front = self.assert_only_the_damper_changed(DRIVING, "front")
        self.assert_only_the_damper_changed(front, "rear")

    def test_aero_case_keeps_explicit_drag_parameters(self):
        aero = fd.ROOT / "examples/full/aero.json"
        front = self.assert_only_the_damper_changed(aero, "front", "full-car-14@1.3.0")
        self.assert_only_the_damper_changed(front, "rear", "full-car-14@1.3.0")

    def test_reference_case_keeps_variant_and_drag(self):
        path = self.created("reference.json", "--scenario", "lane-double", "--vehicle", "ioniq5")
        front = self.assert_only_the_damper_changed(path, "front", "full-car-14@1.4.0")
        self.assert_only_the_damper_changed(front, "rear", "full-car-14@1.4.0")

    def test_catalog_cases_keep_design_scenario_and_edits(self):
        # Steering, a road profile, and different grip on the two sides.
        for scenario, options in (
                ("lane-double", ("--vehicle", "suv", "--ride", "firm", "--power", "electric", "--drive", "rear")),
                ("rough-broken", ("--vehicle", "pickup", "--seed", "9007199254740993")),
                ("split-brake", ("--vehicle", "hatchback", "--speed-kmh", "47.3", "--duration-s", "3.7"))):
            with self.subTest(scenario):
                path = self.created(f"{scenario}.json", "--scenario", scenario, *options)
                case = json.loads(path.read_text(encoding="utf-8"))
                case["vehicle"]["sprung_mass_kg"] += 12.345678901234567
                case["vehicle"]["suspension"][0]["spring_n_per_m"] *= 1.0123456789
                case["vehicle"]["suspension"][1]["anti_roll_n_per_m"] += 0.1
                edited = self.dir / f"{scenario}-edited.json"
                edited.write_text(json.dumps(case), encoding="utf-8")
                self.assert_only_the_damper_changed(edited, "front")
                self.assert_only_the_damper_changed(edited, "rear")

    def test_a_change_outside_the_damper_is_never_saved(self):
        real = json.dumps

        def altered(value, **options):
            if "indent" in options and "vehicle" in value:
                value = json.loads(real(value))
                value["controls"]["front_steer_deg"] += 1e-9
            return real(value, **options)

        with mock.patch.object(fd.json, "dumps", altered):
            self.rejected("changed outside the damper", template=DRIVING)

    def test_validation_repeats_never_change_the_coefficients(self):
        _, first = self.fit("a.json")
        rows = [r[:2] + [str(float(f) * 1.4) for f in r[2:]] if r[0] == "3" else r for r in self.rows]
        code, second = self.fit("b.json", self.table(rows))
        self.assertEqual(code, 0, second)
        self.assertEqual(first["damper"], second["damper"])
        self.assertEqual((self.dir / "a.json").read_bytes(), (self.dir / "b.json").read_bytes())
        error = [r["damper_axis_fit"]["rebound"]["validation"]["rmse_n"] for r in (first, second)]
        self.assertGreater(error[1], 5 * error[0])

    def test_a_straight_damper_is_reported_as_such(self):
        rows = [self.rows[0]] + [[r[0], r[1], 2000 * float(r[1]), 3000 * float(r[1])] for r in self.rows[1:]]
        code, report = self.fit(source=self.table(rows))
        self.assertEqual(code, 0, report)
        for side in fd.FORCE:
            self.assertTrue(any(text.startswith(side) for text in report["warnings"]), report["warnings"])

    def test_existing_files_are_kept(self):
        self.assertEqual(self.fit()[0], 0)
        before = (self.dir / "case.json").read_bytes(), self.csv.read_bytes()
        self.assertEqual(self.fit()[0], 2)
        self.assertEqual(self.fit(out_case=self.csv)[0], 2)
        self.assertEqual(self.call("--example", self.csv)[0], 2)
        self.assertEqual(((self.dir / "case.json").read_bytes(), self.csv.read_bytes()), before)

    def test_bad_options_are_rejected(self):
        self.rejected("both calibration and validation", validation_repeats="2,3")
        self.rejected("not in the CSV", validation_repeats="4")
        self.rejected("listed twice", calibration_repeats="1,1")
        self.rejected("integers", calibration_repeats="1,b")
        self.rejected("missing: motion_ratio", motion_ratio=None)
        for ratio in ("0", "-0.8", "nan", "inf", "80"):
            self.rejected("motion-ratio", motion_ratio=ratio)
        self.rejected("axle", axle="left")
        self.rejected("full-car-14@1.1.0", template=fd.ROOT / "examples/full/bump.json")
        for version in ("1.0.0", "1.5.0"):
            case = json.loads(DRIVING.read_text(encoding="utf-8"))
            case["model"]["version"] = version
            other = self.dir / "other.json"
            other.write_text(json.dumps(case), encoding="utf-8")
            self.rejected(" or ".join(fd.MODELS), template=other)
        self.rejected("cannot read the template", template=self.dir / "none.json")
        case = json.loads(TEMPLATE.read_text(encoding="utf-8"))
        del case["vehicle"]["suspension"]
        bare = self.dir / "bare.json"
        bare.write_text(json.dumps(case), encoding="utf-8")
        self.rejected("vehicle.suspension", template=bare)

    def test_bad_tables_are_rejected(self):
        def cell(column, value):
            rows = [list(row) for row in self.rows]
            rows[1][column] = value
            return self.table(rows)

        self.rejected("first line", source=self.table([["speed", "force"]]))
        self.rejected("first line", source=self.table([r[::-1] for r in self.rows]))
        self.rejected("integer repeat", source=cell(0, "1.5"))
        self.rejected("three numbers", source=cell(2, ""))
        self.rejected("cells", source=self.table(self.rows[:1] + [self.rows[1] + ["1"]]))
        self.rejected("not mm/s", source=cell(1, "50"))
        self.rejected("speed_mps", source=cell(1, "0"))
        self.rejected("speed_mps", source=cell(1, "nan"))
        self.rejected("positive magnitudes", source=cell(3, "-200"))
        self.rejected("already has", source=self.table(self.rows + [self.rows[1]]))
        kilo = [self.rows[0]] + [r[:2] + [str(float(f) / 1000) for f in r[2:]] for r in self.rows[1:]]
        self.rejected("not kN", source=self.table(kilo))
        few = [r for r in self.rows if r[1] in ("speed_mps", "0.1", "0.4", "0.9")]
        self.rejected("four or more speeds", source=self.table(few))
        # The wheel coefficients must also fit the solver.
        stiff = [self.rows[0]] + [r[:2] + [str(float(f) * 9) for f in r[2:]] for r in self.rows[1:]]
        self.rejected("vms", source=self.table(stiff), motion_ratio=1.0)

    def test_extracted_table_gives_the_same_case(self):
        self.assertEqual(fd.EXTRACTED, "test_repeat source_cycle speed_mps rebound_force_magnitude_N "
                                       "compression_force_magnitude_N role".split())
        self.assertEqual(self.fit("four.json")[0], 0)
        code, report = self.fit("six.json", self.table(self.extracted()))
        self.assertEqual(code, 0, report)
        self.assertEqual((self.dir / "four.json").read_bytes(), (self.dir / "six.json").read_bytes())

    def test_bad_extracted_tables_are_rejected(self):
        def cell(column, value, row=1):
            rows = self.extracted()
            rows[row][column] = value
            return self.table(rows)

        swapped = self.extracted()
        swapped[0][3:5] = swapped[0][4:2:-1]
        self.rejected("in this order", source=self.table(swapped))
        self.rejected("in this order", source=self.table([r[:5] for r in self.extracted()]))
        flip = {"calibration": "validation", "validation": "calibration", "role": "role"}
        self.rejected("is marked validation", source=self.table([r[:5] + [flip[r[5]]] for r in self.extracted()]))
        good = self.table(self.extracted())
        self.rejected("is marked calibration", source=good, calibration_repeats="1", validation_repeats="2")
        self.rejected("is marked validation", source=good, calibration_repeats="1,3", validation_repeats="2")
        self.rejected("two roles", source=cell(5, "validation", row=2))
        self.rejected("role must be", source=cell(5, "test"))
        self.rejected("role must be", source=cell(5, ""))
        self.rejected("source_cycle must be 1", source=cell(1, "0"))
        self.rejected("source_cycle", source=cell(1, "1.5"))
        self.rejected("already has cycle", source=cell(1, "2"))

    def test_repeated_template_keys_are_rejected(self):
        text = TEMPLATE.read_text(encoding="utf-8")
        path = self.dir / "twice.json"
        for key in ('"spring_n_per_m"', '"vehicle"'):
            path.write_text(text.replace(key, f'{key}: 1, {key}', 1), encoding="utf-8")
            self.rejected("repeats a key", template=path)

    def test_arithmetic_and_unexpected_errors_are_json(self):
        tiny = [self.rows[0]] + [[r[0], str(float(r[1]) * 1e-322)] + r[2:] for r in self.rows[1:]]
        self.rejected("", source=self.table(tiny))
        speeds = len(fd.EXAMPLE_SPEEDS)
        zero = {"damper": [{"force_n": 0.0}] * (2 * speeds)}
        with mock.patch.object(fd, "call", return_value=zero), self.assertRaisesRegex(fd.Rejected, "zero force"):
            fd.compare(Path("bench"), fd.EXAMPLE, fd.EXAMPLE, 1.0, fd.EXAMPLE_SPEEDS)
        with mock.patch.object(fd, "to_wheel", side_effect=ZeroDivisionError("division by zero")):
            self.rejected("ZeroDivisionError")
        broken = self.dir / "broken.json"
        for text in ("[]", "null", '{"model": 1}', "{", "[" * 100000):
            broken.write_text(text, encoding="utf-8")
            self.rejected("", template=broken)

    def test_kit_layout_gives_the_same_case(self):
        kit = self.dir / "kit"
        for folder in ("tools", "examples/full"):
            (kit / folder).mkdir(parents=True)
        shutil.copy(fd.__file__, kit / "tools")
        shutil.copy(TEMPLATE, kit / "examples/full")
        bench, vms = (fd.program(None, *names) for names in (("examples/bench", "vms-components"), ("vms", "vms")))
        shutil.copy(bench, kit / f"vms-components{bench.suffix}")
        shutil.copy(vms, kit / f"vms{vms.suffix}")
        self.assertEqual(self.fit()[0], 0)
        done = subprocess.run(
            [sys.executable, "-B", "tools/fit_damper.py", self.csv, "--calibration-repeats", "1,2",
             "--validation-repeats", "3", "--motion-ratio", "0.8", "--axle", "front",
             "--template", "examples/full/advanced.json", "--out-case", "car.json"],
            cwd=kit, capture_output=True, encoding="utf-8")
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertEqual((kit / "car.json").read_bytes(), (self.dir / "case.json").read_bytes())


if __name__ == "__main__":
    unittest.main()
