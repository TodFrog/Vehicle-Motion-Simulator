"""Measure paired native backends on reproducible synthetic grids. No vendor tools."""
import argparse
from hashlib import file_digest
from itertools import permutations
import json
import math
from pathlib import Path
from statistics import median
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def invoke(exe, *args):
    start = time.perf_counter()
    result = subprocess.run([exe, *args, "--json"], cwd=ROOT, capture_output=True, timeout=240)
    elapsed = 1000 * (time.perf_counter() - start)
    require(result.returncode == 0, (result.stdout + result.stderr).decode("utf-8", errors="replace")[:2000])
    return json.loads(result.stdout), elapsed


def maneuvers(exe, repeats):
    """Independent full-car load cases. Compare every trajectory, not only the winner."""
    grids = (
        # Both roll signs. Include a depression, different tire grip and wheel lift.
        ("left", ("/speed_kmh=20,35,50", "/road/height_m=-0.03,0.02,0.05",
                  "/controls/front_steer_deg=-3,0,3", "/controls/rear_steer_deg=-0.6,0.6",
                  "/vehicle/mu=0.55,0.95", "/controls/rear_drive_nm=0,80")),
        ("right", ("/speed_kmh=20,35,50", "/road/height_m=-0.03,0.02,0.05",
                   "/controls/front_steer_deg=-3,0,3", "/controls/rear_steer_deg=-0.6,0.6",
                   "/vehicle/mu=0.55,0.95", "/controls/rear_drive_nm=0,80")),
        ("steer", ("/speed_kmh=15,30,55", "/controls/front_steer_deg=-4,2,4",
                   "/controls/rear_steer_deg=-1,0,1", "/controls/front_drive_nm=0,100",
                   "/controls/rear_drive_nm=0,120", "/vehicle/damper_n_s_per_m=1200,2800")),
        ("brake", ("/speed_kmh=5,30,60", "/controls/brake_nm=100,480,1200,2200",
                   "/controls/front_steer_deg=-1.5,0,1.5", "/vehicle/mu=0.6,0.95",
                   "/controls/ramp_s=0.1,0.25,0.5")),
    )
    reports = []
    for name, axes in grids:
        path = f"examples/full/{name}.json"
        args = [part for spec in axes for part in ("--axis", spec)]
        data, _ = invoke(exe, "benchmark", path, *args, "--budget", "balanced", "--repeat", str(repeats))
        cmp = data["comparison"]
        count = math.prod(len(spec.split("=")[1].split(",")) for spec in axes)
        require(data["model"] == "full-car-14@1.0.0" and data["count"] == cmp["cases"] == count
                and cmp["steps_per_case"] == 2400 and cmp["step_us"] == 1000, "unexpected maneuver grid")
        require(cmp["within_tolerance"] == (cmp["cases_outside_tolerance"] == 0), "invalid verdict")
        reports.append({"case": path, "axis": axes, "grid_hash": data["grid_hash"], "comparison": cmp})
        print(f'{name}: {count} cases, {cmp["cases_outside_tolerance"]} outside tolerance', file=sys.stderr)
    with exe.open("rb") as stream:
        exe_hash = file_digest(stream, "sha256").hexdigest()
    return {"status": "passed" if all(r["comparison"]["within_tolerance"] for r in reports) else "failed",
            "version": data["app_version"], "exe_sha256": exe_hash, "repeat_after_cold": repeats,
            "scope": "synthetic full-car mixed maneuvers, CPU f64 vs GPU f32 summaries", "results": reports}


def command_times(exe):
    """Six fresh-process runs per option. Balance order, charge for all CLI overhead."""
    with exe.open("rb") as stream:
        exe_hash = file_digest(stream, "sha256").hexdigest()
    devices, _ = invoke(exe, "devices")
    require(devices["gpu"]["available"], "A hardware GPU is required")
    modes = ("cpu", "gpu", "auto")
    results = []
    for model, axis in (("full", "/speed_kmh"), ("quarter", "/road/speed_kmh")):
        case = f"examples/{model}/bump.json"
        args = ["sweep", case, "--axis", f"{axis}=20:60:8192", "--max-cases", "8192",
                "--budget", "throughput", "--top", "1"]
        trials = []
        hashes = set()
        for order, sequence in enumerate(permutations(modes)):
            for mode in sequence:
                receipt, wall = invoke(exe, *args, "--backend", mode)
                hashes.add(receipt["grid_hash"])
                c = receipt["compute"]
                require(len(hashes) == 1 and c["cases"] == 8192 and c["steps_per_case"] == 2400
                        and c["step_us"] == 1000, "changed experiment")
                require(receipt["rows"][0]["index"] == c["selected_index"], "candidate mismatch")
                require(c["backend"] == mode or mode == "auto", "wrong device")
                if c["backend"] == "gpu":
                    require(c["rechecks_passed"] and any(v["index"] == c["selected_index"]
                            for v in c["cpu_rechecks"]), "missing CPU check")
                trials.append({"round": order + 1, "mode": mode, "wall_ms": wall,
                               "backend": c["backend"], "reason": c["reason"],
                               "candidate_index": c["selected_index"], "timings": c["timings"]})
            print(f"{model} {order + 1}/6: {sequence}", file=sys.stderr, flush=True)
        stats = {}
        for mode in modes:
            times = [t["wall_ms"] for t in trials if t["mode"] == mode]
            require(len(times) == 6 and all(v > 0 and math.isfinite(v) for v in times), "invalid times")
            stats[mode] = {"median_ms": median(times), "min_ms": min(times), "max_ms": max(times)}
        results.append({"command": args, "grid_hash": hashes.pop(), "trials": trials,
                        "stats": stats, "speedup_median": stats["cpu"]["median_ms"] / stats["gpu"]["median_ms"]})
    return {"status": "passed", "exe_sha256": exe_hash, "version": invoke(exe, "version")[0]["app_version"],
            "devices": devices, "scope": "Fresh CLI processes, all six orderings, includes JSON output",
            "results": results}


