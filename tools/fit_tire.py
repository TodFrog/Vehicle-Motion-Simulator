"""Fit the steady pure-slip tire coefficients to your own test table.

Reads a CSV that already separates calibration from validation loads, fits six
coefficients per axis to the calibration rows only, evaluates the validation
rows with the production solver and prints a JSON report. See docs/tire-fit.md.

  python tools/fit_tire.py --example new.csv      write a small synthetic table
  python tools/fit_tire.py new.csv                fit it
  python tools/fit_tire.py new.csv --out-case c.json   also write a vehicle case
"""
import argparse
import csv
import json
import math
import os
from pathlib import Path
import subprocess
import sys

import numpy as np
from scipy.optimize import least_squares

ROOT = Path(__file__).resolve().parents[1]
COLUMNS = ["split", "axis", "fz_n", "kappa", "alpha_rad", "force_n"]
SPLITS = ("calibration", "validation")
AXES = "xy"
SLIP_NAME = {"x": "kappa", "y": "alpha_rad"}

# Every setting below is fixed before looking at any data.
NAMES = ["peak", "peak_load", "stiffness", "stiffness_load", "shape", "curvature"]
LOW = np.array([0.1, 0.0, 1.0, 0.0, 1.0, -20.0])  # limits of the solver itself
HIGH = np.array([3.0, 2.0, 100.0, 5.0, 1.9, 1.0])
STARTS = [[1.0, 0.1, 25.0, 0.1, 1.1, -3.0], [1.15, 0.3, 18.0, 0.5, 1.35, -0.5],
          [1.05, 0.15, 30.0, 0.05, 1.6, 0.0], [1.2, 0.5, 35.0, 1.0, 1.85, 0.85]]
BAND_EDGES = {"x": [0.02, 0.08], "y": [0.04, 0.12]}  # |kappa|, |alpha| in rad
SLIP_LIMITS = {"x": (-1.0, 2.0), "y": (-1.0, 1.0)}
MIN_PER_BAND = 3
MIN_LOAD_RATIO = 1.3
MIN_LOAD_GAP = 0.05
MIN_LOAD_N = 200.0
MAX_FORCE_PER_LOAD = 3.0
COVERAGE = 0.95
MAX_CONDITION = 1e4
MAX_ROWS = 20_000
FRICTION = 1.0
SPEED = 60 / 3.6
LOW_SPEED = 0.01  # default low_speed_mps
SHRINK = SPEED / math.hypot(SPEED, LOW_SPEED)

# Truth of the --example table: synthetic and different from the solver defaults.
EXAMPLE = {"x": [1.18, 0.16, 27.0, 0.12, 1.5, -0.4], "y": [1.02, 0.25, 16.0, 0.7, 1.3, -1.2]}
EXAMPLE_NOMINAL_N = 4000.0
EXAMPLE_LOADS = {"calibration": [2000.0, 4000.0, 6000.0], "validation": [3000.0]}
EXAMPLE_SLIPS = {"x": [0.005, 0.01, 0.018, 0.03, 0.05, 0.07, 0.1, 0.18, 0.28],
                 "y": [0.01, 0.02, 0.035, 0.05, 0.08, 0.11, 0.14, 0.19, 0.25]}


class Rejected(Exception):
    """The request cannot be fitted responsibly."""


class Parser(argparse.ArgumentParser):
    def error(self, message):
        raise Rejected(message)


def solver_slip(axis, slip):
    return np.tan(slip) if axis == "y" else np.asarray(slip, dtype=float)


def curve(coef, load, slip, nominal):
    """Amplitude and monotone phase of the pure-slip curve."""
    m, q, k, e, c, curvature = coef
    peak = load * m * (1 + q) / (1 + q * load / nominal)
    stiffness = load * k * (1 + e) / (1 + e * load / nominal)
    z = SHRINK * slip * stiffness / (c * peak)
    return peak, c * np.arctan((1 - curvature) * z + curvature * np.arctan(z))


def force(coef, load, slip, nominal):
    """Steady force of the solver, restated for the fit and checked against it."""
    peak, phase = curve(coef, load, slip, nominal)
    return peak * np.sin(phase)


