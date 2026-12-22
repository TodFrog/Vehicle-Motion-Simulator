"""Check the Rust component bench against independent formulas and, optionally, measurements.

Build first: cargo build --locked --offline --release -p vms-vehicle --example bench
Measured files are given at run time only; nothing from them is stored here.
"""
import argparse
import csv
import json
import math
from pathlib import Path
import statistics
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
BENCH = ROOT / "target/release/examples/bench.exe"
# Nam (2015), Sensors 15, 28385, Tables 1 and 2.
NAM_MASS_KG, NAM_LF_M, NAM_LR_M = 875.0, 1.013, 0.702
NAM_CF_N_PER_RAD = {"dry": 12500.0, "low_mu": 5900.0}
GRAVITY = 9.80665
BIN_RAD = 0.01
BINS = range(2, 13)   # 0.02 to 0.13 rad; the plots are cluttered near zero
REFERENCE_BIN = 6     # 0.06 to 0.07 rad


def require(ok, why):
    if not ok:
        raise ValueError(why)


def bench(exe, request=None, *arguments):
    if request is not None:
        arguments = ("-",)
    done = subprocess.run([str(exe), *arguments], capture_output=True, encoding="utf-8", timeout=120,
                          input=None if request is None else json.dumps(request))
    require(done.returncode == 0, f"bench exit {done.returncode}: {done.stderr or done.stdout}")
    return json.loads(done.stdout)


def tire_force(t, load, friction, slip):
    """Steady tire of ADVANCED.md, written independently of the Rust source."""
    ratio = load / t["nominal_load_n"]
    peak, linear, shape = [], [], []
    for axis in "xy":
        q, e = t[f"peak_load_{axis}"], t[f"stiffness_load_{axis}"]
        peak.append(friction * load * t[f"peak_{axis}"] * (1 + q) / (1 + q * ratio))
        linear.append(load * t[f"stiffness_{axis}"] * (1 + e) / (1 + e * ratio))
    n = [linear[i] * slip[i] / peak[i] for i in (0, 1)]
    size = math.hypot(*n)
    if size < 1e-4:
        return [linear[i] * slip[i] for i in (0, 1)], peak
    for axis in "xy":
        c, e = t[f"shape_{axis}"], t[f"curvature_{axis}"]
        x = size / c
        shape.append(math.sin(c * math.atan(x - e * (x - math.atan(x)))))
    gain = sum((n[i] / size) ** 2 * shape[i] for i in (0, 1)) / size
    return [linear[i] * slip[i] * gain for i in (0, 1)], peak


def damper_force(low, high, knee, speed):
    return speed * (high + (low - high) / math.sqrt(1 + (speed / knee) ** 2))


def check_core(exe):
    """Rust against the formulas above, on the default and on a changed component."""
    require(bench(exe)["passed"], "self check failed")
    request = bench(exe, None, "--example")
    request.pop("damper_fit")
    changed = json.loads(json.dumps(request))
    changed["tire"].update(nominal_load_n=3000, peak_y=0.92, stiffness_y=25, shape_y=1.6,
                           curvature_y=-2.0, peak_load_y=0.4, stiffness_x=30, curvature_x=0.4)
    changed["suspension"].update(compression_low_n_s_per_m=900, compression_high_n_s_per_m=1500,
                                 rebound_low_n_s_per_m=8000, rebound_knee_mps=0.05)
    changed["tire_grid"].update(friction=0.4, speed_mps=8)
    worst = {"tire_per_peak": 0.0, "damper_n": 0.0}
    for case in (request, changed):
        report, t, s = bench(exe, case), case["tire"], case["suspension"]
        grid = case["tire_grid"]
        shrink = grid["speed_mps"] / math.hypot(grid["speed_mps"], t["low_speed_mps"])
        for p in report["tire"]:
            slip = [p["slip_ratio"] * shrink, math.tan(p["slip_angle_rad"]) * shrink]
            force, peak = tire_force(t, p["load_n"], grid["friction"], slip)
            for i in (0, 1):
                for kind in ("steady_force_n", "settled_force_n"):
                    worst["tire_per_peak"] = max(worst["tire_per_peak"], abs(p[kind][i] - force[i]) / peak[i])
        for p in report["damper"]:
            side = "compression" if p["rate_mps"] >= 0 else "rebound"
            force = damper_force(s[f"{side}_low_n_s_per_m"], s[f"{side}_high_n_s_per_m"],
                                 s[f"{side}_knee_mps"], p["rate_mps"])
            worst["damper_n"] = max(worst["damper_n"], abs(p["force_n"] - force))
    require(worst["tire_per_peak"] < 1e-6, f"tire formula mismatch: {worst}")
    require(worst["damper_n"] < 1e-8, f"damper formula mismatch: {worst}")
    return worst


