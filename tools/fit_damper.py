"""Fit a measured damper and put it into one axle of a full-car-14 1.1.0 through 1.4.0 case.

The component bench does the fit. This tool separates the repeats, converts the
damper coefficients to the wheel with your motion ratio, checks the result with
vms and saves a new case. Python standard library only. See docs/damper-fit.md.

  python tools/fit_damper.py --example new.csv
  python tools/fit_damper.py new.csv --calibration-repeats 1,2 --validation-repeats 3
         --motion-ratio 0.8 --axle front --template examples/full/advanced.json --out-case car.json
"""
import argparse
import csv
import json
import math
import os
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
FORCE = {"compression": "compression_force_magnitude_N", "rebound": "rebound_force_magnitude_N"}
SIGN = {"compression": 1, "rebound": -1}
COLUMNS = ["test_repeat", "speed_mps", *FORCE.values()]
# The layout written by tools/extract_components.py. Note rebound before compression.
EXTRACTED = ["test_repeat", "source_cycle", "speed_mps", FORCE["rebound"], FORCE["compression"], "role"]
MODELS = ("full-car-14@1.1.0", "full-car-14@1.2.0", "full-car-14@1.3.0", "full-car-14@1.4.0")
ROLES = ("calibration", "validation")
NAMES = ("low_n_s_per_m", "high_n_s_per_m", "knee_mps")
MAX_SPEED, MAX_FORCE, MIN_TOP_FORCE = 10.0, 1e6, 10.0
RATIO = (0.1, 2.0)
SLOPE_LIMIT, KNEE_LIMITS = 1e5, (0.005, 5.0)

# --example: synthetic damper. The repeats differ by a pure scale and the first
# two average to 1, so a fit to them returns these coefficients.
EXAMPLE = {"compression_low_n_s_per_m": 5200.0, "compression_high_n_s_per_m": 1500.0,
           "compression_knee_mps": 0.14, "rebound_low_n_s_per_m": 9000.0,
           "rebound_high_n_s_per_m": 2600.0, "rebound_knee_mps": 0.11}
EXAMPLE_SCALE = {1: 0.99, 2: 1.01, 3: 1.02}
EXAMPLE_SPEEDS = [0.03, 0.06, 0.1, 0.16, 0.26, 0.4, 0.6, 0.9]


class Rejected(Exception):
    pass


class Parser(argparse.ArgumentParser):
    def error(self, message):
        raise Rejected(message)


def require(ok, why):
    if not ok:
        raise Rejected(why)


def program(given, source, kit):
    suffix = ".exe" if os.name == "nt" else ""
    places = [given] if given else [ROOT / f"target/release/{source}{suffix}", ROOT / f"{kit}{suffix}"]
    for place in places:
        if place.is_file():
            return place.resolve()
    raise Rejected("program not found: " + " or ".join(map(str, places)))


def call(command, request=None):
    name = Path(command[0]).name
    try:
        done = subprocess.run([str(part) for part in command], capture_output=True, encoding="utf-8",
                              timeout=120, input="" if request is None else json.dumps(request, allow_nan=False))
        require(done.returncode == 0,
                f"{name} refused: {(done.stderr + ' ' + done.stdout).strip()[:600]}")
        return json.loads(done.stdout)
    except (OSError, ValueError, subprocess.TimeoutExpired) as why:
        raise Rejected(f"{name} failed: {why}") from why


def repeats(text):
    try:
        numbers = [int(part) for part in text.split(",")]
    except ValueError:
        raise Rejected(f"repeats must be integers such as 1,2, got {text!r}") from None
    require(len(set(numbers)) == len(numbers), f"a repeat is listed twice: {text}")
    return numbers


