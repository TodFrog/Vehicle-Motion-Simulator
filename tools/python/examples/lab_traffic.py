"""Replay a vms-traffic@1 recording around a VMS car and report what its radar saw.

    python tools/python/examples/lab_traffic.py --vms vms.exe --traffic lead.csv --out lead-session.json

Needs vms 0.5. The recorded vehicles do not react to the VMS car.
"""
import argparse
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from vmslink import Traffic, VmsClient  # noqa: E402


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--vms", help="vms program. Default: VMS_EXE or the unpacked kit")
    p.add_argument("--traffic", required=True)
    p.add_argument("--out", required=True, help="new session file")
    p.add_argument("--runs-dir", default="runs")
    p.add_argument("--speed-kmh", type=float, default=30.0)
    p.add_argument("--acc", action="store_true", help="add the sample cruise controller")
    a = p.parse_args()
    vms = VmsClient(a.vms, a.runs_dir)
    case = vms.create("bump-both", speed_kmh=a.speed_kmh, duration_s=Traffic.read(a.traffic).duration_us / 1e6)
    case["case_id"], case["road"]["height_m"] = "lab-traffic", 0.0
    made = vms.lab_init(case, a.out, traffic=a.traffic, sensors=1, acc=a.acc)
    done = vms.lab(a.out)
    again = vms.lab(done["run_dir"], check=True)
    print(json.dumps({"run_dir": done["run_dir"], "stored": again["status"], "notes": made["notes"],
                      "warnings": done["warnings"], "stats": done["stats"], "timing": done["timing"]},
                     ensure_ascii=False))


if __name__ == "__main__":
    main()
