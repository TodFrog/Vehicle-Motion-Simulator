"""Full-car CPU/GPU summaries and a separate contact time-grid study, VMS 0.3."""
import argparse
from datetime import datetime, timezone
from hashlib import sha256
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import sys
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


def benchmark(exe, item, repeats):
    name, step, count, axes = item
    row = dict(case=name, step_us=step, count=count, axes=axes, started_utc=utc(), status="failed")
    start = perf_counter()
    try:
        case, row["source_sha256"] = source_case(name, step)
        steps, rem = divmod(case["solver"]["duration_us"], step)
        require(rem == 0, "nonintegral duration")
        row["steps_per_case"] = steps
        row["total_steps_per_pass"] = count*steps
        args = ["-", "--budget", "throughput", "--max-cases", str(count)]
        for axis in axes:
            args.extend(["--axis", axis])
        data, row["paired_cli_wall_ms"] = cli(exe, "benchmark", *args, "--repeat", str(repeats), case=case)
        cmp = row["comparison"] = data["comparison"]
        row["grid_hash"] = data["grid_hash"]
        row["profile"] = data["profile"]
        row["expanded_axes"] = data["axes"]
        require(data["status"] == "completed" and data["model"] == MODEL
                and data["app_version"] == "0.3.0" and data["count"] == cmp["cases"] == count
                and data["steps_per_case"] == cmp["steps_per_case"] == steps
                and data["step_us"] == cmp["step_us"] == step, "wrong grid")
        for backend in ("cpu", "gpu"):
            times = cmp[backend+"_ms"]
            require(len(times) == repeats and all(math.isfinite(x) and x > 0 for x in times)
                    and math.isclose(median(times), cmp[backend+"_median_ms"]), "bad repeat timing")
        require(math.isclose(cmp["gpu_cold_ms"], cmp["device_setup_ms"]+cmp["gpu_first_dispatch_ms"]),
                "missing GPU setup")
        failed = cmp["cases_outside_tolerance"]
        require(0 <= failed <= count and (failed == 0) == cmp["within_tolerance"]
                == (cmp["max_abs_error"]["max_scaled_error"] <= 1), "inconsistent verdict")
        require(len(cmp["outside_indices"]) == min(32, failed), "unexpected failure index count")
        row["outside_indices_clipped"] = failed > 32
        row["warnings"] = cmp.get("refinement_warnings", [])
        row["status"] = "outside_tolerance" if failed else ("warning" if row["warnings"] else "passed")
        if count == 1024:
            # Each top-1 sweep includes process startup, materialization and JSON.
            # The GPU sweep also includes the production CPU candidate checks.
            row["fresh_cli"] = {}
            for mode in ("cpu", "gpu", "auto"):
                trial = row["fresh_cli"][mode] = {}
                try:
                    sweep, trial["wall_ms"] = cli(exe, "sweep", *args, "--backend", mode,
                                                 "--grid-hash", row["grid_hash"], "--top", "1", case=case)
                    compute = trial["compute"] = sweep["compute"]
                    trial["candidate"] = sweep["rows"][0]
                    require(sweep["grid_hash"] == row["grid_hash"]
                            and (compute["backend"] == mode or mode == "auto")
                            and compute["selected_index"] == trial["candidate"]["index"], "wrong sweep")
                    if compute["backend"] == "gpu":
                        require(compute["rechecks_passed"] and any(
                            c["index"] == compute["selected_index"] for c in compute["cpu_rechecks"]),
                            "CPU candidate check failed")
                except ERRORS as exc:
                    trial["error"] = str(exc)
                    row["status"] = "failed"
    except ERRORS as exc:
        row.update(status="failed", error=str(exc))
    row["elapsed_ms"] = (perf_counter()-start)*1000
    return row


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
    with TemporaryDirectory(dir=ROOT/"target", prefix="vms03-advanced-pilot-") as tmp:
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


def audit(exe, repeats):
    report = dict(started_utc=utc(), repeat_after_cold=repeats, results=[], failures=[],
                  scope="full-car-14@1.1.0 grid summaries and endpoint state",
                  timing="Alternating CPU/GPU passes. Cold GPU includes device setup. Warm includes upload, wait and readback. Paired CLI wall covers all passes. Fresh top-1 CLI trials are single observations.",
                  tolerance="vms-compute Deviation::within_limits, max_scaled_error <= 1 over all cases and passes. Refinement warnings tracked separately.")
    start = perf_counter()
    try:
        report["exe_sha256"] = sha256(exe.read_bytes()).hexdigest()
        report["version"] = cli(exe, "version")[0]["app_version"]
        report["devices"] = cli(exe, "devices")[0]
        require(report["version"] == "0.3.0", "wrong VMS version")
        for item in GRIDS:
            row = benchmark(exe, item, repeats)
            report["results"].append(row)
            print(item[:3], row["status"], row.get("error",""), round(row["elapsed_ms"]), "ms",
                  file=sys.stderr, flush=True)
            if row["status"] in ("failed","outside_tolerance"):
                report["failures"].append(item[:3])
        report["contact"] = compare_contact(exe)
        if report["contact"]["status"] == "failed":
            report["failures"].append("contact integration study")
        require(sha256(exe.read_bytes()).hexdigest() == report["exe_sha256"], "executable changed")
    except ERRORS as exc:
        report["failures"].append(str(exc))
    report["finished_utc"] = utc()
    report["elapsed_s"] = perf_counter()-start
    report["status"] = "failed" if report["failures"] else (
        "warning" if any(r.get("warnings") for r in report["results"]) else "passed")
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", nargs="?", type=Path, default=ROOT/"target/release/vms.exe")
    parser.add_argument("--repeat", type=int, choices=range(1,16), default=3)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.out.exists():
        parser.error("refusing to overwrite a report")
    with args.out.open("x", encoding="utf8") as output:
        report = audit(args.exe.resolve(), args.repeat)
        json.dump(report, output, allow_nan=False, indent=2)
        output.write("\n")
    print(report["status"], args.out, file=sys.stderr)
    return int(report["status"] == "failed")


if __name__ == "__main__":
    sys.exit(main())