def read(path):
    """{(repeat, speed): {side: force}}, magnitudes on the damper axis, and {repeat: role} if given."""
    try:
        with open(path, encoding="utf-8-sig", newline="") as stream:
            rows = [row for row in csv.reader(stream, strict=True) if any(cell.strip() for cell in row)]
    except (OSError, UnicodeError, csv.Error) as why:
        raise Rejected(f"cannot read the CSV as UTF-8: {why}") from why
    columns = [name.strip() for name in rows[0]] if rows else []
    require(columns in (COLUMNS, EXTRACTED), "the first line must be exactly, in this order: "
            + ",".join(COLUMNS) + " or " + ",".join(EXTRACTED))
    table, roles, cycles = {}, {}, set()
    for number, row in enumerate(rows[1:], 1):
        require(len(row) == len(columns), f"data row {number}: needs {len(columns)} cells")
        cell = dict(zip(columns, row))
        try:
            repeat, cycle = int(cell["test_repeat"]), int(cell.get("source_cycle", 1))
            speed, *forces = (float(cell[name]) for name in COLUMNS[1:])
        except ValueError:
            raise Rejected(f"data row {number}: needs an integer repeat"
                           f"{' and source_cycle' if columns == EXTRACTED else ''} and three numbers") from None
        if columns == EXTRACTED:
            role = cell["role"].strip()
            require(cycle >= 1, f"data row {number}: source_cycle must be 1 or more")
            require((repeat, cycle) not in cycles, f"data row {number}: repeat {repeat} already has cycle {cycle}")
            require(role in ROLES, f"data row {number}: role must be calibration or validation, got {role!r}")
            require(roles.setdefault(repeat, role) == role, f"data row {number}: repeat {repeat} has two roles")
            cycles.add((repeat, cycle))
        require(0 < speed <= MAX_SPEED, f"data row {number}: speed_mps must be above 0 and at most "
                                        f"{MAX_SPEED:g} m/s, got {speed:g}. Use m/s, not mm/s")
        require(all(0 < f <= MAX_FORCE for f in forces),
                f"data row {number}: forces must be positive magnitudes in N, at most {MAX_FORCE:g}")
        require((repeat, speed) not in table, f"data row {number}: repeat {repeat} already has {speed:g} m/s")
        table[repeat, speed] = dict(zip(FORCE, forces))
    return table, roles


def fit(bench, table, roles, calibration, validation):
    both = set(calibration) & set(validation)
    require(not both, f"repeats used for both calibration and validation: {sorted(both)}")
    found = {repeat for repeat, _ in table}
    missing = set(calibration + validation) - found
    require(not missing, f"repeats not in the CSV: {sorted(missing)}, available: {sorted(found)}")
    for role, chosen in zip(ROLES, (calibration, validation)):
        for repeat in chosen:
            require(roles.get(repeat, role) == role,
                    f"repeat {repeat} is marked {roles.get(repeat)} in the CSV but was given for {role}")
    for side in FORCE:
        top = max(forces[side] for (repeat, _), forces in table.items() if repeat in calibration)
        require(top >= MIN_TOP_FORCE, f"{side} force never exceeds {MIN_TOP_FORCE:g}. Use N, not kN")
    request = {role: [{"rate_mps": SIGN[side] * speed, "force_n": SIGN[side] * forces[side]}
                      for (repeat, speed), forces in table.items() if repeat in chosen for side in FORCE]
               for role, chosen in zip(ROLES, (calibration, validation))}
    return call([bench, "-"], {"damper_fit": request})["fit"], sorted(found - set(calibration + validation))


def to_wheel(damper, ratio):
    """Wheel speed v gives damper speed r v, and wheel force is r times damper force."""
    return {name: value / ratio if name.endswith("knee_mps") else value * ratio * ratio
            for name, value in damper.items()}


def compare(bench, damper, wheel, ratio, speeds):
    """Largest relative difference of wheel force and r times damper force, by the solver."""
    def forces(coefficients, scale):
        rates = [sign * speed * scale for speed in speeds for sign in (1, -1)]
        report = call([bench, "-"], {"suspension": coefficients, "damper_rates_mps": rates})
        return [point["force_n"] for point in report["damper"]]

    pairs = list(zip(forces(wheel, 1 / ratio), forces(damper, 1)))
    require(all(own for _, own in pairs), "the fitted damper gives zero force at a calibration speed")
    worst = max(abs(at_wheel - ratio * own) / abs(ratio * own) for at_wheel, own in pairs)
    require(worst < 1e-9, f"wheel and damper forces differ by {worst:g}")
    return worst


