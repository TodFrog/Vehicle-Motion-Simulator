"""Independent CPU quarter-car check. Run with a vms path or --reference-only."""

import argparse
import copy
import csv
import json
import math
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np
from scipy.integrate import solve_ivp

CASE = Path(__file__).resolve().parents[1] / "examples/quarter/bump.json"
COLUMNS = (
    "time_s", "road_z_m", "body_z_m", "body_vz_mps", "wheel_z_m",
    "wheel_vz_mps", "body_az_mps2", "wheel_az_mps2", "susp_compression_m",
    "tire_fz_n",
)
# Absolute SI error budgets on every sample, ordered as COLUMNS. The smooth
# case tests RK4 order. Crossing a contact boundary reduces the local order,
# so allow a larger envelope and separately check the exact sampled mask.
LIMITS = {
    "bump": (1e-10, 1e-11, 2e-8, 2e-6, 2e-7, 2e-5, 2e-4, 2e-3, 3e-7, 0.05),
    "lift": (1e-10, 1e-11, 2e-5, 1e-3, 1e-4, 1e-2, 0.06, 1.0, 1.2e-4, 21.0),
}
STEPS = (1000, 500)
MAX_STEP = 0.00025


def require(ok, why):
    if not ok:
        raise ValueError(why)


def reference(case):
    """Restart at each road endpoint and each tire lift or landing root."""
    vehicle, road, solver = (case[k] for k in ("vehicle", "road", "solver"))
    ms, mu = vehicle["sprung_mass_kg"], vehicle["unsprung_mass_kg"]
    ks, cs = vehicle["spring_n_m"], vehicle["damper_n_s_m"]
    kt = vehicle["tire_n_m"]
    weight = (ms + mu) * 9.80665
    velocity = road["speed_kmh"] / 3.6
    start = road["front_distance_m"] / velocity
    length = road["length_m"]
    end = start + length / velocity
    finish = solver["duration_us"] / 1e6
    require(0 < start < end < finish, "fixture must contain the complete bump")
    require(solver["duration_us"] % max(STEPS) == 0, "unaligned fixture duration")
    times = np.arange(0, solver["duration_us"] + 1, min(STEPS)) / 1e6

    def elevation(t):
        distance = velocity * t - road["front_distance_m"]
        if 0 <= distance <= length:
            return road["height_m"] * 0.5 * (1 - math.cos(math.tau * distance / length))
        return 0.0

    def contact_root(t, y):
        return weight + kt * (elevation(t) - y[2])

    contact_root.terminal = True
    touching = True

    def derivative(t, y):
        zs, vs, zu, vu = y
        suspension = ks * (zu - zs) + cs * (vu - vs)
        # Integrate each smooth branch only up to the switching surface.
        normal = contact_root(t, y) if touching else 0.0
        return vs, suspension / ms, vu, (normal - weight - suspension) / mu

    states = np.full((4, times.size), np.nan)
    switches = []
    left, initial = 0.0, np.zeros(4)
    for right in (start, end, finish):
        while left < right:
            contact_root.direction = -1 if touching else 1
            sol = solve_ivp(
                derivative, (left, right), initial, method="DOP853",
                max_step=MAX_STEP, rtol=1e-12, atol=1e-14,
                events=contact_root, dense_output=True,
            )
            require(sol.success and sol.t[-1] > left, f"reference stopped at {left} s")
            mask = (times >= left) & (times <= sol.t[-1])
            if mask.any():
                states[:, mask] = sol.sol(times[mask])
            left, initial = sol.t[-1], sol.y[:, -1]
            if sol.status == 1:
                switches.append(float(left))
                touching = not touching

    zs, vs, zu, vu = states
    height = np.array([elevation(t) for t in times])
    suspension = ks * (zu - zs) + cs * (vu - vs)
    normal = np.maximum(0, weight + kt * (height - zu))
    signals = np.column_stack((
        times, height, zs, vs, zu, vu, suspension / ms,
        (normal - weight - suspension) / mu, zu - zs, normal,
    ))
    require(np.isfinite(signals).all(), "incomplete reference grid")
    return signals, switches, start, weight


