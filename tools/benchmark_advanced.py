"""Reproduce the synthetic benchmarks of this version with a local release CLI and NumPy."""
import argparse
from datetime import datetime, timezone
from hashlib import sha256
from importlib.util import find_spec
import json
import math
from pathlib import Path
from statistics import median
import subprocess
from tempfile import TemporaryDirectory
from time import perf_counter

from common import CLI, ROOT, VERSION, digest, require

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


def paired(exe, case, source, name, count, axes, budget, model):
    step = case["solver"]["step_us"]
    steps, rem = divmod(case["solver"]["duration_us"], step)
    require(rem == 0, "nonintegral duration")
    row = dict(case=name, step_us=step, count=count, axes=axes, started_utc=utc(),
               source_sha256=source, steps_per_case=steps, total_steps_per_pass=count*steps)
    args = ["-", "--budget", budget, "--max-cases", str(count)]
    for axis in axes:
        args.extend(["--axis", axis])
    data, row["paired_cli_wall_ms"] = cli(exe, "benchmark", *args, "--repeat", "3", case=case)
    cmp = data["comparison"]
    row.update(comparison=cmp, grid_hash=data["grid_hash"], profile=data.get("profile"),
               expanded_axes=data["axes"], warnings=cmp.get("refinement_warnings", []))
    require(data["status"] == "completed" and data["model"] == model
            and data["app_version"] == VERSION and data["count"] == cmp["cases"] == count
            and data["steps_per_case"] == cmp["steps_per_case"] == steps
            and data["step_us"] == cmp["step_us"] == step, "wrong grid")
    for backend in ("cpu", "gpu"):
        times = cmp[backend+"_ms"]
        require(len(times) == 3 and all(math.isfinite(x) and x > 0 for x in times)
                and math.isclose(median(times), cmp[backend+"_median_ms"]), "bad timing")
    require(math.isclose(cmp["gpu_cold_ms"], cmp["device_setup_ms"]+cmp["gpu_first_dispatch_ms"]),
            "missing GPU setup")
    failed = cmp["cases_outside_tolerance"]
    require(0 <= failed <= count and (failed == 0) == cmp["within_tolerance"]
            == (0 <= cmp["max_abs_error"]["max_scaled_error"] <= 1)
            and len(cmp["outside_indices"]) == min(32, failed), "inconsistent verdict")
    row["outside_indices_clipped"] = failed > 32
    row["status"] = "outside_tolerance" if failed else ("warning" if row["warnings"] else "passed")
    return row, args


def fresh_sweep(exe, case, args, grid_hash, mode):
    sweep, wall = cli(exe, "sweep", *args, "--backend", mode, "--grid-hash",
                      grid_hash, "--top", "1", case=case)
    compute, candidate = sweep["compute"], sweep["rows"][0]
    require(sweep["grid_hash"] == grid_hash
            and (compute["backend"] == mode or mode == "auto")
            and compute["selected_index"] == candidate["index"], "wrong sweep")
    if compute["backend"] == "gpu":
        require(compute["rechecks_passed"] and any(
            c["index"] == candidate["index"] for c in compute["cpu_rechecks"]),
            "CPU candidate check failed")
    return dict(wall_ms=wall, compute=compute, candidate=candidate)


def measure(exe, case, source, name, count, axes, budget, model):
    start = perf_counter()
    row, args = paired(exe, case, source, name, count, axes, budget, model)
    if count == 1024:
        row["fresh_cli"] = {mode: fresh_sweep(exe, case, args, row["grid_hash"], mode)
                            for mode in ("cpu", "gpu", "auto")}
    row["elapsed_ms"] = (perf_counter()-start)*1000
    return row


def grids(exe, aero):
    if not aero:
        for name, step, count, axes in GRIDS:
            yield (*source_case(name, step), name, count, axes)
        return
    for vehicle in cli(exe, "catalog")[0]["vehicles"]:
        kind = vehicle["id"]
        case, _ = cli(exe, "create", "--scenario", "cruise-flat", "--vehicle", kind,
                      "--aero", "on", "--speed-kmh", "108", "--step-us", "1000", "--duration-s", "5")
        yield (case, sha256(json.dumps(case, allow_nan=False).encode()).hexdigest(),
               kind, 4, ["/speed_kmh=36,72,108,144"])