def peak_coverage(coef, load, last, nominal):
    """Fraction reached, and force drop only if the end lies past the peak."""
    # E <= 1 makes the phase strictly increasing. At E == 1 the inner
    # arctangent bounds its limit, so the amplitude need not be attained.
    _, phase = curve(coef, load, last, nominal)
    if phase > math.pi / 2:
        return 1.0, 1.0 - math.sin(phase)
    limit = coef[4] * (math.atan(math.pi / 2) if coef[5] == 1.0 else math.pi / 2)
    return math.sin(phase) / math.sin(min(limit, math.pi / 2)), 0.0


def read_table(path):
    try:
        with open(path, encoding="utf-8-sig", newline="") as file:
            rows = list(csv.reader(file))
    except (OSError, UnicodeError, csv.Error) as why:
        raise Rejected(f"cannot read the CSV as UTF-8: {why}") from why
    if not rows or [name.strip() for name in rows[0]] != COLUMNS:
        raise Rejected("the first line must be exactly: " + ",".join(COLUMNS))
    if len(rows) > MAX_ROWS + 1:
        raise Rejected(f"more than {MAX_ROWS} rows")
    table = []
    for line, row in enumerate(rows[1:], 2):
        if not any(cell.strip() for cell in row):
            continue
        if len(row) != len(COLUMNS):
            raise Rejected(f"line {line}: expected {len(COLUMNS)} cells, got {len(row)}")
        split, axis = row[0].strip(), row[1].strip()
        if split not in SPLITS:
            raise Rejected(f"line {line}: split must be calibration or validation, got {split!r}")
        if axis not in ("x", "y"):
            raise Rejected(f"line {line}: axis must be x or y, got {axis!r}")
        try:
            load, kappa, alpha, value = (float(cell) for cell in row[2:])
        except ValueError:
            raise Rejected(f"line {line}: load, slips and force must be numbers") from None
        if not all(map(math.isfinite, (load, kappa, alpha, value))):
            raise Rejected(f"line {line}: numbers must be finite")
        if not MIN_LOAD_N <= load <= 200_000:
            raise Rejected(f"line {line}: fz_n must be {MIN_LOAD_N:g} to 200000 N, got {load:g}")
        slip, other = (kappa, alpha) if axis == "x" else (alpha, kappa)
        if other != 0:
            raise Rejected(f"line {line}: pure slip only, the other slip must be 0")
        low, high = SLIP_LIMITS[axis]
        if not low <= slip <= high:
            raise Rejected(f"line {line}: {SLIP_NAME[axis]} must be {low:g} to {high:g}, got "
                           f"{slip:g}. Use ratios and radians, not percent or degrees")
        if abs(value) > MAX_FORCE_PER_LOAD * load:
            raise Rejected(f"line {line}: force exceeds {MAX_FORCE_PER_LOAD:g} times the load")
        table.append((split, axis, load, slip, value))
    return table


def by_load(table, split, axis):
    """{load: (slips, forces)} in increasing load."""
    chosen = [row[2:] for row in table if row[0] == split and row[1] == axis]
    return {load: (np.array([s for f, s, _ in chosen if f == load]),
                   np.array([v for f, _, v in chosen if f == load]))
            for load in sorted({row[0] for row in chosen})}


def check_direction(axis, split, groups):
    for load, (slip, value) in groups.items():
        if not np.sum(slip * value) > 0:
            raise Rejected(f"axis {axis}, {split}, {load:g} N: force must have the sign of "
                           f"{SLIP_NAME[axis]}. Check the sign convention")


def cells(axis, slip):
    """Sign and slip band of every row; zero slip belongs to none (-1)."""
    band = np.digitize(np.abs(slip), BAND_EDGES[axis])
    return np.where(slip == 0, -1, band + 3 * (slip > 0))