def rows_of(path, columns):
    with open(path, encoding="utf-8-sig", newline="") as stream:
        rows = list(csv.DictReader(stream))
    require(rows and columns <= set(rows[0]), f"the CSV needs the columns {sorted(columns)}")
    return rows


def errors(pairs):
    difference = [model - measured for model, measured in pairs]
    return {"samples": len(difference), "rmse_n": math.sqrt(statistics.fmean(d * d for d in difference)),
            "max_abs_n": max(map(abs, difference)), "bias_n": statistics.fmean(difference)}


def least_error(points, knee):
    """Unconstrained two-slope least squares through the QR of two columns."""
    a = [v / math.sqrt(1 + (v / knee) ** 2) for v, _ in points]
    b = [v - x for (v, _), x in zip(points, a)]
    size = math.sqrt(math.fsum(x * x for x in a))
    q = [x / size for x in a]
    along = math.fsum(x * y for x, y in zip(q, b))
    rest = [y - along * x for x, y in zip(q, b)]
    left = [f - x * math.fsum(u * g for u, (_, g) in zip(q, points)) for x, (_, f) in zip(q, points)]
    scale = math.fsum(r * f for r, f in zip(rest, left)) / math.fsum(r * r for r in rest)
    return math.fsum((f - scale * r) ** 2 for f, r in zip(left, rest))


def check_damper(exe, path, calibration, validation):
    require(not calibration & validation, "a repeat cannot be used for both calibration and validation")
    columns = {"compression": "compression_force_magnitude_N", "rebound": "rebound_force_magnitude_N"}
    rows = rows_of(path, {"test_repeat", "speed_mps", *columns.values()})
    found = {int(r["test_repeat"]) for r in rows}
    require(calibration | validation <= found, f"available repeats: {sorted(found)}")
    data = {side: {role: [(float(r["speed_mps"]), float(r[column])) for r in rows
                          if int(r["test_repeat"]) in repeats]
                   for role, repeats in (("calibration", calibration), ("validation", validation))}
            for side, column in columns.items()}
    sign = {"compression": 1, "rebound": -1}
    request = {"damper_fit": {role: [{"rate_mps": sign[side] * v, "force_n": sign[side] * f}
                                     for side in columns for v, f in data[side][role]]
                              for role in ("calibration", "validation")}}
    fit = bench(exe, request)["fit"]

    # Freeze the coefficients and evaluate them through the production damper.
    frozen = {f"{side}_{name}": fit[side][name] for side in columns
              for name in ("low_n_s_per_m", "high_n_s_per_m", "knee_mps")}
    speeds = sorted({v for side in data for v, _ in data[side]["validation"]})
    replay = bench(exe, {"suspension": frozen, "damper_rates_mps": [s * v for s in (1, -1) for v in speeds]})
    model = {p["rate_mps"]: abs(p["force_n"]) for p in replay["damper"]}
    result = {}
    for side in columns:
        f, points = fit[side], data[side]
        held = errors([(model[sign[side] * v], y) for v, y in points["validation"]])
        for key, value in held.items():
            require(abs(value - f["validation"][key]) < 1e-6, f"{side} validation {key} differs")
        own = [(damper_force(f["low_n_s_per_m"], f["high_n_s_per_m"], f["knee_mps"], v), y)
               for v, y in points["calibration"]]
        require(abs(errors(own)["rmse_n"] - f["calibration"]["rmse_n"]) < 1e-6, f"{side} calibration differs")
        if 0 < f["low_n_s_per_m"] < 1e5 and 0 < f["high_n_s_per_m"] < 1e5:
            scan = min(least_error(points["calibration"], 0.005 * 1000 ** (i / 4999)) for i in range(5000))
            best = math.fsum((m - y) ** 2 for m, y in own)
            require(best <= scan * (1 + 1e-6), f"{side} fit is not the least-squares optimum")
        mean = {v: statistics.fmean(y for u, y in points["calibration"] if u == v)
                for v, _ in points["validation"] if any(u == v for u, _ in points["calibration"])}
        f["repeat_mean_validation"] = errors([(mean[v], y) for v, y in points["validation"] if v in mean])
        measured = statistics.fmean(y for _, y in points["validation"])
        f["validation_rmse_per_mean_force"] = held["rmse_n"] / measured
        f["validation_points"] = [{"speed_mps": v, "measured_n": y, "model_n": model[sign[side] * v]}
                                  for v, y in points["validation"]]
        result[side] = f
    return result


