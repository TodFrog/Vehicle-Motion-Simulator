"""Run a VMS coast at 30 km/h and measure the bumper gap to a recorded lead car.

    set PYTHONPATH=tools/python
    python tools/python/examples/lead_gap.py --vms vms.exe --traffic lead.csv --runs-dir runs

The recording is replayed: the lead car does not react to the VMS car.
"""
import argparse
import json
import math
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from vmslink import Traffic, VmsClient  # noqa: E402


def gaps(trace, traffic, actor, front_m, half_width_m=0.9):
    """Bumper gap [m] at every traffic sample while the actor is ahead in our path, else None."""
    step = round(trace["time_s"][1] * 1e6)
    values = []
    for tick in range(len(traffic.frames)):
        t_us = tick * traffic.step_us
        if t_us // step >= len(trace):
            break
        i = t_us // step
        if t_us % step:
            raise ValueError("the traffic step must be a multiple of the VMS step")
        row = traffic.frames[tick].get(actor)
        if row is None:
            values.append(None)
            continue
        c, s = math.cos(trace["yaw_rad"][i]), math.sin(trace["yaw_rad"][i])
        dx, dy = row.x_m - trace["x_m"][i], row.y_m - trace["y_m"][i]
        ahead, left = c * dx + s * dy, c * dy - s * dx
        gap = ahead - row.length_m / 2 - front_m
        values.append(gap if gap > 0 and abs(left) < half_width_m + row.width_m / 2 else None)
    return values


def main():
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--vms", help="vms program. Default: VMS_EXE or the unpacked kit")
    p.add_argument("--traffic", required=True)
    p.add_argument("--actor", default="lead")
    p.add_argument("--runs-dir", default="runs")
    a = p.parse_args()
    traffic = Traffic.read(a.traffic)
    vms = VmsClient(a.vms, a.runs_dir)
    case = vms.create("bump-both", speed_kmh=30, duration_s=traffic.duration_us / 1e6)
    case["road"]["height_m"] = 0.0
    case["case_id"] = "lead-gap"
    size = next(v["size"] for v in vms.catalog()["vehicles"] if v["id"] == "sedan")
    # Assumes equal overhangs. The trace position is the center of gravity.
    front = case["vehicle"]["a_m"] + (size["length_m"] - size["wheelbase_m"]) / 2
    done = vms.run(case, plan_hash=vms.plan(case)["plan_hash"])
    values = gaps(vms.trace(done["run_id"]), traffic, a.actor, front)
    seen = [v for v in values if v is not None]
    print(json.dumps({"run_id": done["run_id"], "actor": a.actor, "samples": len(values),
                      "seen": len(seen), "first_gap_m": values[0], "last_gap_m": values[-1],
                      "min_gap_m": min(seen, default=None)}))


if __name__ == "__main__":
    main()
