"""Reproduce VMS 0.5 synthetic benchmarks with a local release CLI and NumPy."""
import argparse
from hashlib import sha256
import json
import math
from pathlib import Path
from statistics import median
from tempfile import TemporaryDirectory
from time import perf_counter

import numpy as np

from check_advanced import GRIDS, MODEL, ROOT, cli, compare_contact, require, source_case, utc


def measure(exe, case, source, name, count, axes, budget, model):
    start = perf_counter()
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
            and data["app_version"] == "0.5.0" and data["count"] == cmp["cases"] == count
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
    if count == 1024:
        row["fresh_cli"] = {}
        for mode in ("cpu", "gpu", "auto"):
            sweep, wall = cli(exe, "sweep", *args, "--backend", mode, "--grid-hash",
                              data["grid_hash"], "--top", "1", case=case)
            compute, candidate = sweep["compute"], sweep["rows"][0]
            require(sweep["grid_hash"] == data["grid_hash"]
                    and (compute["backend"] == mode or mode == "auto")
                    and compute["selected_index"] == candidate["index"], "wrong sweep")
            if compute["backend"] == "gpu":
                require(compute["rechecks_passed"] and any(
                    c["index"] == candidate["index"] for c in compute["cpu_rechecks"]),
                    "CPU candidate check failed")
            row["fresh_cli"][mode] = dict(wall_ms=wall, compute=compute, candidate=candidate)
    row["elapsed_ms"] = (perf_counter()-start)*1000
    return row


def grids(exe, aero):
    if not aero:
        for name, step, count, axes in GRIDS:
            yield (*source_case(name, step), name, count, axes)
        return
    for kind in ("sedan", "suv", "hatchback", "sport", "minivan", "pickup"):
        case, _ = cli(exe, "create", "--scenario", "cruise-flat", "--vehicle", kind,
                      "--aero", "on", "--speed-kmh", "108", "--step-us", "1000", "--duration-s", "5")
        yield (case, sha256(json.dumps(case, allow_nan=False).encode()).hexdigest(),
               kind, 4, ["/speed_kmh=36,72,108,144"])


def coast(exe, case):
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
            check[key] = dict(trace_sha256=sha256(path.read_bytes()).hexdigest(),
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("suite", choices=["advanced", "aero"])
    parser.add_argument("--exe", type=Path, default=ROOT/"target/release/vms.exe")
    parser.add_argument("--out", type=Path)
    parser.add_argument("--budget", choices=["balanced", "throughput"], default="balanced")
    parser.add_argument("--replace", action="store_true")
    options = parser.parse_args()
    exe = options.exe.resolve()
    out = options.out or ROOT/f"docs/benchmarks/{options.suite}-0.5.0.json"
    require(options.replace or not out.exists(), "report exists, use --replace to refresh")
    aero = options.suite == "aero"
    model = "full-car-14@1.3.0" if aero else MODEL
    start = perf_counter()
    report = dict(started_utc=utc(), repeat_after_cold=3, results=[], failures=[],
                  scope=model+" grid summaries and endpoint state",
                  timing="Alternating CPU/GPU passes. GPU cold includes setup. Warm includes upload, wait and readback. Paired CLI wall includes all passes. Fresh CLI trials are single observations.",
                  tolerance="vms-compute Deviation::within_limits, max_scaled_error <= 1 over all cases and passes. Refinement warnings tracked separately.",
                  exe_sha256=sha256(exe.read_bytes()).hexdigest(),
                  version=cli(exe, "version")[0]["app_version"], devices=cli(exe, "devices")[0])
    require(report["version"] == "0.5.0", "wrong VMS version")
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
    require(sha256(exe.read_bytes()).hexdigest() == report["exe_sha256"], "executable changed")
    report.update(finished_utc=utc(), elapsed_s=perf_counter()-start)
    report["status"] = "failed" if report["failures"] else (
        "warning" if any(r["warnings"] for r in report["results"]) else "passed")
    out.write_text(json.dumps(report, indent=2, allow_nan=False)+"\n", encoding="utf8")
    require(not report["failures"], "comparison failure")


if __name__ == "__main__":
    main()