def run(exe, sizes, repeats):
    with exe.open("rb") as f:
        exe_hash = file_digest(f, "sha256").hexdigest()
    devices, _ = invoke(exe, "devices")
    require(devices["gpu"]["available"], "No hardware compute GPU detected")
    checks = []
    for model in ("full", "quarter"):
        path = f"examples/{model}/bump.json"
        axis = "/speed_kmh" if model == "full" else "/road/speed_kmh"
        for count in sizes:
            values = "30" if count == 1 else f"20:60:{count}"
            spec = axis + "=" + values
            args = [path, "--axis", spec, "--max-cases", str(count), "--budget", "throughput"]
            reply, elapsed = invoke(exe, "benchmark", *args, "--repeat", str(repeats))
            data = reply["comparison"]
            require(data["cases"] == count and data["steps_per_case"] == 2400 and data["step_us"] == 1000,
                    "workload mismatch")
            require(len(data["gpu_ms"]) == len(data["cpu_ms"]) == repeats, "incomplete timing samples")
            for dev in ("cpu", "gpu"):
                times = data[f"{dev}_ms"]
                require(all(t > 0. and math.isfinite(t) for t in times), "invalid time")
                require(math.isclose(median(times), data[f"{dev}_median_ms"]), "inconsistent median")
            require(math.isclose(data["device_setup_ms"] + data["gpu_first_dispatch_ms"], data["gpu_cold_ms"]),
                    "cold cost does not include setup")
            row = {"model": reply["model"], "case": path, "grid_hash": reply["grid_hash"], "axis": spec,
                   "benchmark_command_ms": elapsed, "comparison": data}
            # Also time a user-facing single sweep with and without automatic placement.
            # Includes startup, grid validation, pilots, transfers, CPU checks and JSON output.
            if count == sizes[-1]:
                for mode in ("cpu", "gpu", "auto"):
                    run_reply, wall = invoke(exe, "sweep", *args, "--backend", mode, "--top", "1")
                    c = run_reply["compute"]
                    require(reply["grid_hash"] == run_reply["grid_hash"], "changed workload")
                    require(c["backend"] == mode or mode == "auto", "explicit backend changed")
                    if c["backend"] == "gpu":
                        require(c["rechecks_passed"] and any(x["index"] == c["selected_index"]
                                for x in c["cpu_rechecks"]), "winner was not checked")
                    row[mode] = {"wall_ms": wall, "selection": c["backend"], "reason": c["reason"],
                                 "timings": c["timings"], "candidate": run_reply["rows"][0]}
            checks.append(row)
            print(f"{model:7s} n={count:5d} | CPU {data['cpu_median_ms']:.3f} ms | "
                  f"GPU {data['gpu_median_ms']:.3f} ms | GPU incl. setup {data['gpu_cold_ms']:.3f} ms | "
                  f"outside {data['cases_outside_tolerance']}", file=sys.stderr, flush=True)
    return {"status": "passed" if all(r["comparison"]["within_tolerance"] for r in checks) else "failed",
            "version": invoke(exe, "version")[0]["app_version"], "exe_sha256": exe_hash, "devices": devices,
            "repeat_after_cold": repeats, "results": checks}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", nargs="?", type=Path, default=ROOT / "target/release/vms.exe")
    parser.add_argument("--sizes", type=int, nargs="+", default=[1, 64, 1024, 2048, 8192])
    parser.add_argument("--repeat", type=int, default=3)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--maneuvers", action="store_true", help="use fixed asymmetric, steering and braking grids")
    mode.add_argument("--wall", action="store_true", help="run 8192-case CLI sweeps in all six device orders")
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    if args.out and args.out.exists():
        parser.error("refusing to replace an existing report")
    if not 1 <= args.repeat <= 15 or not all(1 <= n <= 65536 for n in args.sizes):
        parser.error("use 1..15 repeats and 1..65536 cases")
    try:
        exe = args.exe.resolve()
        if args.wall:
            report = command_times(exe)
        elif args.maneuvers:
            report = maneuvers(exe, args.repeat)
        else:
            report = run(exe, args.sizes, args.repeat)
    except (ValueError, OSError, KeyError, subprocess.SubprocessError) as exc:
        report = {"status": "failed", "error": str(exc)}
    data = json.dumps(report, indent=2, allow_nan=False)
    if args.out:
        with args.out.open("x", encoding="utf-8") as f:
            f.write(data + "\n")
    else:
        print(data)
    return int(report["status"] != "passed")


if __name__ == "__main__":
    sys.exit(main())
