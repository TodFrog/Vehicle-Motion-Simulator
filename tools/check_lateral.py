"""Compare digitized single-wheel gain and lag with Rust. See docs/lateral.md."""
import argparse
import csv
import hashlib
import io
import json
import math
import os
from pathlib import Path
import subprocess

import numpy as np
from scipy.optimize import least_squares

FIT = (2000, 4000, 6000)
CHECK = (3000, 5000)
SPEEDS = (30, 40, 50, 60, 70)
FIELDS = ("cornering_stiffness_N_per_rad", "relaxation_length_m")
KEYS = ("stiffness_y", "stiffness_load_y", "carcass_y_n_per_m", "relaxation_speed_y_s_per_m")
DEFAULT = [18., .5, 150000.]
ROOT = Path(__file__).resolve().parents[1]


def references(data, loads):
    points = {}
    for row in csv.DictReader(io.StringIO(data.decode("utf-8-sig"))):
        load = int(row["normal_load_N"])
        if load not in FIT + CHECK:
            raise ValueError("unexpected load")
        if load not in loads:
            continue
        key = load, int(row["speed_kmh"])
        if key in points or key[1] not in SPEEDS:
            raise ValueError(f"duplicate or invalid condition {key}")
        if [float(row[k]) for k in ("inflation_pressure_kPa", "tire_temperature_C",
                                  "slip_amplitude_deg", "frequency_Hz")] != [230, 60, 2, 1]:
            raise ValueError(f"wrong test settings {key}")
        points[key] = {}
        for field, flag in zip(FIELDS, ("fig10_marker_overlap", "fig5_marker_overlap")):
            if row[flag] == "True" and row[field] == "":
                continue
            value = float(row[field])
            if row[flag] != "False" or not math.isfinite(value) or value <= 0:
                raise ValueError(f"invalid marker {key} {field}")
            points[key][field] = value
    if len(points) != len(loads) * len(SPEEDS):
        raise ValueError("missing operating condition")
    return points


def simulate(exe, params, loads, steps=2000, periods=4):
    request = dict(zip(KEYS, params), loads_n=loads, steps_per_period=steps, periods=periods)
    process = subprocess.run([exe], input=json.dumps(request), text=True, stdout=subprocess.PIPE,
                             check=True, timeout=60)
    rows = json.loads(process.stdout)
    predictions = {(r["normal_load_n"], r["speed_kmh"]):
                   {f: r[f.lower()] for f in FIELDS} for r in rows}
    if len(rows) != len(predictions) or set(predictions) != {(l, s) for l in loads for s in SPEEDS}:
        raise ValueError("unexpected solver output grid")
    return predictions


def errors(predictions, measured, load, field):
    keys = [(load, s) for s in SPEEDS if field in measured[load, s]]
    if not keys:
        raise ValueError(f"no usable {field} for {load} N")
    expected = np.array([measured[k][field] for k in keys])
    delta = np.array([predictions[k][field] for k in keys]) - expected
    return delta, delta / expected


def summary(predictions, measured, loads):
    result = {}
    for f in FIELDS:
        grouped = [errors(predictions, measured, load, f) for load in loads]
        result[f] = dict(
            n_by_load=[len(e) for e, _ in grouped],
            rmse=math.sqrt(np.mean([np.mean(e**2) for e, _ in grouped])),
            relative_rms_pct=100 * math.sqrt(np.mean([np.mean(r**2) for _, r in grouped])),
            bias=np.mean([e.mean() for e, _ in grouped]),
            max_abs=max(float(np.max(abs(e))) for e, _ in grouped),
            bias_by_load=[e.mean() for e, _ in grouped],
        )
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("csv", type=Path)
    parser.add_argument("--exe", type=Path, default=ROOT / "target/release/examples" /
                        ("lateral.exe" if os.name == "nt" else "lateral"))
    args = parser.parse_args()
    data = args.csv.read_bytes()
    train = references(data, FIT)

    def residual(x):
        prediction = simulate(args.exe, x, FIT)
        parts = []
        for load in FIT:
            for field in FIELDS:
                _, relative = errors(prediction, train, load, field)
                parts.append(relative / math.sqrt(len(relative)))
        return np.concatenate(parts)

    fit = least_squares(residual, DEFAULT, bounds=([5, 0, 40000], [40, 5, 400000]),
                        x_scale=DEFAULT, max_nfev=60, ftol=1e-10, xtol=1e-10, gtol=1e-10)
    if not fit.success:
        raise RuntimeError(fit.message)
    params = fit.x.tolist()
    # Exploratory follow-up after inspecting the original two held loads.
    # Keep the same fitting loads, residuals, weights and optimizer tolerances.
    speed = least_squares(residual, params + [.05], bounds=([5, 0, 40000, 0], [40, 5, 400000, 1]),
                          x_scale=DEFAULT + [.05], max_nfev=60, ftol=1e-10, xtol=1e-10, gtol=1e-10)
    if not speed.success:
        raise RuntimeError(speed.message)
    extended = speed.x.tolist()
    held = references(data, CHECK)
    report = dict(csv_sha256=hashlib.sha256(data).hexdigest(), fit_loads_n=FIT, check_loads_n=CHECK,
                  parameters=dict(zip(KEYS, params)), active_bounds=fit.active_mask.tolist())
    report["exploratory_parameters"] = dict(zip(KEYS, extended), relaxation_cap_mps=20.)
    report["exploratory_active_bounds"] = speed.active_mask.tolist()
    # Post-fit diagnostic. Endpoint differences use only readable markers.
    def speed_change(points):
        f = FIELDS[1]
        return [points[l, 70][f] - points[l, 30][f]
                if all(f in points[l, s] for s in (30, 70)) else None for l in CHECK]

    report["reference_check_delta_length_m_70_minus_30"] = speed_change(held)
    for name, x in (("default", DEFAULT), ("adjusted", params), ("exploratory", extended)):
        p = simulate(args.exe, x, FIT + CHECK)
        report[name] = dict(fit=summary(p, train, FIT), check=summary(p, held, CHECK))
        report[name]["check_delta_length_m_70_minus_30"] = speed_change(p)
        report[name]["check_length_bias_m_by_kmh"] = {
            s: np.mean([p[l, s][FIELDS[1]] - held[l, s][FIELDS[1]]
                        for l in CHECK if FIELDS[1] in held[l, s]]) for s in SPEEDS
        }
        for label, steps, periods in (("half_step", 4000, 4), ("longer", 2000, 8)):
            q = simulate(args.exe, x, FIT + CHECK, steps, periods)
            change = max(abs(q[k][f] / p[k][f] - 1) for k in q for f in FIELDS)
            if not change < 1e-5:
                raise RuntimeError(f"{name} {label} sensitivity {change}")
            report[name][label + "_max_relative_change"] = change
    report["fixed_other_parameters_sensitivity"] = {}
    for factor in (.9, 1.1):
        q = extended[-1] * factor
        if 0 < q <= 1:
            p = simulate(args.exe, extended[:-1] + [q], CHECK)
            report["fixed_other_parameters_sensitivity"][str(factor)] = {
                f: v["rmse"] for f, v in summary(p, held, CHECK).items()
            }
    print(json.dumps(report, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