def check_calibration(axis, groups):
    loads = list(groups)
    if len(loads) < 2 or loads[-1] < MIN_LOAD_RATIO * loads[0]:
        raise Rejected(f"axis {axis}: calibration needs at least two loads whose ratio is "
                       f"{MIN_LOAD_RATIO:g} or more, got {loads}")
    for load, (slip, _) in groups.items():
        cell = cells(axis, slip)
        if np.all(cell < 0):
            raise Rejected(f"axis {axis}, {load:g} N: no nonzero slip")
        for side, name in ((0, "negative"), (3, "positive")):
            if not np.any((cell >= side) & (cell < side + 3)):
                continue
            for band in range(3):
                count = len(np.unique(slip[cell == side + band]))
                if count < MIN_PER_BAND:
                    a, b = BAND_EDGES[axis]
                    where = (f"0 to {a}", f"{a} to {b}", f"{b} or more")[band]
                    raise Rejected(f"axis {axis}, {load:g} N, {name} slip: need {MIN_PER_BAND} "
                                   f"different slips with |{SLIP_NAME[axis]}| {where}, got {count}")


def weights(axis, slip):
    """Equal totals for the bands and signs present at one load, summing to 1."""
    cell = cells(axis, slip)
    present = np.unique(cell[cell >= 0])
    weight = np.zeros(len(slip))
    for one in present:
        weight[cell == one] = 1 / (len(present) * np.sum(cell == one))
    return weight


def fit(axis, groups, nominal):
    """Least squares on force/load. Takes calibration rows and nothing else."""
    parts = [(load, solver_slip(axis, slip), value,
              np.sqrt(weights(axis, slip) / len(groups)) / load)
             for load, (slip, value) in groups.items()]

    def residual(coef):
        return np.concatenate([w * (force(coef, load, slip, nominal) - value)
                               for load, slip, value, w in parts])

    trials = [least_squares(residual, start, bounds=(LOW, HIGH), x_scale="jac", max_nfev=2000,
                            ftol=1e-12, xtol=1e-12, gtol=1e-12) for start in STARTS]
    good = [r for r in trials if r.success and np.isfinite(r.cost)]
    if not good:
        raise Rejected(f"axis {axis}: the fit did not converge")
    best = min(good, key=lambda r: r.cost)
    coef = best.x

    near = 1e-4 * (HIGH - LOW)
    active = {f"{name}_{axis}": side
              for name, value, low, high, gap in zip(NAMES, coef, LOW, HIGH, near)
              for side, hit in (("low", value - low < gap), ("high", high - value < gap)) if hit}
    free = [i for i, name in enumerate(NAMES) if f"{name}_{axis}" not in active]
    jacobian = best.jac[:, free]
    size = np.linalg.norm(jacobian, axis=0)
    condition = float(np.linalg.cond(jacobian / size)) if free and np.all(size > 0) else math.inf
    if not condition <= MAX_CONDITION:
        raise Rejected(f"axis {axis}: the data do not separate the coefficients "
                       f"(condition number {condition:.3g}, limit {MAX_CONDITION:g})")

    # Near the peak, a gap in force alone cannot identify the falling branch.
    drops = []
    for load, (slip, _) in groups.items():
        for side in (-1, 1):
            tested = side * slip[side * slip > 0]
            if len(tested) == 0:
                continue
            last = solver_slip(axis, np.max(tested))
            reached, drop = peak_coverage(coef, load, last, nominal)
            if reached < COVERAGE:
                raise Rejected(f"axis {axis}, {load:g} N: the tested slip ends at "
                               f"{reached:.0%} of the fitted peak, need {COVERAGE:.0%}. "
                               "Measure up to larger slip")
            drops.append(drop)
    same = sum(r.cost <= best.cost * 1.0001 + 1e-16 for r in good)
    info = {"weighted_rmse_force_per_load": math.sqrt(2 * best.cost), "active_bounds": active,
            "condition_number": condition, "starts": len(STARTS), "starts_at_best": int(same),
            "largest_drop_after_peak": float(max(drops)),
            "branches_without_post_peak_samples": sum(d == 0 for d in drops)}
    return coef, info


