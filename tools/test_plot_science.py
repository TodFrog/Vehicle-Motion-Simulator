"""Check the Excel and MATLAB files of the signal plots.

    python -B tools/test_plot_science.py

With VMS_REAL_APPS=1 it also opens its own files in a new hidden Excel, read-only, and in `matlab -batch`.
Each run keeps its files in a new folder below .local/ux2-science.
"""
import json
import math
import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import time
import unittest
from unittest.mock import patch
import xml.etree.ElementTree as ET
import zipfile

import plot_excel
import plot_matlab

KEEP = Path(__file__).resolve().parents[1] / ".local/ux2-science"
REAL = os.environ.get("VMS_REAL_APPS") == "1"
NS = {"s": plot_excel.SHEET, "c": plot_excel.DRAWING + "/chart", "a": plot_excel.DRAWING + "/main"}
HOSTILE = "=1+1'); disp(\"x\") %{ </t>&_x0041_ ...\n!calc 한글"

# Excel starts apart from this process, so the script reports the process it created.
EXCEL = r"""
param([string]$Book, [string]$Out)
$ErrorActionPreference = 'Stop'
$before = @(Get-Process EXCEL -ErrorAction SilentlyContinue | ForEach-Object Id)
$excel = New-Object -ComObject Excel.Application
$wb = $null
try {
    Add-Type -Namespace Vms -Name Win -MemberDefinition '[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);'
    $id = [uint32]0
    [void][Vms.Win]::GetWindowThreadProcessId([IntPtr]$excel.Hwnd, [ref]$id)
    if ($id -eq 0 -or $before -contains $id) { throw 'not a new Excel instance' }
    [IO.File]::WriteAllText("$Out\excel.pid", "$id")
    $excel.Visible = $false
    $excel.DisplayAlerts = $false
    $excel.EnableEvents = $false
    $excel.AutomationSecurity = 3
    $no = [Type]::Missing
    # UpdateLinks 0, ReadOnly, not in the list of recent files
    $wb = $excel.Workbooks.Open($Book, 0, $true, $no, $no, $no, $true, $no, $no, $false, $false, $no, $false)
    $charts = @()
    $front = $wb.Worksheets.Item(1)
    foreach ($i in 1..$front.ChartObjects().Count) {
        $chart = $front.ChartObjects($i).Chart
        $series = $chart.SeriesCollection(1)
        [void]$chart.Export("$Out\excel-chart$i.png", 'PNG')
        $title = $chart.ChartTitle.Text
        $chart.ChartTitle.Text = 'edited'
        $charts += @{ title = $title; formula = $series.Formula; points = @($series.Values).Count; edited = $chart.ChartTitle.Text
            x = $chart.Axes(1).AxisTitle.Text; y = $chart.Axes(2).AxisTitle.Text; color = $series.Format.Line.ForeColor.RGB }
    }
    $raw = $wb.Worksheets.Item(2)
    $rows = $raw.UsedRange.Rows.Count
    $bits = @(foreach ($r in 2..[Math]::Min($rows, 200)) { foreach ($c in 1..3) {
        [BitConverter]::DoubleToInt64Bits([double]$raw.Cells.Item($r, $c).Value2).ToString() } })
    $result = @{ readonly = $wb.ReadOnly; sheets = @($wb.Worksheets | ForEach-Object Name); charts = $charts; rows = $rows
        bits = $bits; title = $front.Range('A1').Value2; run = $front.Range('A2').Value2; formula = $front.Range('A1').HasFormula; version = $excel.Version }
    [IO.File]::WriteAllText("$Out\excel.json", ($result | ConvertTo-Json -Depth 5))
} finally {
    if ($wb) { $wb.Close($false) }
    $excel.Quit()
    $front = $raw = $chart = $series = $wb = $null
    [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($excel)
    [GC]::Collect(); [GC]::WaitForPendingFinalizers()
}
"""


def sample(count=101, name="차체 수직가속도", case="과속방지턱 30 km/h", run=None):
    t = [i * 0.01 for i in range(count)]
    return {"case_id": case, "run_id": run, "time_s": t, "signals": [
        {"id": "vertical", "name": name, "unit": "m/s²", "values": [math.sin(7 * x) / 3 for x in t]},
        {"id": "pitch", "name": "피치각", "unit": "°", "values": [-math.cos(3 * x) * 1e-5 for x in t]}]}


def bits(value):
    return struct.unpack("<q", struct.pack("<d", value))[0]


def kill(pid):
    subprocess.run(["taskkill", "/PID", str(pid), "/T", "/F"], capture_output=True)


