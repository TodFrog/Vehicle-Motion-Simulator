"""Reconstruct the exported bump and execute the ASAM OpenDRIVE Checker in a temporary directory."""
from bisect import bisect_right
from collections import Counter
from importlib.metadata import version
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
CASE = ROOT / "examples/quarter/bump.json"
EXE = ROOT / "target/release/vms.exe"


def require(flag, message):
    if not flag:
        raise RuntimeError(message)


def run_qc(path):
    result_path = path.with_suffix(".xqar")
    config_path = path.with_suffix(".xml")
    config = ET.Element("Config")
    ET.SubElement(config, "Param", name="InputFile", value=str(path))
    bundle = ET.SubElement(config, "CheckerBundle", application="xodrBundle")
    ET.SubElement(bundle, "Param", name="resultFile", value=str(result_path))
    config_path.write_bytes(ET.tostring(config))
    subprocess.run([sys.executable, "-m", "qc_opendrive.main", "-c", str(config_path)],
                   check=True, timeout=90, cwd=path.parent, stdout=subprocess.DEVNULL)
    report = ET.parse(result_path)
    checks = list(report.iter("Checker"))
    counts = Counter(c.get("status") for c in checks)
    require(counts["completed"] > 0 and len(checks) == counts["completed"] + counts["skipped"],
            "internal error or missing checks")
    require(any(c.get("checkerId", "").endswith("xml_valid_schema") and c.get("status") == "completed"
                for c in checks), "schema validation was not executed")
    for c in checks:
        if c.get("status") == "skipped":
            require("Version" in c.get("summary", ""), "unexpected skip reason")
    require(not list(report.iter("Issue")), "ASAM checker reported an issue")
    return dict(counts)


def check_geometry(path, revision):
    road = json.loads(CASE.read_text(encoding="utf-8"))["road"]
    start, height, length = (road[k] for k in ("front_distance_m", "height_m", "length_m"))
    tree = ET.parse(path)
    header = tree.find("header")
    require(header.get("revMajor") + "." + header.get("revMinor") == revision, "wrong revision")
    require(len(tree.findall("road")) == 1 and tree.find("road/planView/geometry/line") is not None,
            "expected a straight road")
    widths = tree.findall(".//lane/width")
    require(len(widths) == 2 and all(float(w.get("a")) == 3.5 for w in widths), "lane width mismatch")
    records = tree.findall("road/elevationProfile/elevation")
    knots = [float(e.get("s")) for e in records]
    require(knots[0] == 0.0 and all(a < b for a, b in zip(knots, knots[1:])), "unordered profile")
    require(knots[1] == start and knots[-1] == start + length, "bump limits changed")
    poly = [tuple(float(e.get(k)) for k in "abcd") for e in records]

    def value(index, x):
        a, b, c, d = poly[index]
        dx = x - knots[index]
        return a + dx * (b + dx * (c + dx*d)), b + dx * (2*c + 3*dx*d)

    for i in range(1, len(knots)):
        left, right = value(i-1, knots[i]), value(i, knots[i])
        require(all(abs(a-b) < 1e-12 for a, b in zip(left, right)), "discontinuous profile")
    peak = start + 0.5*length
    require(abs(value(bisect_right(knots, peak)-1, peak)[0] - height) < 1e-12, "height mismatch")
    max_error = 0.0
    for i in range(10001):
        x = start - 0.25 + (length + 0.5)*i/10000
        z = value(bisect_right(knots, x)-1, x)[0]
        target = (height/2 * (1 - math.cos(2*math.pi*(x-start)/length))
                  if start <= x <= start + length else 0.0)
        max_error = max(max_error, abs(z-target))
    require(max_error < 4e-8, "maximum height error exceeded 40 nm")
    return max_error


def main():
    print("asam-qc-opendrive", version("asam-qc-opendrive"))
    with tempfile.TemporaryDirectory(prefix="vms-road-") as tmp:
        for rev in ("1.4", "1.6"):
            path = Path(tmp) / f"quarter-{rev}.xodr"
            subprocess.run([str(EXE), "export-road", str(CASE), "--revision", rev, "--out", str(path)],
                           check=True, timeout=15, cwd=tmp, stdout=subprocess.DEVNULL)
            print(json.dumps({"revision": rev, "max_abs_height_error_m": check_geometry(path, rev),
                              "checks": run_qc(path)}))
    print("PASS: schema and synthetic road shape")


if __name__ == "__main__":
    main()