def unique(pairs):
    names = [name for name, _ in pairs]
    repeated = sorted({name for name in names if names.count(name) > 1})
    require(not repeated, f"the template repeats a key in one object: {repeated}")
    return dict(pairs)


def without(case, index, names):
    """The case with these values of one axle removed. Changes and returns its argument."""
    for name in names:
        case["vehicle"]["suspension"][index].pop(name, None)
    return case


def make_case(vms, template, axle, wheel, out):
    try:
        source = Path(template).read_text(encoding="utf-8-sig")
        case = json.loads(source, object_pairs_hook=unique)
    except (OSError, ValueError) as why:
        raise Rejected(f"cannot read the template: {why}") from why
    try:
        model = f"{case['model']['id']}@{case['model']['version']}"
        axles = case["vehicle"].get("suspension")
    except (KeyError, TypeError, AttributeError):
        raise Rejected("the template is not a full-car case") from None
    require(model in MODELS, f"the template must be {' or '.join(MODELS)}, got {model}")
    require(isinstance(axles, list) and len(axles) == 2 and all(isinstance(a, dict) for a in axles),
            "the template needs vehicle.suspension with a front and a rear entry")
    before = call([vms, "plan", "-"], case)["input"]
    index = ("front", "rear").index(axle)
    axles[index].update(wheel)
    require(call([vms, "validate", "-"], case).get("status") == "valid", "vms validate did not accept the case")
    plan = call([vms, "plan", "-"], case)
    # The resolved case may differ from the resolved template in six numbers only.
    before["vehicle"]["suspension"][index].update(wheel)
    require(before == plan["input"], "the resolved case changed outside the damper")
    content = (json.dumps(case, indent=2, ensure_ascii=False, allow_nan=False) + "\n").encode("utf-8")
    # So must the file itself: vehicle choice, edited values, commands and road stay as written.
    require(without(json.loads(content), index, wheel) == without(json.loads(source), index, wheel),
            "the saved case changed outside the damper")
    try:
        with open(out, "xb") as stream:
            stream.write(content)
    except OSError as why:
        raise Rejected(f"cannot create the case: {why}") from why
    return {"path": str(out), "template": str(template), "model": model, "case_id": case["case_id"],
            "axle": axle, "changed": [f"/vehicle/suspension/{index}/{name}" for name in wheel],
            "plan_hash": plan["plan_hash"]}


def warn(fitted, speeds):
    for side, f in fitted.items():
        low, high = f["knee_range_mps"]
        if not all(0 < f[name] < SLOPE_LIMIT for name in NAMES[:2]):
            yield f"{side}: a slope is at its limit"
        if f["knee_mps"] <= KNEE_LIMITS[0] * 1.001 or f["knee_mps"] >= KNEE_LIMITS[1] * 0.999:
            yield f"{side}: the knee is at its limit"
        elif not speeds[0] <= f["knee_mps"] <= speeds[-1]:
            yield f"{side}: the knee is outside the calibration speeds"
        if high > 3 * low:
            yield f"{side}: the knee is weakly determined, {low:.3g} to {high:.3g} m/s fit almost equally"
        if f["validation"]["rmse_n"] >= f["linear_validation"]["rmse_n"]:
            yield f"{side}: on the validation repeats the fit is no better than one constant slope"