def coast(exe, case):
    import numpy as np

    p = case["vehicle"]
    aero = p["aero"]
    v = case["speed_kmh"]/3.6
    m4 = 4*p["unsprung_mass_kg"]
    d = p["cg_height_m"]-p["wheel_radius_m"]
    # Eliminate the pitch acceleration from the initial longitudinal mass block.
    mass = p["sprung_mass_kg"]+m4-(m4*d)**2/(p["pitch_inertia_kg_m2"]+m4*d*d)
    force = -0.5*aero["density_kg_m3"]*aero["cd"]*aero["front_area_m2"]*v*abs(v)
    check = dict(scope="CPU f64 flat-road coast, 5 s, 1 ms ROS2W. Same vehicle with drag enabled and omitted.",
                 initial_speed_mps=v, aero=aero, initial_drag_n=force, effective_mass_kg=mass,
                 predicted_delta_ax_mps2=force/mass, tolerance_mps2=1e-10)
    off = json.loads(json.dumps(case))
    del off["vehicle"]["aero"]
    off["model"]["version"] = "1.2.0"  # Required by the schema without aero.
    check.update(on_model=case["model"], off_model=off["model"])
    with TemporaryDirectory(dir=ROOT/"target") as tmp:
        cwd = Path(tmp)
        for key, source in (("on", case), ("off", off)):
            run, _ = cli(exe, "run", "-", case=source, cwd=cwd)
            require(run["backend"] == "cpu" and run["precision"] == "f64"
                    and run["samples"] == 5001, "unexpected coast run")
            filename = key+".csv"
            cli(exe, "export", run["run_id"], "--out", filename, cwd=cwd)
            path = cwd/filename
            with path.open(encoding="utf8") as f:
                names = f.readline().strip().split(",")
                a = np.loadtxt(f, delimiter=",")
            require(a.shape == (5001, len(names)) and np.isfinite(a).all()
                    and np.max(abs(a[:, names.index("time_s")]-np.arange(5001)/1000)) < 1e-12
                    and a[0, names.index("vx_mps")] == v, "bad coast trace")
            for i, field in enumerate(names):
                if field.endswith(("_wheel_torque_nm", "_road_m", "_steer_rad")):
                    require(not a[:, i].any(), "unexpected input")
            check[key] = dict(trace_sha256=digest(path),
                              initial_ax_mps2=a[0, names.index("body_ax_mps2")],
                              final_vx_mps=a[-1, names.index("vx_mps")],
                              distance_m=a[-1, names.index("x_m")],
                              intervals_at_limit=run["summary"]["integration"]["intervals_at_limit"])
    on, off = check["on"], check["off"]
    delta = on["initial_ax_mps2"]-off["initial_ax_mps2"]
    check.update(delta_ax_mps2=delta, abs_error_mps2=abs(delta-force/mass),
                 passed=bool(abs(delta-force/mass) <= check["tolerance_mps2"]
                             and 0 < on["final_vx_mps"] < off["final_vx_mps"] <= v
                             and 0 < on["distance_m"] < off["distance_m"]
                             and on["intervals_at_limit"] == off["intervals_at_limit"] == 0))
    return check


def contact_trace(exe, cwd, step, method, row):
    import numpy as np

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
    row["trace_sha256"] = digest(path)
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
    import numpy as np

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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("suite", choices=["advanced", "aero"])
    parser.add_argument("--exe", type=Path, default=CLI)
    parser.add_argument("--out", type=Path)
    parser.add_argument("--budget", choices=["balanced", "throughput"], default="balanced")
    parser.add_argument("--replace", action="store_true")
    options = parser.parse_args()
    # Fail before the long grid runs. Only the standalone sweep check skips NumPy.
    if find_spec("numpy") is None:
        parser.error("the advanced and aero suites require NumPy")
    exe = options.exe.resolve()
    out = options.out or ROOT/f"docs/benchmarks/{options.suite}-{VERSION}.json"
    require(options.replace or not out.exists(), "report exists, use --replace to refresh")
    aero = options.suite == "aero"
    model = "full-car-14@1.3.0" if aero else MODEL
    start = perf_counter()
    report = dict(started_utc=utc(), repeat_after_cold=3, results=[], failures=[],
                  scope=model+" grid summaries and endpoint state",
                  timing="Alternating CPU/GPU passes. GPU cold includes setup. Warm includes upload, wait and readback. Paired CLI wall includes all passes. Fresh CLI trials are single observations.",
                  tolerance="vms-compute Deviation::within_limits, max_scaled_error <= 1 over all cases and passes. Refinement warnings tracked separately.",
                  exe_sha256=digest(exe),
                  version=cli(exe, "version")[0]["app_version"], devices=cli(exe, "devices")[0])
    require(report["version"] == VERSION, "wrong VMS version")
    for item in grids(exe, aero):
        row = measure(exe, *item, options.budget, model)
        if aero:
            row["coast"] = coast(exe, item[0])
        report["results"].append(row)
        print(row["case"], row["count"], row["status"], round(row["elapsed_ms"]), "ms", flush=True)
        if row["status"] == "outside_tolerance" or not row.get("coast", {}).get("passed", True):
            report["failures"].append([row["case"], row["step_us"], row["count"]])
    if not aero:
        report["contact"] = compare_contact(exe)
        require(report["contact"]["status"] == "passed", "contact study failed")
    report["performance"] = dict(target="GPU faster than CPU (speedup > 1), per grid",
        grids=len(report["results"]), misses={
            key: sum(row["comparison"][key] <= 1 for row in report["results"])
            for key in ("speedup_cold", "speedup_warm")})
    require(digest(exe) == report["exe_sha256"], "executable changed")
    report.update(finished_utc=utc(), elapsed_s=perf_counter()-start)
    report["status"] = "failed" if report["failures"] else (
        "warning" if any(r["warnings"] for r in report["results"]) else "passed")
    out.write_text(json.dumps(report, indent=2, allow_nan=False)+"\n", encoding="utf8")
    require(not report["failures"], "comparison failure")


if __name__ == "__main__":
    main()