def check_tire(exe, path):
    """Shape of a digitized plot next to the unfitted default tire. No fit, no pass or fail."""
    prefix = "plotted_lateral_force_"
    rows = rows_of(path, {"surface", "approximate_mu", "plotted_front_slip_rad",
                          *(f"{prefix}{k}_N" for k in ("low", "median", "high"))})
    axle_load = NAM_MASS_KG * GRAVITY * NAM_LR_M / (NAM_LF_M + NAM_LR_M)
    result = {"static_front_axle_load_n": axle_load, "surfaces": {}}
    for surface in dict.fromkeys(r["surface"] for r in rows):
        own = [r for r in rows if r["surface"] == surface]
        mu = float(own[0]["approximate_mu"])
        bands = {}
        for index in BINS:
            inside = [r for r in own if index * BIN_RAD <= float(r["plotted_front_slip_rad"]) < (index + 1) * BIN_RAD]
            if inside:
                bands[index] = (min(float(r[f"{prefix}low_N"]) for r in inside),
                                statistics.median(float(r[f"{prefix}median_N"]) for r in inside),
                                max(float(r[f"{prefix}high_N"]) for r in inside))
        require(REFERENCE_BIN in bands, f"{surface}: the reference slip range is empty")
        angles = [(i + 0.5) * BIN_RAD for i in bands]
        core = bench(exe, {"tire_grid": {"speed_mps": 40 / 3.6, "friction": mu, "loads_n": [axle_load / 2],
                                         "slip_ratios": [0.0], "slip_angles_rad": angles}})
        curve = dict(zip(bands, (p["steady_force_n"][1] for p in core["tire"])))
        reference = bands[REFERENCE_BIN][1]
        top = max(float(r[f"{prefix}high_N"]) for r in own)
        secant = reference / ((REFERENCE_BIN + 0.5) * BIN_RAD)
        cf = NAM_CF_N_PER_RAD.get(surface)
        result["surfaces"][surface] = {
            "secant_at_reference_n_per_rad": secant,
            "secant_per_published_cf": secant / cf if cf else None,
            "secant_per_twice_published_cf": secant / (2 * cf) if cf else None,
            "highest_force_n": top,
            "friction_needed_if_one_tire": top / (axle_load / 2),
            "friction_needed_if_axle_sum": top / axle_load,
            "approximate_mu": mu,
            "shape": [{"slip_rad": a, "plot_low": bands[i][0] / reference, "plot_median": bands[i][1] / reference,
                       "plot_high": bands[i][2] / reference, "default_tire": curve[i] / curve[REFERENCE_BIN]}
                      for i, a in zip(bands, angles)],
        }
    return result


def repeats(text):
    return {int(part) for part in text.split(",")}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--bench", type=Path, default=BENCH)
    parser.add_argument("--damper-csv", type=Path)
    parser.add_argument("--calibration-repeats", type=repeats, default={1, 2})
    parser.add_argument("--validation-repeats", type=repeats, default={3})
    parser.add_argument("--tire-csv", type=Path)
    options = parser.parse_args()
    require(options.bench.is_file(), "build the bench example first")
    result = {"core_formula_difference": check_core(options.bench)}
    if options.damper_csv:
        result["damper"] = check_damper(options.bench, options.damper_csv,
                                        options.calibration_repeats, options.validation_repeats)
    if options.tire_csv:
        result["tire_plot"] = check_tire(options.bench, options.tire_csv)
    print(json.dumps(result, indent=2, ensure_ascii=False))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, subprocess.TimeoutExpired) as error:
        sys.exit(f"FAILED: {error}")