def run_cli(exe, case, step):
    request = copy.deepcopy(case)
    request["solver"]["step_us"] = step
    with tempfile.TemporaryDirectory(prefix="vms-check-") as tmp:
        root = Path(tmp).resolve()
        path = root / "case.json"
        path.write_text(json.dumps(request, allow_nan=False), encoding="utf-8")
        proc = subprocess.run(
            [str(exe), "run", str(path), "--json"], cwd=root, capture_output=True,
            text=True, encoding="utf-8", timeout=60, check=False,
        )
        require(proc.returncode == 0, f"CLI error {proc.returncode}: {proc.stderr} {proc.stdout}")
        reply = json.loads(proc.stdout)
        require(reply["status"] == "succeeded", f"CLI failed: {reply}")
        manifest = (root / reply["results"]).resolve()
        require(manifest.is_relative_to(root) and manifest.is_file(), "missing local manifest")
        require(manifest.name == "manifest.json" and manifest.parent.name == reply["run_id"],
                "run ID differs from manifest path")
        path = manifest.with_name("signals.csv").resolve()
        require(path.is_relative_to(root), "signals outside temporary directory")
        with path.open(encoding="utf-8-sig", newline="") as stream:
            reader = csv.reader(stream, strict=True)
            require(tuple(next(reader, [])) == COLUMNS, "unexpected signals header")
            data = np.asarray(list(reader), dtype=float)
    return data


def check(exe, name, case):
    fine, switches, start, weight = reference(case)
    require(len(switches) == (2 if name == "lift" else 0), "unexpected contact switches")
    print(f"{name}: static={weight:.9g} N, contact switches [s]={switches}")
    print("absolute limits", dict(zip(COLUMNS, LIMITS[name])))
    errors = []
    for step in STEPS:
        ref = fine[::step // min(STEPS)]
        loss = ref[:, -1] == 0
        label = f"{name} {step} us"
        print(f"{label}: reference n={len(ref)} loss={loss.sum()} "
              f"peak|body_az|={np.max(np.abs(ref[:, 6])):.10g} m/s^2 "
              f"peak|compression|={np.max(np.abs(ref[:, 8])):.10g} m "
              f"peak Fz={ref[:, -1].max():.10g} N")
        if exe is None:
            continue
        got = run_cli(exe, case, step)
        require(got.shape == ref.shape, f"{label}: shape {got.shape} expected {ref.shape}")
        require(np.isfinite(got).all(), f"{label}: nonfinite signals")
        static = got[ref[:, 0] < start, 1:]
        require(np.abs(static[:, :-1]).max() <= 1e-10
                and np.abs(static[:, -1] - weight).max() <= 1e-7,
                f"{label}: static equilibrium failed")
        require(np.all(got[:, -1] >= 0) and np.array_equal(got[:, -1] == 0, loss),
                f"{label}: wrong normal force sign or lift-off samples")
        error = np.max(np.abs(got - ref), axis=0)
        print(f"{label}: max abs error", dict(zip(COLUMNS, error.tolist())))
        for field, observed, limit in zip(COLUMNS, error, LIMITS[name]):
            require(observed <= limit, f"{label}: {field} error {observed} exceeds {limit}")
        errors.append(error[6])
    if exe is not None:
        # This is a two-grid diagnostic on this fixture, not a general order proof.
        factor = 8 if name == "bump" else 1
        print(f"{name}: body acceleration max error reduction "
              f"{errors[0] / max(errors[1], 1e-15):.6g}x, target >= {factor}x")
        require(errors[1] <= max(1e-10, errors[0] / factor), f"{name}: convergence failed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("vms", nargs="?", type=Path)
    parser.add_argument("--reference-only", action="store_true")
    args = parser.parse_args()
    if (args.vms is None) != args.reference_only:
        parser.error("provide either a vms executable or --reference-only")
    exe = args.vms.resolve(strict=True) if args.vms else None
    case = json.loads(CASE.read_text(encoding="utf-8-sig"))
    check(exe, "bump", case)
    lift = copy.deepcopy(case)
    lift["case_id"] = "quarter-lift"
    lift["road"].update(height_m=0.10, length_m=0.50)
    check(exe, "lift", lift)
    print("REFERENCE ONLY: CLI untested" if exe is None else "PASS: CPU dynamics")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError, KeyError, TypeError, csv.Error, subprocess.SubprocessError) as exc:
        print(f"FAIL: {exc}", file=sys.stderr)
        sys.exit(1)