def run_json(command, request, what):
    try:
        done = subprocess.run([str(part) for part in command], text=True, encoding="utf-8",
                              input="" if request is None else json.dumps(request),
                              capture_output=True, timeout=300)
    except (OSError, UnicodeError, subprocess.TimeoutExpired) as why:
        raise Rejected(f"{what} could not run: {why}") from why
    if done.returncode:
        raise Rejected(f"{what} refused: {(done.stderr + ' ' + done.stdout).strip()[:600]}")
    try:
        return json.loads(done.stdout)
    except ValueError as why:
        raise Rejected(f"{what} did not return JSON") from why


def solver_force(bench, tire, axis, load, slip):
    """Steady force of the production solver at every row."""
    grid = {"speed_mps": SPEED, "friction": FRICTION, "loads_n": [load],
            "slip_ratios": slip.tolist() if axis == "x" else [0.0],
            "slip_angles_rad": slip.tolist() if axis == "y" else [0.0]}
    report = run_json([bench, "-"], {"tire": tire, "tire_grid": grid}, "component bench")
    points = report["tire"]
    if not report["passed"] or len(points) != len(slip):
        raise Rejected("component bench checks failed")
    key = "slip_ratio" if axis == "x" else "slip_angle_rad"
    if any(p["load_n"] != load or p[key] != s for p, s in zip(points, slip)):
        raise Rejected("component bench returned another grid")
    return np.array([p["steady_force_n"][AXES.index(axis)] for p in points])


def scores(error, load):
    rmse = float(np.sqrt(np.mean(error**2)))
    return {"rmse_n": rmse, "bias_n": float(np.mean(error)),
            "max_abs_n": float(np.max(np.abs(error))), "rmse_per_load": rmse / load}


def evaluate(bench, tire, default, axis, groups, fitted_loads=None):
    out = []
    for load, (slip, value) in groups.items():
        predicted = solver_force(bench, tire, axis, load, slip)
        coef = [tire[f"{name}_{axis}"] for name in NAMES]
        own = force(coef, load, solver_slip(axis, slip), tire["nominal_load_n"])
        difference = float(np.max(np.abs(own - predicted)))
        if difference > 1e-6 + 1e-9 * load:
            raise Rejected(f"the fit formula differs from the solver by {difference:g} N")
        error = predicted - value
        entry = {"fz_n": load, "rows": len(slip), "fitted": scores(error, load),
                 "default": scores(solver_force(bench, default, axis, load, slip) - value, load),
                 "by_sign": {name: scores(error[side * slip > 0], load)
                             for name, side in (("negative", -1), ("positive", 1))
                             if np.any(side * slip > 0)},
                 "tested_slip": [float(slip.min()), float(slip.max())],
                 "largest_measured_force_n": float(np.max(np.abs(value))),
                 "largest_fitted_force_n": float(np.max(np.abs(predicted))),
                 "solver_minus_fit_formula_max_n": difference}
        if fitted_loads:
            inside = fitted_loads[0] < load < fitted_loads[-1]
            entry["load_range"] = "interpolation" if inside else "extrapolation"
        out.append(entry)
    return out


def find_program(given, source, kit):
    if given:
        if not given.is_file():
            raise Rejected(f"not a file: {given}")
        return given.resolve()
    suffix = ".exe" if os.name == "nt" else ""
    places = [ROOT / "target/release" / (source + suffix), ROOT / (kit + suffix)]
    for place in places:
        if place.is_file():
            return place
    raise Rejected("program not found: " + " or ".join(map(str, places)))


def write_case(path, vms, tire):
    """Put the tire on both axles of the bundled example, check it, then save it."""
    base = ROOT / "examples/full/advanced.json"
    try:
        case = json.loads(base.read_text(encoding="utf-8"))
    except (OSError, ValueError) as why:
        raise Rejected(f"cannot read the base case: {why}") from why
    case["case_id"] = "fitted-tire"
    case["vehicle"]["mu"] = FRICTION
    case["vehicle"]["tire"] = [tire, tire]
    if run_json([vms, "validate", "-"], case, "vms validate").get("status") != "valid":
        raise Rejected("vms validate did not accept the case")
    plan = run_json([vms, "plan", "-"], case, "vms plan")
    try:
        with open(path, "x", encoding="utf-8", newline="\n") as file:
            file.write(json.dumps(case, indent=2, allow_nan=False) + "\n")
    except OSError as why:
        raise Rejected(f"cannot create the case: {why}") from why
    return {"path": str(path), "base": "examples/full/advanced.json", "validated": True,
            "vehicle_mu": FRICTION, "plan_hash": plan.get("plan_hash")}


