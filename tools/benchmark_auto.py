"""Check the advanced 1024-case grid, then time all six orders of fresh CLI sweeps."""
import argparse
from itertools import permutations
import json
import math
from pathlib import Path
from statistics import median

from benchmark_advanced import GRIDS, MODEL, cli, fresh_sweep, paired, source_case, utc
from common import CLI, VERSION, digest, require

MODES = ("cpu", "gpu", "auto")


def check_trial(trial, mode, comparison, reference):
    compute = trial["compute"]
    backend = compute["backend"]
    candidate = trial["candidate"]
    require(compute["requested"] == {"backend": mode, "budget": "balanced"}
            and backend in ("cpu", "gpu") and (mode == "auto" or mode == backend)
            and compute["precision"] == ("f64" if backend == "cpu" else "f32")
            and all(compute[key] == comparison[key] for key in
                    ("cpu_threads", "cases", "steps_per_case", "step_us")), "different execution")
    require(math.isfinite(trial["wall_ms"]) and trial["wall_ms"] > 0, "invalid wall time")
    if mode == "auto":
        require(compute["adapter"] == comparison["adapter"]
                and compute["timings"]["pilot_cases"] > 0
                and compute["reason"] in ("pilot_no_clear_speedup",
                                          "pilot_within_tolerance_estimated_gpu_advantage"),
                "auto did not complete a comparable pilot")
    require(candidate["index"] == compute["selected_index"] == reference["index"]
            and candidate["values"] == reference["values"], "different top candidate")
    if backend == "cpu":
        require(candidate == reference and compute["rechecks_passed"] is None,
                "CPU candidate changed")
        return
    checks = {c["index"]: c for c in compute["cpu_rechecks"]}
    n = compute["cases"]
    require(compute["adapter"] == comparison["adapter"] and compute["rechecks_passed"] is True
            and set(checks) == {0, n // 2, n - 1, candidate["index"]}
            and all(0 <= c["delta"]["max_scaled_error"] <= 1 for c in checks.values()),
            "incomplete GPU audit or different device")
    selected = checks[candidate["index"]]
    error = abs(candidate["metrics"]["peak_az_mps2"] - reference["metrics"]["peak_az_mps2"])
    require(selected["cpu_f64"] == reference["metrics"]
            and math.isclose(error, selected["delta"]["peak_az_mps2"]), "inconsistent score")


def measure(exe, report):
    name, step, count, axes = next(g for g in GRIDS if g[0] == "advanced" and g[2] == 1024)
    case, source = source_case(name, step)
    report["devices"], _ = cli(exe, "devices")
    grid, args = paired(exe, case, source, name, count, axes, "balanced", MODEL)
    report["grid"] = grid
    require(grid["comparison"]["within_tolerance"], "full grid outside tolerance")
    require(grid["comparison"]["budget"] == "balanced", "different benchmark budget")
    trials = report["trials"] = []
    for order in permutations(MODES):
        for mode in order:
            trial = fresh_sweep(exe, case, args, grid["grid_hash"], mode)
            trials.append(trial)
            # The first permutation starts with an explicit CPU reference.
            check_trial(trial, mode, grid["comparison"], trials[0]["candidate"])
            print(mode, trial["compute"]["backend"], trial["compute"]["reason"],
                  round(trial["wall_ms"]), "ms", flush=True)
    require(digest(exe) == report["exe_sha256"], "executable changed")
    report["median_wall_ms"] = {
        mode: median(t["wall_ms"] for t in trials if t["compute"]["requested"]["backend"] == mode)
        for mode in MODES
    }
    report["status"] = grid["status"]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--exe", type=Path, default=CLI)
    parser.add_argument("--out", type=Path, required=True)
    options = parser.parse_args()
    exe = options.exe.resolve()
    report = dict(started_utc=utc(), version=VERSION, exe_sha256=digest(exe), status="failed")
    with options.out.open("x", encoding="utf8") as out:
        try:
            measure(exe, report)
        except Exception as error:
            report["error"] = str(error)
            raise
        finally:
            report["finished_utc"] = utc()
            json.dump(report, out, indent=2, allow_nan=False)
            out.write("\n")
    print(report["status"], report["median_wall_ms"])


if __name__ == "__main__":
    main()
