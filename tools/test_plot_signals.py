"""Run plot_signals.py as the app does: from a private folder with -I.

    python -B tools/test_plot_signals.py

Needs matplotlib and numpy (requirements-plot.txt). The Excel and MATLAB modules
are replaced by small stand-ins, so only the shared entry is tested here.
"""
import json
import math
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import plot_signals as plot

SCRIPT = Path(plot.__file__).resolve()
STAND_IN = """import json
def {name}(data, path):
    with open(path, "x", encoding="utf-8") as f:
        json.dump(data, f)
"""


def sample(count=4001, step=0.005):
    time = [i * step for i in range(count)]
    return {
        "case_id": "아이오닉 5 · 과속방지턱 30 km/h",
        "run_id": "sample-0001",
        "time_s": time,
        "signals": [
            {"id": "vertical", "name": "차체 수직가속도", "unit": "m/s²",
             "values": [6 * math.exp(-0.8 * abs(t - 3)) * math.sin(9 * (t - 3)) for t in time]},
            {"id": "load", "name": "앞바퀴 수직하중", "unit": "N",
             "values": [4800 + 1500 * math.exp(-1.1 * abs(t - 3)) * math.cos(14 * (t - 3))
                        for t in time]},
        ],
    }


class PlotSignals(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.dir = Path(folder.name)
        shutil.copy(SCRIPT, self.dir)

    def run_cli(self, data, engine="matplotlib", output="figure.png", before=None):
        raw = data if isinstance(data, bytes) else json.dumps(data).encode()
        (self.dir / "input.json").write_bytes(raw)
        script = ["plot_signals.py"]
        if before:
            script = ["-c", f"import sys,runpy\n{before}\nsys.argv=sys.argv[1:]\n"
                            "runpy.run_path(sys.argv[0],run_name='__main__')", "plot_signals.py"]
        return subprocess.run(
            [sys.executable, "-I", "-B", "-X", "utf8", *script, "--input", "input.json",
             "--engine", engine, "--output", output],
            cwd=self.dir, capture_output=True, encoding="utf-8", timeout=120)

    def refuses(self, code, words, *args, **kwargs):
        done = self.run_cli(*args, **kwargs)
        self.assertEqual(done.returncode, code, done.stderr)
        self.assertIn(words, done.stderr)
        self.assertNotIn("Traceback", done.stderr)
        return done

    def test_korean_png(self):
        done = self.run_cli(sample())
        self.assertEqual((done.returncode, done.stderr), (0, ""))
        png = (self.dir / "figure.png").read_bytes()
        self.assertEqual(png[:8], b"\x89PNG\r\n\x1a\n")
        self.assertEqual(struct.unpack(">II", png[16:24]), (1600, 1000))
        self.assertEqual({p.name for p in self.dir.iterdir()},
                         {"plot_signals.py", "input.json", "figure.png"})

    def test_many_samples_duplicates_and_awkward_values(self):
        data = sample(200_000, 0.001)
        data["run_id"] = None
        data["signals"][1] = data["signals"][0]
        self.assertEqual(self.run_cli(data).returncode, 0)
        data = sample(2)
        data["case_id"] = "가" * 500
        data["signals"][0].update(name=r"$\frac{ =1+1", unit="$x$", values=[0, 0])
        data["signals"][1].update(name="", unit="", values=[1e-300, 1e300])
        done = self.run_cli(data, output="second.png")
        self.assertEqual((done.returncode, done.stderr), (0, ""))

    def test_extremes_are_readable(self):
        cases = {
            (3624.2, 12346): ("3,624", "12,346"),
            (-12345.6, 123456.7): ("-12,346", "123,457"),
            (12346, 12346): ("12,346", "12,346"),
            (12345.61, 12346.02): ("12,345.6100", "12,346.0200"),
            (-5.2391, 5.2391): ("-5.24", "5.24"),
            (-0.0001, 9.8): ("0.000", "9.800"),
            (0, 0): ("0", "0"),
            (0, 9_999_999): ("0", "9,999,999"),
            (0, 2.5e7): ("0.000e+00", "2.500e+07"),
            (0, 2.5e-6): ("0.000e+00", "2.500e-06"),
        }
        for (low, high), words in cases.items():
            with self.subTest(low=low, high=high):
                self.assertEqual(plot.extremes(low, high), words)

    def test_caption_tells_saved_from_unsaved(self):
        data = sample(5)
        self.assertTrue(plot.caption(data).startswith("기록 sample-0001 · 전체 표본 5개"))
        for run in (None, ""):
            data["run_id"] = run
            self.assertTrue(plot.caption(data).startswith("미리 계산 · 저장 전 · 전체 표본 5개"))
            self.assertNotIn("기록", plot.caption(data))

    def test_envelope_keeps_ends_and_peaks(self):
        import numpy as np
        time, values = np.arange(40_000.), np.zeros(40_000)
        values[12_345], values[31_111] = 9, -7
        t, v = plot.envelope(time, values)
        self.assertLessEqual(len(t), 2 * plot.BINS + 2)
        self.assertEqual((t[0], t[-1]), (0, 39_999))
        self.assertEqual((t[v.argmax()], t[v.argmin()]), (12_345, 31_111))
        self.assertTrue((np.diff(t) > 0).all())

    def test_existing_output_stays(self):
        (self.dir / "figure.png").write_bytes(b"mine")
        self.refuses(plot.EXISTS, "이미 있습니다", sample(10))
        self.assertEqual((self.dir / "figure.png").read_bytes(), b"mine")

    def test_engine_and_suffix(self):
        for engine, right in plot.SUFFIX.items():
            for suffix in (".png", ".xlsx", ".m", ".PNG", ""):
                if suffix != right:
                    with self.subTest(engine=engine, suffix=suffix):
                        with self.assertRaises(plot.PlotError) as e:
                            plot.draw(Path("none.json"), engine, self.dir / f"a{suffix}")
                        self.assertEqual(e.exception.code, plot.BAD_INPUT)
        self.refuses(2, "확장자", sample(10), output="figure.xlsx")
        self.refuses(2, "invalid choice", sample(10), engine="gnuplot")

    def test_wrong_input(self):
        def changed(edit):
            data = sample(5)
            edit(data)
            return data
        cases = {
            "객체가 아닙니다": [],
            "run_id": changed(lambda d: d.pop("run_id")),
            "2개 이상": changed(lambda d: d.update(time_s=[0])),
            "증가하지": changed(lambda d: d.update(time_s=[0, 1, 1, 2, 3])),
            "신호 2개": changed(lambda d: d["signals"].pop()),
            "시간 5개와": changed(lambda d: d["signals"][0]["values"].pop()),
            "유한한": changed(lambda d: d["signals"][0]["values"].__setitem__(2, math.nan)),
            "숫자가 아닙니다": changed(lambda d: d["signals"][0]["values"].__setitem__(2, None)),
            "문자열이": changed(lambda d: d["signals"][1].update(name=3)),
        }
        for words, data in cases.items():
            with self.subTest(words):
                with self.assertRaisesRegex(plot.PlotError, words) as e:
                    plot.validate(json.loads(json.dumps(data)))
                self.assertEqual(e.exception.code, plot.BAD_INPUT)
        self.refuses(2, "JSON", b"{")
        self.refuses(2, "JSON", b"\xff\xfe")
        self.assertFalse((self.dir / "figure.png").exists())

    def test_missing_packages(self):
        for name in ("matplotlib", "numpy"):
            with self.subTest(name):
                self.refuses(plot.NO_MODULE, "설치된 Python", sample(10),
                             before=f"sys.modules[{name!r}]=None")
        self.refuses(plot.NO_MODULE, "plot_excel", sample(10), "excel", "figure.xlsx")

    def test_other_engines_get_clean_data(self):
        data = sample(5)
        data["case_id"] = "a\nsystem('x') b\ud800‮"
        data["extra"] = 1
        for engine, function, output in (("excel", "write_excel", "figure.xlsx"),
                                         ("matlab", "write_matlab", "vms_plot.m")):
            (self.dir / f"plot_{engine}.py").write_text(STAND_IN.format(name=function))
            done = self.run_cli(data, engine, output)
            self.assertEqual((done.returncode, done.stderr), (0, ""))
            got = json.loads((self.dir / output).read_text(encoding="utf-8"))
            self.assertEqual(set(got), {"case_id", "run_id", "time_s", "signals"})
            self.assertEqual(got["case_id"], "a system('x') b")
            self.assertEqual(got["signals"], data["signals"])


if __name__ == "__main__":
    unittest.main()