class Files(unittest.TestCase):
    def setUp(self):
        KEEP.mkdir(parents=True, exist_ok=True)
        self.dir = Path(tempfile.mkdtemp(prefix=f"{self._testMethodName}-", dir=KEEP))

    def excel(self, data):
        path = self.dir / "figure.xlsx"
        plot_excel.write_excel(data, path)
        with zipfile.ZipFile(path) as package:
            self.assertIsNone(package.testzip())
            return {n: ET.fromstring(package.read(n)) for n in package.namelist()}

    def column(self, sheet, letter):
        return [float(c.find("s:v", NS).text) for c in sheet.iterfind(".//s:c", NS)
                if re.fullmatch(letter + r"\d+", c.get("r")) and c.find("s:v", NS) is not None]

    def test_excel_holds_every_value(self):
        data = sample()
        files = self.excel(data)
        raw = files["xl/worksheets/sheet2.xml"]
        self.assertEqual(self.column(raw, "A"), data["time_s"])
        self.assertEqual(self.column(raw, "B"), data["signals"][0]["values"])
        self.assertEqual(self.column(raw, "C"), data["signals"][1]["values"])
        refs = [f.text for f in files["xl/charts/chart2.xml"].iterfind(".//c:f", NS)]
        self.assertEqual(refs, ["'원본'!$C$1", "'원본'!$A$2:$A$102", "'원본'!$C$2:$C$102"])

    def test_excel_text_is_never_a_formula(self):
        files = self.excel(sample(name=HOSTILE, case=HOSTILE))
        for name, root in files.items():
            if "worksheets/sheet" in name and name.endswith(".xml"):
                self.assertEqual(root.findall(".//s:f", NS), [])
        shown = files["xl/worksheets/sheet1.xml"].find(".//s:t", NS).text
        self.assertEqual(shown, HOSTILE.replace("_x0041_", "_x005F_x0041_"))

    def test_both_files_name_the_run(self):
        for i, (run, line, state) in enumerate([("run-7f3a'); x", "기록 run-7f3a'); x", "저장된 기록"),
                                                (None, "미리 계산 · 저장 전", "미리 계산 · 저장 전")]):
            data = sample(run=run)
            path = self.dir / f"vms_plot{i}.m"
            plot_matlab.write_matlab(data, path)
            self.assertIn(f"vms_run = {plot_matlab.quoted(line)};\n", path.read_text("utf-8"))
            pages = dict(plot_excel.parts(data))
            texts = [t.text for t in ET.fromstring("".join(pages["xl/worksheets/sheet1.xml"])).iterfind(".//s:t", NS)]
            self.assertEqual(texts, [data["case_id"], line])
            texts = [t.text for t in ET.fromstring("".join(pages["xl/worksheets/sheet3.xml"])).iterfind(".//s:t", NS)]
            self.assertEqual(texts[2:6], ["저장 여부", state, "기록 ID", run or "없음"])

    def test_a_long_signal_keeps_its_peaks(self):
        data = sample(50_001)
        values = data["signals"][0]["values"]
        values[31_234], values[31_235] = 99.0, -99.0
        files = self.excel(data)
        self.assertEqual(self.column(files["xl/worksheets/sheet2.xml"], "B"), values)
        time_s, shown = (self.column(files["xl/worksheets/sheet3.xml"], c) for c in "AB")
        self.assertLessEqual(len(shown), plot_excel.CHART_POINTS)
        self.assertEqual((max(shown), min(shown)), (99.0, -99.0))
        self.assertEqual((time_s[0], time_s[-1]), (data["time_s"][0], data["time_s"][-1]))
        self.assertEqual(time_s, sorted(time_s))

    def test_same_signal_twice_and_one_sample(self):
        data = sample(1)
        data["signals"][1] = data["signals"][0]
        self.excel(data)
        plot_matlab.write_matlab(data, self.dir / "vms_plot.m")

    def test_failures_leave_files_alone(self):
        bad = sample()
        bad["signals"][1]["values"][50] = math.nan
        for write in plot_excel.write_excel, plot_matlab.write_matlab:
            path = self.dir / write.__name__
            with self.assertRaises(ValueError):
                write(bad, path)
            self.assertFalse(path.exists())
            path.write_bytes(b"mine")
            with self.assertRaises(FileExistsError):
                write(sample(), path)
            self.assertEqual(path.read_bytes(), b"mine")
        with patch.object(plot_excel, "MAX_ROWS", 101), self.assertRaisesRegex(ValueError, "101개"):
            plot_excel.write_excel(sample(), self.dir / "rows.xlsx")
        self.assertFalse((self.dir / "rows.xlsx").exists())

    def test_matlab_text_and_numbers(self):
        data = sample(2345, name=HOSTILE, case=HOSTILE)
        path = self.dir / "vms_plot.m"
        plot_matlab.write_matlab(data, path)
        text = path.read_text("utf-8")
        title = next(x for x in text.split("\n") if x.startswith("vms_title"))
        self.assertRegex(title, r"^vms_title = '(?:[^']|'')*';$")
        rows = [tuple(map(float, x.split(", "))) for x in text.split("\n") if re.match(r"-?\d", x)]
        self.assertEqual(rows, list(zip(data["time_s"], *(s["values"] for s in data["signals"]))))

    @unittest.skipUnless(REAL, "VMS_REAL_APPS=1 opens Excel")
    def test_real_excel(self):
        for count, case, run in (101, HOSTILE, None), (50_001, "긴 신호", "run-7f3a"):
            with self.subTest(count=count):
                out = self.dir / str(count)
                out.mkdir()
                data = sample(count, case=case, run=run)
                plot_excel.write_excel(data, out / "figure.xlsx")
                (out / "open.ps1").write_text(EXCEL, "utf-8-sig")
                command = ["powershell", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File",
                           str(out / "open.ps1"), "-Book", str(out / "figure.xlsx"), "-Out", str(out)]
                try:
                    done = subprocess.run(command, capture_output=True, timeout=120)
                except subprocess.TimeoutExpired:
                    if (out / "excel.pid").exists():
                        kill((out / "excel.pid").read_text())
                    raise
                self.assertEqual(done.returncode, 0, done.stderr.decode(errors="replace"))
                seen = json.loads((out / "excel.json").read_text("utf-8"))
                self.assertTrue(seen["readonly"])
                self.assertEqual((seen["title"], seen["formula"]), (case, False))
                self.assertEqual(seen["run"], plot_excel.record(data))
                self.assertEqual(seen["rows"], count + 1)
                self.assertEqual([c["title"] for c in seen["charts"]], [s["name"] for s in data["signals"]])
                self.assertEqual([c["edited"] for c in seen["charts"]], ["edited"] * 2)
                self.assertEqual([(c["x"], c["y"]) for c in seen["charts"]],
                                 [("시간 (s)", plot_excel.label(s)) for s in data["signals"]])
                self.assertEqual([c["color"] for c in seen["charts"]],
                                 [int.from_bytes(bytes.fromhex(c), "little") for c in plot_excel.COLORS])
                self.assertTrue(all(c["formula"].startswith("=SERIES(") for c in seen["charts"]))
                if count == 101:
                    self.assertEqual([c["points"] for c in seen["charts"]], [count] * 2)
                rows = list(zip(data["time_s"], *(s["values"] for s in data["signals"])))[:199]
                self.assertEqual([int(b) for b in seen["bits"]], [bits(v) for row in rows for v in row])

    @unittest.skipUnless(REAL, "VMS_REAL_APPS=1 starts MATLAB")
    def test_real_matlab(self):
        data = sample(50_001, name=HOSTILE, case=HOSTILE, run="run-7f3a")
        plot_matlab.write_matlab(data, self.dir / "vms_plot.m")
        rows = zip(data["time_s"], *(s["values"] for s in data["signals"]))
        (self.dir / "expected.bin").write_bytes(b"".join(struct.pack("<3d", *row) for row in rows))
        self.matlab("vms_png=true;run('vms_plot.m')")
        png = self.dir / "figure.png"
        self.assertEqual(png.read_bytes()[:8], b"\x89PNG\r\n\x1a\n")
        before = png.read_bytes()
        # The values are the same to the last bit, and a second run refuses to replace the picture.
        self.matlab("f=fopen('expected.bin');e=fread(f,[3 Inf],'double=>double').';fclose(f);vms_png=true;"
                    "try,run('vms_plot.m');catch x,assert(strcmp(x.identifier,'vms:exists'));end;"
                    "assert(isequal(e,vms_data))")
        self.assertEqual(png.read_bytes(), before)

    def matlab(self, command):
        start = time.time()
        with open(self.dir / "matlab.log", "ab") as log:
            process = subprocess.Popen(["matlab", "-batch", command], cwd=self.dir, stdin=subprocess.DEVNULL,
                                       stdout=log, stderr=log)
            try:
                code = process.wait(timeout=240)
            except subprocess.TimeoutExpired:
                kill(process.pid)
                raise
        print(f"matlab {time.time() - start:.1f}s", flush=True)
        self.assertEqual(code, 0, (self.dir / "matlab.log").read_text("utf-8", errors="replace")[-2000:])


if __name__ == "__main__":
    unittest.main()
