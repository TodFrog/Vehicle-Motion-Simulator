"""Synthetic full-car CPU checks through the release CLI. Uses only the standard library.

Numerical limits are regression budgets for these fixtures. RK4 and ROS2W share
the force law, so their agreement only checks integration. See MODEL.md.
"""
import argparse
import csv
import hashlib
import json
import math
import subprocess
import tempfile
from pathlib import Path

from package_windows import VERSION

DEFAULT = Path(__file__).resolve().parents[1] / "target/release/vms.exe"
WHEELS = ("fl", "fr", "rl", "rr")
G = 9.80665
MS, MU, A, B, R, GRIP = 1320.0, 40.0, 1.2, 1.6, 0.32, 0.95
DURATION_US = 1_000_000
# Per-channel absolute budgets for the finest W step. Compare all methods
# at common physical times. Tire channels use the maximum over four wheels.
BUDGET = {
    "x_m": 2e-5, "y_m": 2e-5, "heave_m": 2e-6,
    "roll_rad": 2e-6, "pitch_rad": 2e-6, "yaw_rad": 2e-6,
    "vx_mps": 1e-4, "vy_mps": 1e-4, "vz_mps": 1e-4,
    "roll_rate_rad_s": 1e-4, "pitch_rate_rad_s": 1e-4, "yaw_rate_rad_s": 1e-4,
    "body_ax_mps2": 0.005, "body_ay_mps2": 0.005, "body_az_mps2": 0.005,
    "wheel_z_m": 5e-6, "wheel_vz_mps": 0.0005, "wheel_angle_rad": 0.0002,
    "spin_rad_s": 0.005, "compression_m": 5e-6, "suspension_n": 2.0,
    "tire_fz_n": 2.0, "tire_fx_n": 2.0, "tire_fy_n": 2.0,
    "slip_ratio": 5e-5, "slip_angle_rad": 5e-5, "road_m": 2e-6,
    "wheel_torque_nm": 1e-10, "steer_rad": 1e-12,
}


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


