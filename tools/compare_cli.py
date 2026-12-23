"""Compare two vms executables on a fixed list of commands, byte for byte, offline.

    python -B tools/compare_cli.py OLD.exe NEW.exe [--full] [--gpu] [--only TEXT] [--jobs 5]

Use it for changes that must not alter any output. Every case runs once per executable in its own
new folder under the system's temporary directory, with the same relative paths. Compared are the
exit code, stdout, stderr and every file a case leaves behind. Only values that differ between two
runs of the same executable are replaced first, see `Case.normal`. The exit status is 0 when nothing
differs. A bug fix should show up here as exactly the differences it is meant to make.

--full creates and runs every scenario with every vehicle instead of one vehicle each.
--gpu adds sweeps that need a supported GPU. Only one process at a time can use it, so they wait for each other.

To add a case, write a function that takes `vms` (see `Case`) and register it with `@case(NAME)` or `add`.
"""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
RUN_ID = re.compile(rb"\b(run|lab)-[0-9a-f]{12,}-[0-9a-f]+(?:-\d+)?")
TIMING = re.compile(rb'("timings?"\s*:\s*)\{[^{}]*\}')
STATS_HASH = re.compile(rb'("stats_sha256"\s*:\s*")([0-9a-f]{64})"')
FULL = "bump left right steer brake advanced lateral rig contact rough slip driving aero ioniq5".split()
SHOWN = 12


