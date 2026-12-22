"""Validate and run the locally built win64 VMS FMU with FMPy. Never load vendor FMUs."""
import argparse
import csv
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import tempfile
from zipfile import ZipFile

import fmpy
import numpy as np
from fmpy.validation import validate_fmu

ROOT = Path(__file__).resolve().parents[1]
EXAMPLES = ROOT / "examples/quarter"
NAMES = ("body_az_mps2", "tire_fz_n", "body_z_m", "wheel_z_m")


def check(condition, message):
    if not condition:
        raise RuntimeError(message)


def verify_artifact(path):
    expected = {
        "modelDescription.xml": ROOT / "crates/vms-fmi2/modelDescription.xml",
        "binaries/win64/vms_fmi2.dll": ROOT / "target/release/vms_fmi2.dll",
    }
    with ZipFile(path) as archive:
        check(sorted(archive.namelist()) == sorted(expected), "unexpected FMU members")
        for name, local in expected.items():
            check(archive.read(name) == local.read_bytes(), f"FMU differs from local build: {name}")
    problems = validate_fmu(str(path))
    check(not problems, problems)


def run(cli, path, case_name, height, length):
    case = json.loads((EXAMPLES / "replay.json").read_text(encoding="utf-8"))
    case["road"]["interpolation"] = "hold"
    steps = case["solver"]["duration_us"] // case["solver"]["step_us"]
    dt = case["solver"]["step_us"] / 1e6
    schedule = np.zeros(steps + 1, dtype=[("time", "f8"), ("road_z_m", "f8")])
    t = np.arange(steps + 1, dtype=float) * dt
    schedule["time"] = t
    region = ((t * (30.0 / 3.6)) - 5.0) / length
    mask = (region >= 0.0) & (region <= 1.0)
    schedule["road_z_m"][mask] = 0.5 * height * (1.0 - np.cos(2*np.pi*region[mask]))

    # No controller or fitted offset. Both implementations sample outputs before
    # the next input update and hold the current road over the communication step.
    values = fmpy.simulate_fmu(
        str(path), start_time=0.0, stop_time=t[-1], output_interval=dt,
        fmi_type="CoSimulation", input=schedule, output=list(NAMES), timeout=30,
    )
    check(len(values) == steps + 1, "FMU returned a partial run")
    check(np.max(np.abs(values["time"] - t)) < 1e-10, "FMU time grid differs")

    with tempfile.TemporaryDirectory(prefix="vms-fmi-") as tmp:
        work = Path(tmp)
        cfg = json.loads((EXAMPLES / "si.map.json").read_text(encoding="utf-8"))
        del cfg["body_az"], cfg["tire_fz"], cfg["force_observation"]
        cfg["source_tool"] = "Synthetic road for verification"
        (work / "map.json").write_text(json.dumps(cfg), encoding="utf-8")
        (work / "case.json").write_text(json.dumps(case), encoding="utf-8")
        with (work / "road.csv").open("w", encoding="utf-8", newline="") as out:
            writer = csv.writer(out)
            writer.writerow(["time_s", "road_z_m"])
            writer.writerows(zip(t.tolist(), schedule["road_z_m"].tolist()))
        proc = subprocess.run(
            [str(cli), "run", "case.json", "--source", "road.csv", "--map", "map.json", "--json"],
            cwd=work, timeout=30, capture_output=True, text=True, encoding="utf-8", check=False)
        check(proc.returncode == 0, proc.stdout + proc.stderr)
        response = json.loads(proc.stdout)
        check(response["status"] == "succeeded" and response["ticks"] == steps, response)
        csv_path = (work / response["results"]).resolve().with_name("signals.csv")
        check(csv_path.is_relative_to(work.resolve()), "signals outside working directory")
        ref = np.genfromtxt(csv_path, names=True, delimiter=",")
    check(len(ref) == len(values), "sample count differs")
    check(np.max(np.abs(ref["time_s"] - t)) < 1e-10, "CLI time grid differs")
    errors = {name: float(np.max(np.abs(values[name] - ref[name]))) for name in NAMES}
    for name, limit in zip(NAMES, [1e-9, 1e-6, 1e-12, 1e-12]):
        check(errors[name] <= limit, (case_name, name, errors[name], limit))
    check(np.array_equal(ref["tire_fz_n"] == 0, values["tire_fz_n"] == 0), "contact mask differs")
    check(bool(np.any(values["tire_fz_n"] == 0)) == (case_name == "lift"), "unexpected contact")
    print(json.dumps({"case": case_name, "samples": len(ref), "max_abs_error": errors}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--fmu", type=Path, default=ROOT / "dist/vms-quarter-win64.fmu")
    args = parser.parse_args()
    path = args.fmu.resolve()
    verify_artifact(path)
    print("FMPy", fmpy.__version__, "FMU SHA256", sha256(path.read_bytes()).hexdigest())
    for name, height, length in [("flat", 0, 1.5), ("bump", .02, 1.5), ("lift", .10, .50)]:
        run(ROOT / "target/release/vms.exe", path, name, height, length)
    print("PASS: local FMU vs CLI, FMI 2.0 Co-Simulation, 1 ms hold")


if __name__ == "__main__":
    main()
