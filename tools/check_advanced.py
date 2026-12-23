"""Grids, CLI access and the contact time-grid study for benchmark_advanced.py."""
from datetime import datetime, timezone
from hashlib import sha256
import json
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from time import perf_counter

import numpy as np

ROOT = Path(__file__).resolve().parents[1]
EXAMPLES = ROOT / "examples/full"
MODEL = "full-car-14@1.1.0"
SPRING = "/vehicle/suspension/0/spring_n_per_m"
TIRE = "/vehicle/tire/1/stiffness_y"
# Same endpoints across medium and large grids. Last axis varies fastest.
GRIDS = [
    ("advanced", 500, 1, ["/speed_kmh=54"]),
    ("advanced", 500, 128, ["/speed_kmh=36:54:8", SPRING+"=26000:36000:4", TIRE+"=12:18:4"]),
    ("advanced", 500, 1024, ["/speed_kmh=36:54:16", SPRING+"=26000:36000:8", TIRE+"=12:18:8"]),
    ("rough", 500, 32, ["/speed_kmh=54:72:8", SPRING+"=26000:36000:4"]),
    ("contact", 250, 4, ["/speed_kmh=66,72", "/controls/brake_nm=1500,1800"]),
    ("contact", 1000, 4, ["/speed_kmh=66,72", "/controls/brake_nm=1500,1800"]),
    ("lateral", 500, 32, ["/speed_kmh=36:54:8", "/controls/front_steer_deg=-2,-1,1,2"]),
    ("slip", 500, 8, ["/speed_kmh=40,50,60,70", "/controls/front_steer_deg=-2,2"]),
]
ERRORS = (ValueError, OSError, KeyError, TypeError, IndexError, subprocess.SubprocessError)


def utc():
    return datetime.now(timezone.utc).isoformat()


def require(ok, message):
    if not ok:
        raise ValueError(message)


def cli(exe, *args, case=None, cwd=ROOT):
    payload = None if case is None else json.dumps(case, allow_nan=False).encode()
    start = perf_counter()
    p = subprocess.run([exe, *args, "--json"], cwd=cwd, input=payload,
                       capture_output=True, timeout=420)
    wall = (perf_counter() - start) * 1000
    require(p.returncode == 0, f"exit {p.returncode}: {(p.stdout or p.stderr)[:3000].decode('utf8','replace')}")
    return json.loads(p.stdout), wall


def source_case(name, step):
    data = (EXAMPLES / (name+".json")).read_bytes()
    case = json.loads(data)
    require(case["solver"]["method"] == "ros2w", "unexpected base method")
    case["solver"]["step_us"] = step
    return case, sha256(data).hexdigest()


def contact_trace(exe, cwd, step, method, row):
    case, row["source_sha256"] = source_case("contact", step)
    case["solver"]["method"] = method
    require(case["solver"]["duration_us"] == 500000, "contact duration changed")
    run, row["run_wall_ms"] = cli(exe, "run", "-", case=case, cwd=cwd)
    n = 500000//step+1
    row.update(samples=n, plan_hash=run["plan_hash"], summary=run["summary"])
    require(run["backend"] == "cpu" and run["precision"] == "f64" and run["samples"] == n,
            "wrong contact receipt")
    filename = f"{method}-{step}.csv"
    receipt, _ = cli(exe, "export", run["run_id"], "--out", filename, cwd=cwd)
    require(receipt["samples"] == n, "export length")
    path = cwd / filename
    row["trace_sha256"] = sha256(path.read_bytes()).hexdigest()
    with path.open(encoding="utf8") as f:
        keys = f.readline().strip().split(",")
        raw = np.loadtxt(f, delimiter=",")
    require(len(set(keys)) == 80 and raw.shape == (n, 80) and np.isfinite(raw).all(), "bad trace")
    times = raw[:, keys.index("time_s")]
    require(np.max(np.abs(times-np.arange(n)*step/1e6)) < 1e-12, "time grid mismatch")
    if method == "ros2w":
        hits = row["intervals_at_limit"] = run["summary"]["integration"]["intervals_at_limit"]
        require((hits > 0) == ("warning" in run["summary"]), "inconsistent integration warning")
    cols = ["body_az_mps2"] + [w+"_"+field for field in ("tire_fz_n","tire_fx_n","tire_fy_n",
            "spin_rad_s","compression_m","road_m") for w in ("fl","fr","rl","rr")]
    return {k: raw[::1000//step, keys.index(k)] for k in cols}


def compare_contact(exe):
    study = dict(common_step_us=1000, samples=501, reference="same force law, CPU f64 RK4 25 us",
                 runs=[], status="passed")
    ref = None
    with TemporaryDirectory(dir=ROOT/"target", prefix="vms04-advanced-pilot-") as tmp:
        for step in (25, 1000, 500, 250, 125):
            method = "rk4" if step == 25 else "ros2w"
            row = dict(step_us=step, method=method)
            study["runs"].append(row)
            try:
                data = contact_trace(exe, Path(tmp), step, method, row)
                if method == "rk4":
                    ref = data
                    continue
                require(ref is not None, "reference failed")
                stats = row["common_grid"] = {}
                for key, actual in data.items():
                    delta = actual-ref[key]
                    i = int(np.argmax(np.abs(delta)))
                    peak = float(np.max(np.abs(actual)))
                    baseline = float(np.max(np.abs(ref[key])))
                    stats[key] = dict(max_abs_error=float(abs(delta[i])), at_ms=i,
                                      rms_error=float(np.sqrt(np.mean(delta**2))),
                                      abs_peak=peak, reference_abs_peak=baseline,
                                      abs_peak_difference=abs(peak-baseline))
                row["max_abs_error"] = {k: max(v["max_abs_error"] for f,v in stats.items() if f.endswith(k))
                    for k in ("body_az_mps2","tire_fz_n","tire_fx_n","tire_fy_n","spin_rad_s","compression_m","road_m")}
            except ERRORS as exc:
                row["error"] = str(exc)
                study["status"] = "failed"
    return study