def fit_table(table, bench, nominal):
    if not 100 <= nominal <= 200_000:
        raise Rejected("nominal load must be 100 to 200000 N")
    # Compare the fitted and default tires only inside both bench domains.
    minimum = max(MIN_LOAD_N, 0.05 * nominal)
    if any(row[2] < minimum for row in table):
        raise Rejected(f"fz_n must be at least {minimum:g} N for the selected nominal load")
    axes = [axis for axis in AXES if any(row[1] == axis for row in table)]
    if not axes:
        raise Rejected("the table has no rows")
    # Every structural check precedes the first fit.
    data = {}
    for axis in axes:
        train, held = (by_load(table, split, axis) for split in SPLITS)
        if not train or not held:
            raise Rejected(f"axis {axis}: both calibration and validation rows are needed")
        for load in held:
            if any(abs(load - other) < MIN_LOAD_GAP * other for other in train):
                raise Rejected(f"axis {axis}: validation load {load:g} N is within "
                               f"{MIN_LOAD_GAP:.0%} of a calibration load")
        for split, groups in zip(SPLITS, (train, held)):
            check_direction(axis, split, groups)
        check_calibration(axis, train)
        data[axis] = train, held

    default = run_json([bench, "--example"], None, "component bench")["tire"]
    if default["low_speed_mps"] != LOW_SPEED:
        raise Rejected("the solver default low_speed_mps changed. Update this script")
    tire = {"nominal_load_n": nominal}
    fits, warnings = {}, []
    for axis in axes:
        train, held = data[axis]
        coef, info = fit(axis, train, nominal)
        tire.update({f"{name}_{axis}": float(v) for name, v in zip(NAMES, coef)})
        fits[axis] = info
        if len(train) == 2:
            warnings.append(f"axis {axis}: two calibration loads leave no additional load "
                            "to check the load formula during fitting")
        if info["active_bounds"]:
            warnings.append(f"axis {axis}: at a limit: {', '.join(info['active_bounds'])}. "
                            "The formula may not represent this tire")
        if info["starts_at_best"] < 2:
            warnings.append(f"axis {axis}: only one start reached the best fit")
        if info["branches_without_post_peak_samples"]:
            warnings.append(f"axis {axis}: some load and sign combinations have no samples "
                            "past the fitted peak. The falling branch is unobserved there")
        if info["largest_drop_after_peak"] < 0.03:
            warnings.append(f"axis {axis}: little force drop after the peak in the tested range. "
                            "shape and curvature are weakly determined")
        if any(len({s > 0 for s in slip[slip != 0]}) < 2 for slip, _ in train.values()):
            warnings.append(f"axis {axis}: some loads have one slip direction only. "
                            "The other direction is assumed symmetric")
    result = {}
    for axis in axes:
        train, held = data[axis]
        result[axis] = {
            "fit": fits[axis],
            "calibration": evaluate(bench, tire, default, axis, train),
            "validation": evaluate(bench, tire, default, axis, held, list(train))}
        for entry in result[axis]["validation"]:
            if entry["load_range"] == "extrapolation":
                warnings.append(f"axis {axis}: {entry['fz_n']:g} N is outside the calibration loads")
            if entry["fitted"]["rmse_n"] >= entry["default"]["rmse_n"]:
                warnings.append(f"axis {axis}: at {entry['fz_n']:g} N the fit is no better "
                                "than the default coefficients")
    return tire, default, result, warnings