class Audit:
    def __init__(self, exe, root):
        self.exe, self.root = exe, root
        self.failures = []
        self.metrics = {}
        self.report = {"scope": "synthetic full-car-14 CPU/f64", "metrics": self.metrics,
                       "runs": {}, "failures": self.failures}

    def at_most(self, name, value, limit):
        require(math.isfinite(value), f"{name} nonfinite")
        self.metrics[name] = {"value": value, "max": limit}
        if value > limit:
            self.failures.append(name)

    def above(self, name, value, limit):
        require(math.isfinite(value), f"{name} nonfinite")
        self.metrics[name] = {"value": value, "exclusive_min": limit}
        if not value > limit:
            self.failures.append(name)

    def cli(self, cwd, *args, case=None):
        proc = subprocess.run([str(self.exe), *args], cwd=cwd, capture_output=True,
                              input=json.dumps(case).encode() if case else None, timeout=60)
        if proc.returncode:
            raise ValueError(f"{cwd.name}/{args[0]}: {(proc.stderr or proc.stdout).decode('utf8', 'replace')[:600]}")
        return json.loads(proc.stdout)

    def run(self, name, speed=36., side="both", height=0., step=1000, method="ros2w", **commands):
        cwd = self.root / name
        cwd.mkdir()
        case = {
            "schema_version": "1.0", "case_id": name,
            "model": {"id": "full-car-14", "version": "1.0.0"},
            "vehicle": {"preset": "sedan-demo@1.0.0", "sprung_mass_kg": MS,
                        "unsprung_mass_kg": MU, "a_m": A, "b_m": B, "wheel_radius_m": R, "mu": GRIP},
            "speed_kmh": speed,
            "road": {"kind": "raised_cosine", "track": side, "height_m": height,
                     "front_distance_m": 2., "length_m": 1.5},
            "controls": {"ramp_s": 0.3, **commands},
            "solver": {"method": method, "step_us": step, "duration_us": DURATION_US},
            "compute": {"backend": "cpu", "precision": "f64"}, "seed": 42,
        }
        receipt = self.cli(cwd, "run", "-", case=case)
        n = DURATION_US // step + 1
        require(receipt["status"] == "succeeded" and receipt["case_id"] == name
                and receipt["backend"] == "cpu" and receipt["precision"] == "f64"
                and receipt["samples"] == n, name + " receipt")
        exported = self.cli(cwd, "export", receipt["run_id"], "--out", "trace.csv")
        require(exported["samples"] == n, name + " export length")
        with (cwd / "trace.csv").open(newline="", encoding="utf8") as f:
            reader = csv.reader(f)
            names = next(reader)
            columns = {key: [] for key in names}
            require(len(names) == len(columns) == 72, name + " column count")
            for row in reader:
                for col, value in zip(columns.values(), row, strict=True):
                    col.append(float(value))
        require(len(columns["time_s"]) == n and all(math.isfinite(x) for col in columns.values() for x in col),
                name + " trace length or nonfinite value")
        grid = max(abs(t - i * step / 1e6) for i, t in enumerate(columns["time_s"]))
        min_load = min(min(columns[w + "_tire_fz_n"]) for w in WHEELS)
        excess = max(math.hypot(x, y) - GRIP * z for w in WHEELS for x, y, z in zip(
            columns[w + "_tire_fx_n"], columns[w + "_tire_fy_n"], columns[w + "_tire_fz_n"]))
        self.report["runs"][name] = {"step_us": step, "method": method, "samples": n,
                                    "max_time_error_s": grid, "min_fz_n": min_load,
                                    "max_friction_excess_n": max(0., excess)}
        if grid > 1e-12:
            self.failures.append(name + " time grid")
        if min_load < 0:
            self.failures.append(name + " negative normal load")
        if excess > 1e-8:
            self.failures.append(name + " friction bound")
        az = columns["body_az_mps2"]
        peak = max(range(n), key=lambda i: abs(az[i]))
        summary = receipt["summary"]
        if (summary["peak_az_mps2"] != abs(az[peak]) or summary["peak_az_time_s"] != columns["time_s"][peak]
                or summary["tire_fz_n_at_peak"] != [columns[w + "_tire_fz_n"][peak] for w in WHEELS]):
            self.failures.append(name + " peak summary")
        return columns

    def analytic(self):
        speed = 42.12
        free = self.run("coast", speed=speed)
        v = speed / 3.6
        times = free["time_s"]
        self.report["coast_speed_kmh"] = speed
        self.at_most("coast_x_error_m", max(abs(x - t*v) for x, t in zip(free["x_m"], times)), 1e-9)
        self.at_most("coast_vx_error_mps", max(abs(x - v) for x in free["vx_mps"]), 1e-10)
        self.at_most("coast_spin_error_rad_s", max(abs(x - v/R) for w in WHEELS
                                                   for x in free[w + "_spin_rad_s"]), 1e-9)
        self.at_most("coast_angle_error_rad", max(abs(x - t*v/R) for w in WHEELS
                                                  for x, t in zip(free[w + "_wheel_angle_rad"], times)), 1e-9)
        for w in WHEELS:
            fz = G * (MU + MS * (B if w[0] == "f" else A) / (2 * (A + B)))
            self.at_most(w + "_static_load_error_n", max(abs(x - fz) for x in free[w + "_tire_fz_n"]), 1e-8)

        commands = dict(front_steer_deg=3., rear_steer_deg=-2.)
        stationary = self.run("stationary", speed=0, **commands)
        for key in ("x_m", "y_m", "yaw_rad", "vx_mps", "vy_mps", "yaw_rate_rad_s"):
            self.at_most("stationary_" + key, max(map(abs, stationary[key])), 1e-12)
        front = self.run("front", front_steer_deg=3.)
        rear = self.run("rear", rear_steer_deg=2.)
        opposite = self.run("opposite", **commands)
        self.above("front_yaw_rad", front["yaw_rad"][-1], 0.01)
        self.above("negative_rear_yaw_rad", -rear["yaw_rad"][-1], 0.01)
        self.above("opposite_extra_yaw_rad", opposite["yaw_rad"][-1] - front["yaw_rad"][-1], 0.01)
        for w in WHEELS:
            expected = math.radians(3 if w[0] == "f" else -2)
            self.at_most(w + "_steer_error_rad", abs(opposite[w + "_steer_rad"][-1] - expected), 1e-12)
        for axle, wheel in (("front", "fl"), ("rear", "rl")):
            driven = self.run(axle + "-drive", **{axle + "_drive_nm": 180.})
            self.above(axle + "_speed_gain_mps", driven["vx_mps"][-1] - 10., 0.1)
            self.above(axle + "_forward_force_n", driven[wheel + "_tire_fx_n"][-1], 1.)
        braking = self.run("brake", brake_nm=250.)
        self.above("speed_loss_mps", 10. - braking["vx_mps"][-1], 0.1)
        self.above("nose_down_rad", braking["pitch_rad"][-1], 0.)

    def dynamics(self):
        args = dict(side="left", height=0.02, front_steer_deg=2., rear_steer_deg=-0.5, rear_drive_nm=60.)
        coarse = self.run("left", **args)
        mirror = self.run("right", side="right", height=0.02, front_steer_deg=-2.,
                          rear_steer_deg=0.5, rear_drive_nm=60.)
        self.above("left_bump_m", max(coarse["fl_road_m"]), 0.019)
        self.at_most("right_flat_m", max(map(abs, coarse["fr_road_m"])), 1e-12)
        for key in ("x_m", "heave_m", "pitch_rad", "y_m", "yaw_rad", "roll_rad", "body_ay_mps2"):
            sign = 1 if key in ("x_m", "heave_m", "pitch_rad") else -1
            self.at_most("mirror_" + key, max(abs(x - sign*y) for x, y in zip(coarse[key], mirror[key])), 1e-9)
        self.at_most("mirror_load_n", max(abs(x-y) for w, other in zip(WHEELS, ("fr","fl","rr","rl"))
                                           for x, y in zip(coarse[w + "_tire_fz_n"], mirror[other + "_tire_fz_n"])), 1e-6)

        reference = self.run("rk4", method="rk4", step=250, **args)
        grids = [coarse, self.run("medium", step=500, **args), self.run("fine", step=250, **args)]
        errors = self.report["max_abs_errors"] = {}
        self.report["comparison"] = "ROS2W at 1000, 500, 250 us vs RK4 internal 50 us, shared 1 ms samples"
        self.report["refinement"] = "Each non-command error must fall to <=65% or <=1e-10 in that channel's units"
        for key, limit in BUDGET.items():
            keys = [key] if key in reference else [w + "_" + key for w in WHEELS]
            values = [max(abs(x-y) for k in keys for x,y in zip(trace[k][::stride], reference[k][::4], strict=True))
                      for trace, stride in zip(grids, (1,2,4))]
            errors[key] = {"values": values, "fine_limit": limit}
            if values[2] > limit:
                self.failures.append("fine " + key)
            # Require each halving to shrink the error on active outputs.
            # Commands are analytic and identical at shared times.
            if key not in ("steer_rad", "wheel_torque_nm"):
                if any(y > max(0.65*x, 1e-10) for x, y in zip(values, values[1:])):
                    self.failures.append("refinement " + key)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("vms", type=Path, nargs="?", default=DEFAULT)
    parser.add_argument("--out", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="vms-full-") as root:
        audit = Audit(args.vms.resolve(), Path(root))
        if args.out and args.out.exists():
            audit.failures.append(f"Refusing to overwrite {args.out}")
            audit.report["status"] = "FAIL"
            print(json.dumps(audit.report))
            return 1
        try:
            audit.report["exe_sha256"] = hashlib.sha256(audit.exe.read_bytes()).hexdigest()
            version = audit.cli(Path(root), "version")["app_version"]
            audit.report["app_version"] = version
            require(version == VERSION, f"expected vms {VERSION}")
            audit.analytic()
            audit.dynamics()
            require(hashlib.sha256(audit.exe.read_bytes()).hexdigest() == audit.report["exe_sha256"],
                    "executable changed during audit")
        except (OSError, ValueError, TypeError, KeyError, IndexError, StopIteration, csv.Error,
                subprocess.SubprocessError) as exc:
            audit.failures.append(f"{type(exc).__name__}: {exc}")
        audit.report["status"] = "FAIL" if audit.failures else "PASS"
        if args.out:
            try:
                with args.out.open("x", encoding="utf8") as f:
                    json.dump(audit.report, f, indent=2, allow_nan=False)
            except OSError as exc:
                audit.failures.append(str(exc))
                audit.report["status"] = "FAIL"
        print(json.dumps(audit.report, allow_nan=False))
        return int(bool(audit.failures))


if __name__ == "__main__":
    raise SystemExit(main())