class Case:
    """One case on one executable. `vms(...)` runs a command in the folder of the case."""

    def __init__(self, exe, root, name):
        self.exe, self.home = exe, root / name.replace("/", "+")
        self.home.mkdir()
        self.log, self.ids = [], {}

    def __call__(self, *args, stdin=b""):
        args = [str(a) for a in args]
        hidden = {"creationflags": subprocess.DETACHED_PROCESS} if os.name == "nt" else {}
        for _ in range(120):
            done = subprocess.run([self.exe, *args], cwd=self.home, input=stdin, capture_output=True, timeout=300,
                                  **hidden)
            if b'"GPU_BUSY"' not in done.stdout:
                break
            time.sleep(1)
        self.log.append((" ".join(args), done.returncode, done.stdout, done.stderr))
        return done.stdout

    def write(self, name, data):
        data = data if isinstance(data, (str, bytes)) else json.dumps(data, ensure_ascii=False, indent=1)
        (self.home / name).write_bytes(data.encode() if isinstance(data, str) else data)
        return name

    def edit(self, name, source, changes):
        """Copy an example with some values replaced: {"/vehicle/mu": 0.05}."""
        body = example(source)
        for pointer, value in changes.items():
            *path, last = [int(k) if k.isdigit() else k for k in pointer.split("/")[1:]]
            at = body
            for key in path:
                at = at[key]
            at[last] = value
        return self.write(name, body)

    def flip(self, path):
        """Change one bit in the middle of a file that the executable wrote."""
        file = self.home / path
        data = bytearray(file.read_bytes())
        data[len(data) // 2] ^= 1
        file.write_bytes(data)

    def normal(self, data, folder=None):
        """Replace what two runs of the same executable do not share, and nothing else."""
        def number(match):
            return b"%s-#%d" % (match[1], self.ids.setdefault(match[0], len(self.ids) + 1))

        def stats(match):
            # Covers the timing in stats.json. A wrong checksum stays visible.
            stored = hashlib.sha256((folder / "stats.json").read_bytes()).hexdigest().encode()
            return match[1] + (b"of stats.json" if stored == match[2] else match[2]) + b'"'

        data = TIMING.sub(rb'\1"-"', RUN_ID.sub(number, data))
        return STATS_HASH.sub(stats, data) if folder and (folder / "stats.json").exists() else data

    def files(self):
        found = {}
        for path in sorted(p for p in self.home.rglob("*") if p.is_file()):
            data = path.read_bytes()
            manifest = path.with_name("manifest.json")
            if path.name == "manifest.sha256" and manifest.exists() \
                    and hashlib.sha256(manifest.read_bytes()).hexdigest().encode() == data:
                data = b"of manifest.json"
            name = self.normal(path.relative_to(self.home).as_posix().encode()).decode()
            found[name] = self.normal(data, path.parent)
        return found


CASES = {}


def add(name, run, *args):
    assert name not in CASES, name
    CASES[name] = lambda vms: run(vms, *args)


def case(name):
    def register(run):
        add(name, run)
        return run
    return register


def example(path):
    return json.loads((ROOT / "examples" / path).read_text(encoding="utf-8"))


def file(path):
    return f"../../examples/{path}"


def request(key):
    return "req-" + hashlib.sha256(key.encode()).hexdigest()[:40]


def commands(*rows):
    def run(vms):
        for row in rows:
            vms(*row)
    return run


# --- Discovery, schemas and arguments ---

MODELS = ["quarter-car-2@0.1.0", *(f"full-car-14@1.{n}.0" for n in range(5))]

add("discover/lists", commands(["version"], ["--version"], ["--json", "version"], ["models", "list"], ["catalog"],
                               ["devices"], ["sensors", "list"], ["schema", "mapping"], ["schema", "request"],
                               ["schema", "request", "--model", "full-car-14"]))
add("discover/schemas", commands(*(["schema", "request", "--model", m] for m in MODELS)))


@case("discover/help")
def every_help(vms, *path):
    """The help and two usage errors of the program, then of each command that it lists."""
    text = vms(*path, "--help").decode()
    vms(*path, "--wrong")
    vms(*path, "a", "b", "c", "d")
    listed = text.partition("\nCommands:\n")[2].partition("\n\n")[0]
    for name in re.findall(r"^  (\S+)", listed, re.MULTILINE):
        every_help(vms, *path, name)


add("discover/short-help", commands(["-h"], ["map", "-h"]))
add("discover/arguments", commands(
    [], ["nonsense"], ["help"], ["run"], ["result"], ["create", "--scenario"], ["export-road", "x", "--revision", "1.5"],
    ["create", "--scenario", "bump-both", "--vehicle", "tank"], ["create", "--scenario", "nowhere"],
    ["plan", file("quarter/replay.json"), "--source", "a.csv"], ["sweep", file("full/bump.json")],
    ["lab-init", file("full/bump.json"), "--scene", "follow", "--traffic", "x.csv"],
    ["map", "import", "x.osm", "--lat", "1"], ["sensors", "edit", "x.json", "radar"]))


# --- One stored run of every example ---

def stored(vms, path):
    vms("validate", path)
    vms("plan", path)
    vms("run", path, "--request-id", "key")
    vms("run", path, "--request-id", "key")
    vms("result", request("key"))
    vms("export", request("key"), "--out", "signals.csv")


for name in FULL:
    add(f"run/{name}", stored, file(f"full/{name}.json"))
add("run/quarter", stored, file("quarter/bump.json"))


@case("run/rk4")
def rk4(vms):
    for name in ("bump", "advanced", "ioniq5"):
        stored(vms, vms.edit(f"{name}.json", f"full/{name}.json",
                             {"/solver/method": "rk4", "/solver/duration_us": 500000}))
        shutil.rmtree(vms.home / "runs")
        (vms.home / "signals.csv").unlink()


@case("run/without-key")
def without_key(vms):
    text = (ROOT / "examples/full/bump.json").read_bytes()
    receipt = json.loads(vms("--runs-dir", "결과 폴더", "run", "-", stdin=b"\xef\xbb\xbf" + text))
    vms("--runs-dir", "결과 폴더", "result", receipt["run_id"])
    vms("run", file("full/bump.json"), "--plan-hash", receipt["plan_hash"])


@case("run/store-errors")
def store_errors(vms):
    bump, other = file("quarter/bump.json"), file("full/bump.json")
    vms("run", bump, "--plan-hash", "0" * 64)
    vms("run", other, "--plan-hash", "0" * 64)
    vms("run", bump, "--request-id", " ")
    vms("result", "run-0-0")
    vms("result", "../escape")
    vms("run", bump, "--request-id", "key")
    vms("run", other, "--request-id", "key")
    vms("export", request("key"), "--out", "a.csv")
    vms("export", request("key"), "--out", "a.csv")
    vms("export", request("key"), "--out", "missing/a.csv")
    run = Path("runs", request("key"))
    vms.flip(run / "signals.csv")
    vms("result", request("key"))
    vms("run", bump, "--request-id", "key")
    vms("export", request("key"), "--out", "b.csv")
    vms.flip(run / "signals.csv")
    vms("result", request("key"))
    vms.flip(run / "plan.json")
    vms("result", request("key"))
    vms.flip(run / "plan.json")
    vms.flip(run / "manifest.json")
    vms("result", request("key"))


@case("run/profile-errors")
def profile_errors(vms):
    vms("run", file("full/advanced.json"), "--request-id", "key")
    vms.flip(Path("runs", request("key"), "profile.vmsroad"))
    vms("result", request("key"))
    vms("compare", request("key"), "--source", file("quarter/synthetic.dat"), "--map", file("quarter/text.map.json"))
    (vms.home / "runs" / request("key") / "profile.vmsroad").unlink()
    vms("result", request("key"))


@case("run/model-range")
def model_range(vms):
    """A run that starts and then leaves the range of the model: exit 5, with a stored failure."""
    vms.edit("wheelspin.json", "full/bump.json",
             {"/vehicle/mu": 0.05, "/controls": {"rear_drive_nm": 3000, "ramp_s": 0.01}})
    vms("run", "wheelspin.json", "--request-id", "key")
    vms("run", "wheelspin.json", "--request-id", "key")
    vms("result", request("key"))
    # Only one row fails. With several, their threads race for which one the message names.
    vms("sweep", "wheelspin.json", "--axis", "/controls/rear_drive_nm=0,3000", "--backend", "cpu")
    vms.edit("tall.json", "quarter/bump.json", {"/road/height_m": 1e305})
    vms("run", "tall.json", "--request-id", "tall")


# --- Requests that are refused ---

def refuse(name, source, rows):
    """One refused request per row of changed values."""
    def run(vms):
        for i, changes in enumerate(rows):
            path = vms.edit(f"{i}.json", source, changes)
            for command in ("validate", "plan", "run") if i == 0 else ("plan",):
                vms(command, path)
    add(f"refuse/{name}", run)


refuse("quarter", "quarter/bump.json", [
    {"/solver/step_us": 0}, {"/solver/duration_us": 1001}, {"/solver/method": "euler"}, {"/case_id": "../bad"},
    {"/vehicle/sprung_mass_kg": -1}, {"/vehicle/spring_n_m": "x"}, {"/road/length_m": 0.0001}, {"/road/kind": "x"},
    {"/road/front_distance_m": -1}, {"/road/speed_kmh": 0}, {"/road/front_distance_m": 1e6}, {"/typo": 1},
    {"/schema_version": "9.9"}, {"/model/version": "9"}, {"/compute": {"backend": "gpu", "precision": "f32"}},
    {"/compute/precision": "f32"}])
refuse("full", "full/bump.json", [
    {"/solver/step_us": 0}, {"/solver/duration_us": 1001}, {"/solver/method": "euler"}, {"/case_id": "Bad"},
    {"/vehicle/mu": -1}, {"/vehicle/mu": "x"}, {"/vehicle/typo": 1}, {"/vehicle/preset": "x"}, {"/speed_kmh": 1e9},
    {"/road/length_m": 0}, {"/road/kind": "x"}, {"/road/typo": 1}, {"/controls": {"brake_nm": -1}}, {"/seed": -1},
    {"/schema_version": "2"}, {"/model/version": "9.0.0"}, {"/model/version": "1.1.0"}, {"/model/id": "x"},
    {"/compute": {"backend": "gpu", "precision": "f32"}}, {"/compute/backend": "gpu"}])
refuse("advanced", "full/advanced.json", [
    {"/vehicle/tire/0/stiffness_y": 500}, {"/vehicle/tire/1/peak_x": 0}, {"/vehicle/tire/0/typo": 1},
    {"/vehicle/tire/0/carcass_x_n_per_m": 1}, {"/vehicle/suspension/1/spring_n_per_m": -5},
    {"/vehicle/suspension/0/bump_gap_m": 9}, {"/vehicle/suspension/0/spring_n_per_m": "x"},
    {"/vehicle/longitudinal_stiffness_per_load": 1e9}, {"/road/spacing_m": 0}, {"/road/spacing": 1},
    {"/road/components/0/rise_m": -1}, {"/road/components/1/typo": 1}, {"/road/components/1/kind": "x"},
    {"/model/version": "1.0.0"}])
refuse("driving", "full/driving.json", [
    {"/controls/program/grip": ["x", 1]}, {"/controls/program/pedal": 9}, {"/controls/program/typo": 1},
    {"/controls/program/steer_wave/cycles": -1}, {"/vehicle/design/kind": "x"}, {"/vehicle/design/linkage/0": "x"},
    {"/vehicle/design/linkage/0": "torsion_beam"}, {"/vehicle/tire/0": {}}, {"/vehicle/preset": "sedan-demo@1.0.0"}])
refuse("aero", "full/aero.json", [
    {"/vehicle/aero": [0.3, 2.2, 1.2]}, {"/vehicle/aero/cd": 9}, {"/vehicle/aero/typo": 1},
    {"/model/version": "1.2.0"}])


@case("refuse/syntax")
def syntax(vms):
    for model in ("quarter", "full"):
        text = (ROOT / "examples" / model / "bump.json").read_text(encoding="utf-8")
        ending = text.rstrip()
        for i, broken in enumerate([ending[:-1] + ",}", ending + "{}", "{", "", "[]", "null",
                                    text.replace("{", '{"case_id":"shadow",', 1), ending[:-1] + " " * 1100000 + "}",
                                    ending[:-1] + " " * 1100000 + ",}"]):
            vms("plan", "-", stdin=broken.encode())
            vms("plan", vms.write(f"{model}-{i}.json", broken))
            vms("sweep", f"{model}-{i}.json", "--axis", "/speed_kmh=20,30", "--dry-run", "--backend", "cpu")
    vms("plan", "missing.json")
    vms("plan", ".")
    vms("plan", vms.write("large.json", b" " * (8 * 1024 * 1024 + 1)))


@case("refuse/model")
def wrong_model(vms):
    vms("export-road", file("full/bump.json"), "--out", "a.xodr")
    vms("tire", "compare", file("full/bump.json"), "--source", file("full/tire-test.csv"), "--axle", "front")
    vms("road", "generate", file("full/bump.json"), "--out", "a.csv")
    vms("road", "generate", file("quarter/bump.json"), "--out", "a.csv")
    vms("plan", file("full/bump.json"), "--source", file("quarter/synthetic.dat"), "--map",
        file("quarter/text.map.json"))
    vms("plan", file("quarter/bump.json"), "--source", file("quarter/synthetic.dat"), "--map",
        file("quarter/text.map.json"))
    vms("plan", file("quarter/replay.json"))
    vms("plan", file("quarter/replay.json"), "--source", file("quarter/synthetic.dat"), "--map",
        file("quarter/text.map.json"))


# --- Tables, roads and tires ---

@case("exchange/replay")
def replay(vms):
    bump, si = file("quarter/bump.json"), file("quarter/si.map.json")
    vms("run", bump, "--request-id", "bump")
    vms("export", request("bump"), "--out", "bump.csv")
    vms("inspect", "bump.csv", "--map", si)
    vms("run", file("quarter/replay.json"), "--source", "bump.csv", "--map", si, "--request-id", "replay")
    vms("result", request("replay"))
    vms("compare", request("replay"), "--source", "bump.csv", "--map", si)
    vms("compare", request("bump"), "--source", "bump.csv", "--map", si)
    vms("compare", request("bump"), "--source", file("quarter/synthetic.dat"), "--map", file("quarter/text.map.json"))


@case("exchange/text")
def text_table(vms):
    source, mapping = file("quarter/synthetic.dat"), file("quarter/text.map.json")
    vms("columns", source, "--delimiter", "whitespace", "--skip-rows", 1)
    vms("columns", source, "--delimiter", "tab", "--units-row")
    vms("columns", file("full/tracks.csv"))
    vms("inspect", source, "--map", mapping)
    vms("import", source, "--map", mapping, "--out", "si.csv")
    vms("import", source, "--map", mapping, "--out", "si.csv")
    vms("import", source, "--map", file("quarter/si.map.json"), "--out", "other.csv")
    for mode in ("linear", "hold", "cubic"):
        short = vms.edit(f"{mode}.json", "quarter/replay.json",
                         {"/solver/duration_us": 4000, "/road/interpolation": mode})
        vms("plan", short, "--source", source, "--map", mapping)
        vms("run", short, "--source", source, "--map", mapping, "--request-id", mode)
        vms("compare", request(mode), "--source", source, "--map", mapping)
        vms("sweep", short, "--axis", "/vehicle/damper_n_s_m=1000,1500", "--backend", "cpu")
    vms("export-road", "linear.json", "--source", source, "--map", mapping, "--out", "x.xodr")


@case("exchange/road")
def road(vms):
    for revision in ("1.4", "1.6"):
        vms("export-road", file("quarter/bump.json"), "--revision", revision, "--out", f"{revision}.xodr")
    vms("export-road", file("quarter/bump.json"), "--out", "1.6.xodr")
    advanced = file("full/advanced.json")
    vms("road", "generate", advanced, "--out", "advanced.csv")
    vms("road", "export", file("full/rough.json"), "--out", "rough.csv")
    vms("road", "import", advanced, "--source", "rough.csv", "--out", "rough.json")
    vms("road", "import", advanced, "--source", file("full/tracks.csv"), "--out", "tracks.json")
    vms("road", "import", file("full/bump.json"), "--source", file("full/tracks.csv"), "--out", "bump.json")
    vms("road", "import", advanced, "--source", file("full/tire-test.csv"), "--out", "none.json")
    vms("road", "generate", "tracks.json", "--out", "tracks.csv")
    vms("run", "tracks.json", "--request-id", "tracks")
    vms("sweep", "tracks.json", "--axis", "/speed_kmh=36,54", "--backend", "cpu")


@case("exchange/tire")
def tire(vms):
    for axle in ("front", "rear"):
        source = ["tire", "compare", file("full/advanced.json"), "--source", file("full/tire-test.csv"), "--axle", axle]
        vms(*source)
        vms(*source, "--out", f"{axle}.csv")
        vms(*source, "--out", f"{axle}.csv")
    vms("tire", "compare", file("full/advanced.json"), "--source", file("full/tracks.csv"), "--axle", "rear")


# --- Sweeps on the CPU ---

def sweep(vms, source, *axes, backend="cpu"):
    base = ["sweep", file(source), *(x for a in axes for x in ("--axis", a)), "--backend", backend]
    planned = json.loads(vms(*base, "--dry-run", "--out", "plan.json"))
    vms(*base, "--out", "grid.json")
    vms(*base, "--top", 1, "--out", "top.json", "--grid-hash", planned.get("grid_hash", ""))
    vms(*base, "--grid-hash", "0" * 64)
    vms(*base, "--max-cases", 1)
    vms(*base, "--out", "grid.json")


for name, source, axes in [
        ("speed", "full/bump.json", ["/speed_kmh=29,30,31"]),
        ("damper", "full/bump.json", ["/vehicle/damper_n_s_per_m=1750,1800", "/speed_kmh=20:40:3"]),
        ("advanced", "full/advanced.json", ["/speed_kmh=36,54"]),
        ("spring", "full/advanced.json", ["/vehicle/suspension/0/spring_n_per_m=26000,36000",
                                          "/vehicle/tire/1/stiffness_y=12,18"]),
        ("scale", "full/driving.json", ["/vehicle/damping_scale=0.85,1,1.15"]),
        ("ioniq5", "full/ioniq5.json", ["/speed_kmh=60,80,90"]),
        ("contact", "full/contact.json", ["/speed_kmh=20,30"]),
        ("quarter", "quarter/bump.json", ["/road/speed_kmh=20,30", "/vehicle/damper_n_s_m=1000,1500"])]:
    add(f"sweep/{name}", sweep, source, *axes)


@case("sweep/errors")
def sweep_errors(vms):
    bump = file("full/bump.json")
    for axis in ("/speed_kmh", "/speed_kmh=1:2", "/speed_kmh=1:2:1", "/speed_kmh=a,b", "/solver/step_us=1,2",
                 "/vehicle/none=1,2", "/vehicle/mu=-1,0.5", "/speed_kmh=1:9:70000"):
        vms("sweep", bump, "--axis", axis, "--backend", "cpu")
    vms("sweep", bump, "--axis", "/speed_kmh=1,2", "--axis", "/speed_kmh=1,2", "--backend", "cpu")
    vms("sweep", bump, "--axis", "/speed_kmh=20,30", "--top", 0, "--backend", "cpu")
    vms("sweep", bump, "--axis", "/speed_kmh=20,30", "--out", "missing/a.json", "--backend", "cpu")
    advanced = file("full/advanced.json")
    for axis in ("/road/spacing_m=0.05,0.1", "/vehicle/spring_n_per_m=26000,36000", "/vehicle/slip_speed_mps=1,2",
                 "/vehicle/damping_scale=-1,1"):
        vms("sweep", advanced, "--axis", axis, "--backend", "cpu")
    vms("sweep", file("quarter/replay.json"), "--axis", "/vehicle/damper_n_s_m=1000,1500", "--backend", "cpu")
    vms("sweep", vms.edit("rk4.json", "full/bump.json", {"/solver/method": "rk4"}), "--axis", "/speed_kmh=20,30")
    vms("sweep", bump, "--axis", "/speed_kmh=20,30", "--backend", "cpu", "--progress")


# --- Vehicles and scenarios ---

BUMP = ["create", "--scenario", "bump-both"]


def create(vms, scenario, vehicles):
    for vehicle in vehicles:
        vms("create", "--scenario", scenario, "--vehicle", vehicle, "--out", f"{vehicle}.json")
        vms("run", f"{vehicle}.json", "--request-id", vehicle)


@case("create/options")
def options(vms):
    rows = [[], ["--out", "-"], ["--vehicle", "ioniq5"], ["--vehicle", "ioniq5", "--aero", "off"],
            ["--vehicle", "ioniq5", "--drive", "all"], ["--vehicle", "ioniq5", "--power", "diesel"],
            ["--aero", "on"], ["--aero", "on", "--cd", 0.3], ["--aero", "on", "--front-area-m2", 2.5],
            ["--aero", "on", "--density-kg-m3", 1.1], ["--aero", "on", "--cd", 5], ["--cd", 0.3],
            ["--density-kg-m3", 1.1], ["--method", "rk4"], ["--step-us", 500], ["--step-us", 7], ["--seed", 7],
            ["--speed-kmh", 63.5], ["--speed-kmh", -1], ["--duration-s", 1.25], ["--duration-s", 0],
            ["--duration-s", 0.0000015]]
    rows += [[flag, value] for flag, values in {
        "--ride": ["soft", "balanced", "firm"], "--power": ["gasoline", "diesel", "electric", "hybrid"],
        "--drive": ["front", "rear", "all"]}.items() for value in values]
    links = ["mac_pherson", "double_wishbone", "multi_link", "torsion_beam", "leaf_axle"]
    rows += [[f"--{axle}-suspension", link] for axle in ("front", "rear") for link in links]
    for row in rows:
        vms(*BUMP, *row)
    vms(*BUMP, "--out", "case.json")
    vms(*BUMP, "--out", "case.json")


# --- Lab sessions, maps and sensors ---

def lab(vms, path):
    vms("lab", path, "--check")
    folder = json.loads(vms("lab", path, "--runs-dir", "out")).get("run_dir")
    if folder:
        vms("lab", folder, "--check")
    return folder


for name in ("follow", "junction"):
    add(f"lab/{name}", lab, file(f"lab/{name}.json"))
for path in sorted((ROOT / "examples/lab/acc-study").glob("*.json")):
    add(f"lab/{path.stem}", lab, file(f"lab/acc-study/{path.name}"))


@case("lab/errors")
def lab_errors(vms):
    vms("lab", file("full/bump.json"))
    vms("lab", "missing.json")
    vms("lab", "-", stdin=b"{")
    vms(*BUMP, "--duration-s", 0.1, "--out", "case.json")
    vms("lab-init", "case.json", "--scene", "follow", "--out", "s.json")
    folder = Path(json.loads(vms("lab", "s.json"))["run_dir"])
    vms("lab", folder)
    for name in ("session.json", "signals.csv", "frames.jsonl", "stats.json", "manifest.json"):
        vms.flip(folder / name)
        vms("lab", folder, "--check")
        vms.flip(folder / name)
    (vms.home / folder / "frames.jsonl").unlink()
    vms("lab", folder, "--check")
    vms.edit("spin.json", "full/bump.json", {"/vehicle/mu": 0.05,
                                             "/controls": {"rear_drive_nm": 3000, "ramp_s": 0.01}})
    vms("lab-init", "spin.json", "--sensors", 1, "--out", "spin.lab.json")
    vms("lab", "spin.lab.json")


TRAFFIC = "time_s,actor_id,kind,x_m,y_m,z_m,yaw_rad,world_vx_mps,world_vy_mps,length_m,width_m,height_m\n"


def recording(vms, name, start):
    """Two recorded cars. The second appears after `start` ticks of 100 ms."""
    rows = [f"{t / 10},{car},sedan,{x + t},{y},0,0,10,0,4.7,1.8,1.5\n"
            for t in range(16) for car, x, y, first in (("lead", 12, 0, 0), ("next", 25, 3.5, start)) if t >= first]
    data = (TRAFFIC + "".join(rows)).encode()
    vms.write(f"{name}.csv", data)
    vms.write(f"{name}.json", {
        "schema_version": "1.0", "kind": "traffic", "format": "vms-traffic@1", "csv": f"{name}.csv",
        "csv_sha256": hashlib.sha256(data).hexdigest(), "rows": len(rows), "step_us": 100000, "samples": 16,
        "actors": 2, "frame": "world_x_forward_y_left_z_up", "reference": "box_bottom_center",
        "origin": {"x_m": 0, "y_m": 0, "z_m": 0, "yaw_rad": 0},
        "source": {"tool": "compare_cli", "tool_version": "1", "data_origin": "synthetic"}})
    return f"{name}.csv"


def session(vms, *options, speed=50, duration=2):
    vms(*BUMP, "--speed-kmh", speed, "--duration-s", duration, "--out", "case.json")
    made = vms("lab-init", "case.json", *options, "--out", "s.json")
    vms("lab-init", "case.json", *options)
    if json.loads(made).get("status") == "created":
        lab(vms, "s.json")


for name, row in {
        "plain": [], "follow": ["--scene", "follow"], "brake": ["--scene", "brake", "--acc", "--sensors", 12],
        "cut-in": ["--scene", "cut-in", "--acc", "--vehicle-label", "시험차 A"],
        "ecu": ["--scene", "brake", "--acc", "--ecu-period-us", 10000, "--delay-us", 2000, "--deadline-us", 5000],
        "late-ecu": ["--scene", "brake", "--acc", "--delay-us", 9000, "--deadline-us", 5000],
        "layout": ["--scene", "follow", "--layout", "hyundai-ioniq-5-drive"],
        "no-sensor": ["--acc", "--sensors", 0], "too-many": ["--sensors", 13], "label": ["--vehicle-label", "a/b"],
        "bad-ecu": ["--ecu-period-us", 1500], "bad-layout": ["--layout", "none"]}.items():
    add(f"session/{name}", session, *row)


@case("session/stopped")
def stopped(vms):
    """The car ahead brakes to rest."""
    session(vms, "--scene", "brake", "--sensors", 2, speed=78, duration=9)


@case("session/traffic")
def traffic(vms):
    for start in (0, 2, 3):
        recording(vms, f"cars{start}", start)
        vms(*BUMP, "--duration-s", 1.6, "--out", f"case{start}.json")
        vms("lab-init", f"case{start}.json", "--traffic", f"cars{start}.csv", "--sensors", 3, "--acc",
            "--out", f"s{start}.json")
        lab(vms, f"s{start}.json")
    vms.flip("cars0.csv")
    vms("lab-init", "case0.json", "--traffic", "cars0.csv")
    vms("lab-init", "case0.json", "--traffic", "none.csv")


@case("session/driver")
def driver(vms):
    vms.write("driver.csv", "time_s,steering,throttle,brake\n0,0,0,0\n0.5,0.1,0,0.5\n2,0,0.2,0\n")
    session(vms, "--driver", "driver.csv", "--scene", "follow")
    vms.write("late.csv", "time_s,steering,throttle,brake\n1,0,0,0\n0.5,0,0,0.5\n")
    vms("lab-init", "case.json", "--driver", "late.csv")


@case("session/route")
def route(vms):
    vms("map", "sample", "--out", "map.json")
    vms(*BUMP, "--speed-kmh", 50, "--duration-s", 2, "--out", "case.json")
    for i, row in enumerate([["--route", "main"], ["--route", "main", "--reverse"], ["--route", "none"], []]):
        vms("lab-init", "case.json", "--map", "map.json", *row, "--layout", "tesla-model-3-current",
            "--out", f"{i}.json")
        if (vms.home / f"{i}.json").exists():
            lab(vms, f"{i}.json")


@case("session/first-error")
def first_error(vms):
    """Every setting that can be wrong at the same time. Each turn corrects the one that is reported."""
    vms("map", "sample", "--out", "map.json")
    vms(*BUMP, "--speed-kmh", 50, "--duration-s", 2, "--out", "case.json")
    vms("lab-init", "case.json", "--scene", "follow", "--acc", "--map", "map.json", "--route", "main",
        "--ecu-period-us", 20000, "--out", "s.json")
    body = json.loads((vms.home / "s.json").read_bytes())
    inside = body["lab"]
    world, ecu = inside["world"], inside["ecu"]
    row = {"time_s": 0, "steering": 0, "throttle": 0, "brake": 0}
    driver = inside["driver"] = {"max_brake_nm": 1500, "rear_brake_ratio": 1}
    drop, corrections = object(), []

    def wrong(at, key, value, correct=None):
        corrections.append((at, key, at[key] if correct is None else correct))
        at[key] = value

    wrong(body["case"]["solver"], "duration_us", 0)
    wrong(world["sensors"][0], "range_m", 0)
    wrong(world["traffic"][0], "id", "")
    wrong(world["acc"], "time_gap_s", 0)
    wrong(ecu, "period_us", 1500)
    wrong(ecu, "delay_us", 1)
    wrong(ecu, "deadline_us", 0)
    wrong(world, "acc", world["acc"], drop)  # not together with a driver
    wrong(driver, "samples", [row], [row, dict(row, time_s=2)])
    wrong(driver, "max_brake_nm", 0)
    wrong(driver, "rear_brake_ratio", 2)
    wrong(inside["map"]["roads"][0], "width_m", 0)
    wrong(inside, "driver", driver, drop)  # not together with a route
    wrong(inside["follow_route"], "road_id", "none")
    wrong(body, "vehicle_label", "a/b", "ab")
    for i, (at, key, value) in enumerate(corrections):
        vms("lab", vms.write(f"{i}.json", body), "--check")
        if value is drop:
            del at[key]
        else:
            at[key] = value
    vms("lab", vms.write("last.json", body), "--check")


OSM = """<osm><node id="1" lat="0" lon="0"/><node id="2" lat="0.001" lon="0.0002"/><node id="3" lat="0.002" lon="0"/>
<way id="30"><nd ref="1"/><nd ref="2"/><nd ref="3"/><tag k="highway" v="primary"/><tag k="name" v="길 &amp; 도로"/></way>
<way id="31"><nd ref="1"/><nd ref="9"/><tag k="highway" v="service"/></way>EXTRA</osm>"""


def overpass(name):
    return json.dumps({"elements": [
        {"type": "way", "id": 1, "nodes": [5, 6], "tags": {"highway": "secondary"}},
        {"type": "way", "id": 2, "geometry": [{"lat": 0, "lon": 0}, {"lat": 0, "lon": 0.001}],
         "tags": {"highway": "service", "name": name, "oneway": "-1", "width": "4 m"}}]}).encode()


@case("map/edit")
def map_edit(vms):
    vms("map", "sample")
    vms("map", "sample", "--out", "map.json")
    vms("map", "sample", "--out", "map.json")
    vms("map", "inspect", "map.json")
    vms("map", "inspect", file("lab/junction.map.json"))
    for i, row in enumerate([["--road", "main"], ["--road", "main", "--reverse"], ["--road", "cross", "--point", 2],
                             ["--road", "main", "--point", 0], ["--road", "none"]]):
        vms("map", "align", "map.json", *row, "--out", f"aligned{i}.json")
    for kind in ("box", "cone", "barrier", "car", "pedestrian"):
        vms("map", "add-obstacle", "map.json", "--id", kind, "--kind", kind, "--x", 5, "--y", -1.5, "--yaw-deg", -45)
    place = ["map", "add-obstacle", "map.json", "--id", "car", "--kind", "car", "--x", 5, "--y", 1]
    vms(*place, "--length-m", 4.9, "--width-m", 1.9, "--height-m", 1.6, "--out", "car.json")
    vms(*place, "--length-m", 0)
    vms("map", "add-obstacle", "car.json", "--id", "car", "--kind", "box", "--x", 1, "--y", 2)
    vms("map", "remove-obstacle", "car.json", "--id", "car")
    vms("map", "remove-obstacle", "map.json", "--id", "car")
    vms("map", "to-geo", "map.json", "--x", 1, "--y", 2)
    vms("map", "inspect", "-")
    vms("map", "inspect", "-", stdin=b'{"roads":[],"obstacles":[],"typo":true}')


@case("map/import")
def map_import(vms):
    vms.write("area.osm", OSM.replace("EXTRA", ""))
    vms("map", "import", "area.osm")
    vms("map", "import", "area.osm", "--lat", 0, "--lon", 0, "--heading-deg", 90, "--out", "road.json")
    vms("map", "inspect", "road.json")
    vms("map", "to-local", "road.json", "--lat", 0.001, "--lon", 0)
    vms("map", "to-local", "road.json", "--lat", 80, "--lon", 0)
    vms("map", "to-geo", "road.json", "--x", 10, "--y", -3)
    vms("map", "import", "-", stdin=overpass("골목"))
    for extra in ('<node id="4" visible="false"/>', '<node id="4" lat="x" lon="0"/>', '<node id="1" lat="0" lon="0"/>',
                  '<way id="32"><nd ref="1"/><nd ref="3"/><tag k="highway" v="road"/><tag k="name" v="A&#10;B"/></way>',
                  "<remark>timeout</remark>"):
        vms("map", "import", "-", stdin=OSM.replace("EXTRA", extra).encode())
    vms("map", "import", "-", stdin=overpass("A\tB"))
    vms("map", "import", "-", stdin=b"plain text")


@case("sensors/edit")
def sensors(vms):
    vms(*BUMP, "--speed-kmh", 50, "--duration-s", 2, "--out", "case.json")
    vms("lab-init", "case.json", "--scene", "brake", "--acc", "--out", "s.json")
    vms("sensors", "inspect", "s.json")
    listed = json.loads(vms("sensors", "list"))
    kinds = listed["kinds"]
    for i, layout in enumerate(listed["layouts"]):
        vms("sensors", "apply", "s.json", layout["id"], "--out", f"layout{i}.json")
        vms("sensors", "inspect", f"layout{i}.json")
    vms("sensors", "add", "s.json", "lidar", "roof", "--out", "roof.json")
    vms("sensors", "place", "s.json", "front-radar", "rear")
    for i, spot in enumerate(listed["spots"]):
        vms("sensors", "add", "s.json", kinds[i % len(kinds)], spot["id"], "--out", f"spot{i}.json")
        vms("sensors", "place", "roof.json", "roof-lidar", spot["id"])
    change = ["sensors", "edit", "roof.json", "roof-lidar"]
    vms(*change, "--x", -0.35, "--y", -0.9, "--z", 1.25, "--yaw", -75.5, "--pitch", -2, "--hfov", 88, "--vfov", 44,
        "--range", 66, "--period-us", 30000, "--delay-us", 0, "--out", "changed.json")
    for kind in kinds:
        vms(*change, "--kind", kind)
    for row in (["--range", 0], ["--x", "NaN"], ["--period-us", 1500]):
        vms(*change, *row)
    vms("sensors", "remove", "roof.json", "roof-lidar", "--out", "removed.json")
    vms("sensors", "remove", "s.json", "front-radar")
    vms("sensors", "remove", "s.json", "none")
    vms("sensors", "inspect", "case.json")
    vms("sensors", "apply", "s.json", "general", "--out", "s.json")
    vms("lab", "changed.json")


# --- Comparison ---

def pointers(old, new, at=""):
    """The differing values of two JSON documents."""
    if isinstance(old, dict) and isinstance(new, dict):
        for key in sorted(old.keys() | new.keys()):
            yield from pointers(old.get(key, "(absent)"), new.get(key, "(absent)"), f"{at}/{key}")
    elif isinstance(old, list) and isinstance(new, list) and len(old) == len(new):
        for i, pair in enumerate(zip(old, new)):
            yield from pointers(*pair, f"{at}/{i}")
    elif old != new or type(old) is not type(new):
        yield f"{at or '/'}: {json.dumps(old, ensure_ascii=False)[:300]} -> {json.dumps(new, ensure_ascii=False)[:300]}"


def explain(old, new):
    try:
        rows = list(pointers(json.loads(old), json.loads(new)))
        if rows:
            return rows if len(rows) <= SHOWN else [*rows[:SHOWN], f"... {len(rows) - SHOWN} more values"]
        return ["same JSON values, different bytes"]
    except ValueError:
        pass
    pairs = enumerate(zip(old.split(b"\n"), new.split(b"\n")), 1)
    rows = [f"line {i}: {a[:300].decode(errors='replace')} -> {b[:300].decode(errors='replace')}"
            for i, (a, b) in pairs if a != b]
    count = f"{old.count(10)} -> {new.count(10)} lines, {len(rows)} differ"
    return [count, *rows[:3]]


def perform(run, exe, root, name):
    vms = Case(exe, root, name)
    try:
        run(vms)
    except Exception as e:  # A case that breaks off on one side only is a difference.
        vms.log.append(("(case stopped)", type(e).__name__, b"", str(e).encode()))
    return vms


def compare(name, run, sides, keep):
    start = time.time()
    old, new = (perform(run, exe, root, name) for exe, root in sides)
    found = []
    if len(old.log) != len(new.log):
        found.append(f"{len(old.log)} -> {len(new.log)} commands")
    for a, b in zip(old.log, new.log):
        rows = [] if a[1] == b[1] else [f"exit {a[1]} -> {b[1]}"]
        for stream, x, y in (("stdout", a[2], b[2]), ("stderr", a[3], b[3])):
            x, y = old.normal(x), new.normal(y)
            if x != y:
                rows += [f"{stream} {row}" for row in explain(x, y)]
        if rows:
            found += [f"$ vms {a[0]}", *(f"  {row}" for row in rows)]
    before, after = old.files(), new.files()
    for path in sorted(before.keys() | after.keys()):
        if path not in after or path not in before:
            found.append(f"file {path}: only {'old' if path in before else 'new'}")
        elif before[path] != after[path]:
            found += [f"file {path}", *(f"  {row}" for row in explain(before[path], after[path]))]
    if not (keep and found):
        for vms in (old, new):
            shutil.rmtree(vms.home, ignore_errors=True)
    stopped = [row for row in old.log if row[0] == "(case stopped)"]
    codes = Counter(row[1] for row in old.log if row not in stopped)
    return found, codes, len(before), stopped, time.time() - start


def main():
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("old", type=Path)
    parser.add_argument("new", type=Path)
    parser.add_argument("--full", action="store_true")
    parser.add_argument("--gpu", action="store_true")
    parser.add_argument("--only", default="", metavar="TEXT", help="cases whose name contains TEXT")
    parser.add_argument("--jobs", type=int, default=5, help="cases at once")
    parser.add_argument("--times", action="store_true", help="print how long each case took")
    parser.add_argument("--keep", action="store_true", help="keep the folders of cases that differ")
    args = parser.parse_args()
    if args.old.name != args.new.name:
        parser.error("both files need the same name, because usage messages print it")

    catalog = json.loads(subprocess.run([args.old.resolve(), "catalog"], capture_output=True, check=True).stdout)
    vehicles = [v["id"] for v in catalog["vehicles"] + catalog["references"]]
    for i, scenario in enumerate(catalog["scenarios"]):
        chosen = vehicles if args.full else [vehicles[i % len(vehicles)]]
        add(f"create/{scenario['id']}", create, scenario["id"], chosen)
    if args.gpu:
        add("gpu/full", lambda vms: sweep(vms, "full/bump.json", "/speed_kmh=29,30,31", backend="gpu"))
        add("gpu/driving", lambda vms: sweep(vms, "full/driving.json", "/vehicle/damping_scale=0.85,1", backend="gpu"))
        add("gpu/profile", lambda vms: sweep(vms, "full/advanced.json", "/speed_kmh=36,54", backend="gpu"))
        add("gpu/quarter", lambda vms: sweep(vms, "quarter/bump.json", "/road/speed_kmh=20,30", backend="gpu"))

    chosen = {name: run for name, run in CASES.items() if args.only in name}
    start, exits, files, bad = time.time(), Counter(), 0, 0
    top = Path(tempfile.mkdtemp(prefix="vms-compare-"))
    sides = []
    for side, exe in (("old", args.old), ("new", args.new)):
        shutil.copytree(ROOT / "examples", top / side / "examples")
        (top / side / "cases").mkdir()
        sides.append((str(exe.resolve()), top / side / "cases"))
    try:
        with ThreadPoolExecutor(args.jobs) as pool:
            jobs = [(name, pool.submit(compare, name, run, sides, args.keep)) for name, run in chosen.items()]
            for name, job in jobs:
                found, codes, count, stopped, seconds = job.result()
                if args.times:
                    print(f"{seconds:6.1f} s {name}, {sum(codes.values())} commands", flush=True)
                exits += codes
                files += count
                if stopped:
                    print(f"STOPPED {name}: {stopped[0][1]} {stopped[0][3].decode()}")
                if found or stopped:
                    bad += 1
                    print(f"DIFFERENT {name}", *found, sep="\n  ", flush=True)
    finally:
        if args.keep and bad:
            print(f"kept {top}")
        else:
            shutil.rmtree(top, ignore_errors=True)
    codes = ", ".join(f"{n} with exit {code}" for code, n in sorted(exits.items()))
    print(f"{len(chosen)} cases, {sum(exits.values())} commands per side ({codes}), {files} files, "
          f"{time.time() - start:.0f} s: {bad} cases differ")
    return 1 if bad or not chosen else 0


if __name__ == "__main__":
    sys.exit(main())