def write_example(bench, out):
    rates = [sign * v for v in EXAMPLE_SPEEDS for sign in SIGN.values()]
    points = call([bench, "-"], {"suspension": EXAMPLE, "damper_rates_mps": rates})["damper"]
    force = {p["rate_mps"]: abs(p["force_n"]) for p in points}
    try:
        with open(out, "x", encoding="utf-8", newline="") as stream:
            writer = csv.writer(stream, lineterminator="\n")
            writer.writerow(COLUMNS)
            for repeat, scale in EXAMPLE_SCALE.items():
                writer.writerows([repeat, v, scale * force[v], scale * force[-v]] for v in EXAMPLE_SPEEDS)
    except OSError as why:
        raise Rejected(f"cannot create the example: {why}") from why
    return {"status": "ok", "example": str(out), "synthetic": True, "damper": EXAMPLE,
            "repeat_scale": EXAMPLE_SCALE}


def run(argv):
    parser = Parser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("csv", nargs="?", type=Path, help="columns " + ",".join(COLUMNS)
                        + " or the six of extract_components.py")
    parser.add_argument("--example", type=Path, metavar="NEW_CSV", help="write a synthetic table and stop")
    parser.add_argument("--calibration-repeats", metavar="1,2")
    parser.add_argument("--validation-repeats", metavar="3")
    parser.add_argument("--motion-ratio", type=float, metavar="R", help="damper speed / wheel speed")
    parser.add_argument("--axle", choices=("front", "rear"))
    parser.add_argument("--template", type=Path, metavar="JSON", help="existing case of " + " or ".join(MODELS))
    parser.add_argument("--out-case", type=Path, metavar="NEW_JSON")
    parser.add_argument("--bench", type=Path, help="component bench program")
    parser.add_argument("--vms", type=Path, help="vms program")
    args = parser.parse_args(argv)
    needed = ("csv", "calibration_repeats", "validation_repeats", "motion_ratio", "axle", "template", "out_case")
    given = [name for name in needed if getattr(args, name) is not None]
    if args.example:
        require(not given, "--example takes no fit options")
        return write_example(program(args.bench, "examples/bench", "vms-components"), args.example)
    require(len(given) == len(needed), "missing: " + ", ".join(sorted(set(needed) - set(given))))
    ratio = args.motion_ratio
    require(RATIO[0] <= ratio <= RATIO[1], f"--motion-ratio must be {RATIO[0]:g} to {RATIO[1]:g}, got {ratio:g}")
    require(not args.out_case.exists(), f"already exists: {args.out_case}")
    bench = program(args.bench, "examples/bench", "vms-components")
    vms = program(args.vms, "vms", "vms")

    calibration, validation = repeats(args.calibration_repeats), repeats(args.validation_repeats)
    table, roles = read(args.csv)
    fitted, unused = fit(bench, table, roles, calibration, validation)
    speeds = sorted({speed for repeat, speed in table if repeat in calibration})
    require(speeds[-1] / ratio <= MAX_SPEED, f"the wheel speed exceeds {MAX_SPEED:g} m/s")
    damper = {f"{side}_{name}": fitted[side][name] for side in FORCE for name in NAMES}
    wheel = to_wheel(damper, ratio)
    difference = compare(bench, damper, wheel, ratio, speeds)
    warnings = list(warn(fitted, speeds))
    case = make_case(vms, args.template, args.axle, wheel, args.out_case)
    return {"status": "ok", "motion_ratio": ratio, "calibration_repeats": calibration,
            "validation_repeats": validation, "unused_repeats": unused,
            "damper_axis_fit": fitted, "damper": damper, "wheel": wheel,
            "calibration_speed_mps": {"damper": [speeds[0], speeds[-1]],
                                      "wheel": [speeds[0] / ratio, speeds[-1] / ratio]},
            "wheel_force_max_relative_difference": difference,
            "warnings": warnings, "case": case}


def main(argv=None):
    try:
        report, code = run(argv), 0
    except Rejected as why:
        report, code = {"status": "rejected", "error": str(why)}, 2
    except Exception as why:  # Callers read JSON, so nothing may end in a traceback.
        report, code = {"status": "rejected", "error": f"unexpected {type(why).__name__}: {why}"}, 2
    print(json.dumps(report, indent=2, allow_nan=False))
    return code


if __name__ == "__main__":
    sys.exit(main())