def example_rows():
    yield COLUMNS
    for axis in AXES:
        for split in SPLITS:
            for load in EXAMPLE_LOADS[split]:
                positive = EXAMPLE_SLIPS[axis]
                for slip in [-s for s in reversed(positive)] + positive:
                    value = float(force(EXAMPLE[axis], load, solver_slip(axis, slip),
                                        EXAMPLE_NOMINAL_N))
                    pair = (slip, 0) if axis == "x" else (0, slip)
                    yield [split, axis, f"{load:g}", *pair, f"{value:.3f}"]


def parse_args(argv):
    parser = Parser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("csv", nargs="?", type=Path, help="table with the columns " + ",".join(COLUMNS))
    parser.add_argument("--example", type=Path, metavar="NEW_CSV", help="write a synthetic table and stop")
    parser.add_argument("--nominal-load", type=float, default=4000.0, metavar="N",
                        help="reference load of the coefficients (default 4000)")
    parser.add_argument("--out-case", type=Path, metavar="NEW_JSON",
                        help="write a checked vehicle case with this tire on both axles")
    parser.add_argument("--bench", type=Path, help="component bench program")
    parser.add_argument("--vms", type=Path, help="vms program")
    args = parser.parse_args(argv)
    if (args.csv is None) == (args.example is None):
        parser.error("give either a CSV or --example NEW_CSV")
    if args.example and args.out_case:
        parser.error("--out-case needs a CSV")
    return args


def main(argv=None):
    try:
        args = parse_args(argv)
        if args.example:
            try:
                with open(args.example, "x", encoding="utf-8", newline="") as file:
                    csv.writer(file, lineterminator="\n").writerows(example_rows())
            except OSError as why:
                raise Rejected(f"cannot create the example: {why}") from why
            report = {"status": "ok", "example": str(args.example), "synthetic": True,
                      "nominal_load_n": EXAMPLE_NOMINAL_N,
                      "true_coefficients": {f"{n}_{a}": v for a in AXES
                                            for n, v in zip(NAMES, EXAMPLE[a])}}
        else:
            if args.out_case and args.out_case.exists():
                raise Rejected(f"already exists: {args.out_case}")
            table = read_table(args.csv)
            if args.out_case and {row[1] for row in table} != set(AXES):
                raise Rejected("--out-case needs both axes in the table")
            bench = find_program(args.bench, "examples/bench", "vms-components")
            vms = find_program(args.vms, "vms", "vms") if args.out_case else None
            tire, default, axes, warnings = fit_table(table, bench, args.nominal_load)
            report = {
                "status": "ok", "tire": tire, "axes": axes, "warnings": warnings,
                "settings": {
                    "friction_multiplier": FRICTION, "nominal_load_n": args.nominal_load,
                    "evaluation_speed_mps": SPEED, "low_speed_mps": LOW_SPEED,
                    "wheel_radius_m": "0.32, solver default. No effect on the steady force",
                    "loss": "squares of force/load, equal weight per load, then per sign and band",
                    "band_edges": BAND_EDGES, "bounds": {n: [lo, hi] for n, lo, hi in
                                                         zip(NAMES, LOW.tolist(), HIGH.tolist())}},
                "default_tire": {k: v for k, v in default.items()
                                 if k == "nominal_load_n" or k.rsplit("_", 1)[0] in NAMES},
                "not_fitted": sorted(set(default) - set(tire)),
                "assumptions": [
                    "one tire at one pressure, temperature, speed and surface",
                    "kappa = (omega R - V)/V with the ground speed V as denominator",
                    "positive alpha gives positive lateral force",
                    "steady pure slip without camber, symmetric in sign, no zero offset",
                    "validation rows were chosen before the fit and are only evaluated",
                    "combined slip, relaxation and other surfaces are not validated"]}
            if args.out_case:
                report["case"] = write_case(args.out_case, vms, tire)
        code = 0
    except (Rejected, ValueError, ArithmeticError, np.linalg.LinAlgError) as why:
        report, code = {"status": "rejected", "error": str(why)}, 2
    print(json.dumps(report, indent=2, allow_nan=False))
    return code


if __name__ == "__main__":
    sys.exit(main())
