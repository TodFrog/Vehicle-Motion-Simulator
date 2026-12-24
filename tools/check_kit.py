"""Verify a locally built VMS Windows kit and exercise its extracted binaries offline."""
import argparse
import csv
from hashlib import file_digest
from io import BytesIO
import json
import math
from pathlib import Path, PureWindowsPath
import posixpath
import re
import stat
import struct
import subprocess
import sys
from tempfile import TemporaryDirectory
from urllib.parse import unquote, urlsplit
import xml.etree.ElementTree as ET
from zipfile import BadZipFile, ZipFile

from common import VERSION, digest, require
from package_windows import (ADVANCED_BENCHMARK, AERO_BENCHMARK, CLASSES, COMPONENTS_MEMBER, DOCS, EXAMPLES, FMU_NAME,
                             DRIVING_BENCHMARK, REFERENCE_BENCHMARK, check_driving_benchmark,
                             MEX_MEMBER, MODEL_MEMBER, PYTHON_FILES, SIMULINK_BENCHMARK,
                             check_aero_benchmark, check_benchmark, check_example_receipts, check_pe,
                             check_simulink_benchmark)


SUMS = "SHA256SUMS.txt"
NOTICE_INDEX = "notices/dependencies.txt"
DRIVING_EXAMPLE = "examples/full/driving.json"
DRIVING_MODEL = "full-car-14@1.2.0"
AERO_MODEL = "full-car-14@1.3.0"
LAB_EXAMPLE = "examples/lab/follow.json"
RUST_FILES = {"notices/rust/COPYRIGHT-library.html", *(f"notices/rust/licenses/{name}.txt"
              for name in ("MIT", "Apache-2.0", "Unicode-3.0"))}
PAYLOAD = {"vms.exe", "VMS-Desktop.exe", COMPONENTS_MEMBER, "START_HERE.md", MEX_MEMBER, *DOCS, *PYTHON_FILES,
           *(f"examples/{family}/{name}" for family, names in EXAMPLES.items() for name in names),
           *(f"exchange/{name}" for name in (FMU_NAME, "quarter-1.4.xodr", "quarter-1.6.xodr")),
           "sample/quarter-bump.csv", "sample/summary.json", "sample/full-bump.csv",
           "sample/full-summary.json", SUMS, NOTICE_INDEX, *RUST_FILES}


def members(archive):
    entries = archive.infolist()
    require(len(entries) <= 3000 and sum(p.file_size for p in entries) <= 512 * 1024**2,
            "Archive exceeds kit size or file count bounds")
    seen = set()
    directories = set()
    for entry in entries:
        name = entry.orig_filename
        parts = name.split("/")
        require(name == entry.filename and all(
            re.fullmatch(r"[A-Za-z0-9_+.@ -]+", part) and part.rstrip(" .") == part
            and not PureWindowsPath(part).is_reserved() for part in parts), f"Unsafe archive path: {name!r}")
        require(not entry.is_dir() and stat.S_IFMT(entry.external_attr >> 16) in (0, stat.S_IFREG)
                and not entry.external_attr & 0x400, f"Expected ordinary file: {name}")
        folded = name.casefold()
        require(folded not in seen, f"Duplicate Windows path: {name}")
        seen.add(folded)
        directories.update("/".join(parts[:i]).casefold() for i in range(1, len(parts)))
    require(not seen & directories, "Archive uses a path as both a file and a directory")
    return {entry.filename for entry in entries}


def notice_files(archive):
    lines = archive.read(NOTICE_INDEX).decode("utf-8").splitlines()
    require(lines and lines[0] == "Package | Upstream license | Cargo source | Upstream repository | Archived notice paths",
            "Unexpected notice index schema")
    notices = set()
    packages = set()
    for line in lines[1:]:
        package, license_id, _, _, paths = line.split(" | ", 4)
        crate, version = package.split()
        require(package not in packages and license_id and version.startswith("v"), f"Invalid notice record: {package}")
        packages.add(package)
        for path in paths.split(", "):
            basename = path.rsplit("/", 1)[-1]
            regular = basename.lower().startswith(("license", "notice", "copying", "copyright"))
            receipt = path.endswith("/upstream/SOURCE.txt")
            font = crate == "epaint_default_fonts" and "/fonts/" in path and basename.endswith(".txt")
            require(path.startswith(f"notices/{crate}-{version}/") and (regular or receipt or font)
                    and path not in notices, f"Unrelated or duplicate notice file: {path}")
            notices.add(path)
    require(notices, "No dependency notices")
    return notices, len(packages)


def check_simulink(archive):
    name = MODEL_MEMBER
    with ZipFile(BytesIO(archive.read(name))) as model:
        system = "simulink/systems/system_root.xml"
        expected = {"[Content_Types].xml", "_rels/.rels", "simulink/blockdiagram.xml",
                    system}
        entries = model.infolist()
        names = set(model.namelist())
        require(expected <= names and len(entries) == len(names)
                and sum(entry.file_size for entry in entries) <= 64 * 1024**2,
                f"Invalid model parts: {name}")
        parts = {part: ET.fromstring(model.read(part)) for part in expected}
        blocks = parts[system].findall("Block")
        ports = {
            "Inport": {"Road_m", "Steer_rad", "Drive_Nm", "Brake_Nm", "Actuator_N"},
            "Outport": {"State", "Observations", "Applied_N"},
        }
        for kind, names in ports.items():
            require({b.get("Name") for b in blocks if b.get("BlockType") == kind} == names,
                    f"Unexpected {kind} names: {name}")
        functions = [b.findtext("P[@Name='FunctionName']") for b in blocks if b.get("BlockType") == "S-Function"]
        require(functions == ["vms_vehicle_sfun"], f"Expected the packaged S-function: {name}")


def local_links(source, text):
    """Every inline link of a Markdown file that is not a web address, with the path it leads to."""
    for href in re.findall(r"\]\(([^)\n]+)\)", text):
        url = urlsplit(href)
        if url.scheme not in ("https", "http", "mailto") and url.path:
            yield href, posixpath.normpath(posixpath.join(posixpath.dirname(source), unquote(url.path)))


def check_manual_links(archive, names):
    """Check inline local Markdown links in the included manuals without network access."""
    count = 0
    for source in (*DOCS, "START_HERE.md"):
        if not source.endswith(".md"):
            continue
        for href, dest in local_links(source, archive.read(source).decode("utf-8-sig")):
            require(dest in names or any(f.startswith(dest + "/") for f in names),
                    f"Broken manual link in {source}: {href}")
            count += 1
    return count


def unpack(path, root):
    with path.open("rb") as stream:
        kit_hash = file_digest(stream, "sha256").hexdigest()
        stream.seek(0)
        with ZipFile(stream) as archive:
            names = members(archive)
            require(PAYLOAD <= names, f"Missing files: {sorted(PAYLOAD - names)}")
            notices, package_count = notice_files(archive)
            extras = names - PAYLOAD - notices
            require(not extras and notices <= names, f"Unrelated or missing notice files: {sorted(extras | (notices - names))}")
            checksums = {}
            for line in archive.read(SUMS).decode("ascii").splitlines():
                checksum, name = line.split("  ", 1)
                require(re.fullmatch(r"[0-9a-f]{64}", checksum) and name not in checksums,
                        f"Malformed or repeated digest: {line!r}")
                checksums[name] = checksum
            require(set(checksums) == names - {SUMS}, "Checksum inventory differs from ZIP members")
            for name, checksum in checksums.items():
                with archive.open(name) as data:
                    actual = file_digest(data, "sha256").hexdigest()
                require(actual == checksum, f"Checksum mismatch: {name}")
            for name in ("vms.exe", "VMS-Desktop.exe", COMPONENTS_MEMBER, MEX_MEMBER):
                check_pe(archive.read(name), name)
            check_simulink(archive)
            local_links = check_manual_links(archive, names)
            check_benchmark(archive.read(ADVANCED_BENCHMARK), checksums["vms.exe"])
            check_aero_benchmark(archive.read(AERO_BENCHMARK), checksums["vms.exe"])
            check_simulink_benchmark(archive.read(SIMULINK_BENCHMARK), checksums["vms.exe"],
                                     checksums[MEX_MEMBER], checksums[MODEL_MEMBER])
            check_example_receipts(archive.read(ADVANCED_BENCHMARK), archive.read(SIMULINK_BENCHMARK),
                                   checksums)
            with ZipFile(BytesIO(archive.read(f"exchange/{FMU_NAME}"))) as fmu:
                dll = "binaries/win64/vms_fmi2.dll"
                require(members(fmu) == {"modelDescription.xml", dll}, "Unexpected FMU payload")
                check_pe(fmu.read(dll), dll)
            archive.extractall(root)
    return {"sha256": kit_hash, "files": len(names), "upstream_packages": package_count,
            "notices": len(notices), "local_manual_links": local_links}


def smoke_components(root):
    exe = root / COMPONENTS_MEMBER
    example = subprocess.check_output([exe, "--example"], cwd=root, timeout=30)
    request = json.loads(example)
    grid = request["tire_grid"]
    expected_points = len(grid["loads_n"]) * len(grid["slip_ratios"]) * len(grid["slip_angles_rad"])
    replay = subprocess.run([exe, "-"], cwd=root, input=example, capture_output=True, timeout=60)
    require(replay.returncode == 0, "Component example replay failed: "
            + (replay.stderr or replay.stdout).decode("utf-8", errors="replace").strip())
    result = json.loads(replay.stdout)
    require(result["passed"] is True and result["checks"]
            and all(item["passed"] is True for item in result["checks"])
            and len(result["tire"]) == expected_points > 0
            and len(result["relaxation"]) == len(grid["loads_n"]) > 0
            and len(result["damper"]) == len(request["damper_rates_mps"]) > 0
            and {"compression", "rebound"} <= result["fit"].keys(),
            "Invalid component example replay report")
    return {"sha256": digest(exe), "tire_points": len(result["tire"]), "checks": len(result["checks"])}


def smoke_fit(root, invoke):
    """Exercise the optional Python workflow without a source checkout or measurement data."""
    def fit(component, *args):
        proc = subprocess.run([sys.executable, "-B", f"tools/fit_{component}.py", *args],
                              cwd=root, capture_output=True, timeout=120)
        require(proc.returncode == 0, f"{component} fit failed: "
                f"{(proc.stdout or proc.stderr).decode('utf-8', errors='replace')[:500]}")
        reply = json.loads(proc.stdout)
        require(reply["status"] == "ok", f"Unexpected {component} fit response")
        return reply

    for part in ("tire", "damper"):
        require(fit(part, "--example", part + ".csv")["synthetic"], "Expected synthetic data")
    tire = fit("tire", "tire.csv", "--out-case", "fitted.json")
    require(tire["case"]["validated"], "Unchecked tire fit")
    expected = json.loads((root / "fitted.json").read_bytes())
    require(expected["vehicle"]["tire"] == [tire["tire"]] * 2, "Tire coefficients differ")
    name = "fitted.json"
    for i, axle in enumerate(("front", "rear")):
        filename = f"with-{axle}.json"
        result = fit("damper", "damper.csv", "--calibration-repeats", "1,2",
                     "--validation-repeats", "3", "--axle", axle, "--motion-ratio",
                     ("0.8", "0.9")[i], "--template", name, "--out-case", filename)
        require(result["wheel_force_max_relative_difference"] < 1e-9, "Motion ratio mismatch")
        expected["vehicle"]["suspension"][i].update(result["wheel"])
        require(json.loads((root / filename).read_bytes()) == expected,
                f"Unexpected changes outside {axle} damper")
        name = filename
    trial = invoke("run", name)
    require(trial["status"] == "succeeded" and trial["plan_hash"] == result["case"]["plan_hash"],
            "Combined fitted case did not reproduce its plan")
    driving_expected = json.loads((root / DRIVING_EXAMPLE).read_bytes())
    require(driving_expected["vehicle"]["design"] and driving_expected["controls"]["program"],
            "Driving fixture must exercise a catalog design and a control program")
    fitted_driving = "fitted-driving.json"
    driving_fit = fit("damper", "damper.csv", "--calibration-repeats", "1,2", "--validation-repeats", "3",
                      "--axle", "rear", "--motion-ratio", "0.9", "--template", DRIVING_EXAMPLE,
                      "--out-case", fitted_driving)
    require(driving_fit["wheel_force_max_relative_difference"] < 1e-9, "Driving fit motion ratio mismatch")
    driving_expected["vehicle"]["suspension"][1].update(driving_fit["wheel"])
    require(json.loads((root / fitted_driving).read_bytes()) == driving_expected,
            "Driving fit changed settings outside the rear damper")
    driving = invoke("run", fitted_driving)
    require(driving["status"] == "succeeded" and driving["samples"] == 2401
            and driving_fit["case"]["model"] == DRIVING_MODEL
            and driving["plan_hash"] == driving_fit["case"]["plan_hash"],
            "Fitted driving case did not reproduce its plan")
    input_aero = "examples/full/aero.json"
    fitted_aero = "fitted-aero.json"
    aero_expected = json.loads((root / input_aero).read_bytes())
    require(aero_expected["vehicle"]["aero"] and aero_expected["controls"]["program"],
            "Aero fixture must include explicit drag and control settings")
    aero_fit = fit("damper", "damper.csv", "--calibration-repeats", "1,2", "--validation-repeats", "3",
                   "--axle", "front", "--motion-ratio", "0.8", "--template", input_aero,
                   "--out-case", fitted_aero)
    aero_expected["vehicle"]["suspension"][0].update(aero_fit["wheel"])
    require(json.loads((root / fitted_aero).read_bytes()) == aero_expected
            and aero_fit["case"]["model"] == AERO_MODEL
            and aero_fit["wheel_force_max_relative_difference"] < 1e-9,
            "Aero fit changed settings outside the front damper")
    aero = invoke("run", fitted_aero, "--plan-hash", aero_fit["case"]["plan_hash"])
    require(aero["status"] == "succeeded" and aero["samples"] == 5001
            and aero["plan_hash"] == aero_fit["case"]["plan_hash"],
            "Fitted aero case did not reproduce its plan")
    return {"synthetic": True, "samples": trial["samples"], "plan_hash": trial["plan_hash"],
            "driving": {"samples": driving["samples"], "plan_hash": driving["plan_hash"]},
            "aero": {"samples": aero["samples"], "plan_hash": aero["plan_hash"]}}


def smoke_catalog(root, invoke):
    catalog = invoke("catalog")
    check_driving_benchmark((root / DRIVING_BENCHMARK).read_bytes(), catalog)
    check_driving_benchmark((root / REFERENCE_BENCHMARK).read_bytes(), catalog, reference=True)
    require(catalog["kind"] == "catalog" and catalog["model"] == DRIVING_MODEL
            and catalog["data_origin"] == "synthetic", "Invalid catalog identity")
    for name, count in (("vehicles", len(CLASSES)), ("scenarios", 50)):
        rows = catalog[name]
        require(len(rows) == len({row["id"] for row in rows}) == count
                and all(row["id"] and row["title"] and row["description"] for row in rows),
                f"Invalid catalog {name}")
    path = "created-electric-suv.json"
    create = invoke("create", "--scenario", "lane-single", "--vehicle", "suv",
                    "--power", "electric", "--drive", "all", "--ride", "firm",
                    "--front-suspension", "double_wishbone", "--rear-suspension", "multi_link",
                    "--duration-s", "4", "--out", path)
    case = json.loads((root / path).read_bytes())
    design = {"kind": "suv", "power": "electric", "driven": "all", "ride": "firm",
              "linkage": ["double_wishbone", "multi_link"]}
    require(create["kind"] == "create" and create["status"] == "created" and create["model"] == DRIVING_MODEL
            and case["case_id"] == create["case_id"] == "lane-single"
            and case["vehicle"]["design"] == create["summary"]["design"] == design
            and case["controls"]["program"]["steer_wave"],
            "Created case did not preserve the electric AWD SUV and lane change")
    plan = invoke("plan", path)
    require(plan["status"] == "planned" and plan["model"] == DRIVING_MODEL
            and plan["samples"] == create["summary"]["samples"] == 4001
            and plan["plan_hash"] == create["plan_hash"], "Created case did not reproduce its plan")
    run = invoke("run", path, "--plan-hash", plan["plan_hash"])
    require(run["kind"] == "run" and run["status"] == "succeeded"
            and run["samples"] == plan["samples"] and run["plan_hash"] == plan["plan_hash"],
            "Created case did not complete its CPU run")
    result = invoke("result", run["run_id"])
    require(result["status"] == "succeeded" and result["model"] == DRIVING_MODEL
            and result["run_id"] == run["run_id"] and result["plan_hash"] == plan["plan_hash"]
            and result["samples"] == plan["samples"], "Created case did not produce a verified result")
    return {"vehicles": len(catalog["vehicles"]), "scenarios": len(catalog["scenarios"]), "design": design,
            "run_id": run["run_id"], "samples": run["samples"], "plan_hash": run["plan_hash"]}


def smoke_aero(root, invoke):
    name = "created-aero.json"
    values = {"cd": 0.43, "front_area_m2": 2.73, "density_kg_m3": 1.18}
    made = invoke("create", "--scenario", "cruise-flat", "--vehicle", "suv", "--aero", "on",
                  "--cd", "0.43", "--front-area-m2", "2.73", "--density-kg-m3", "1.18",
                  "--duration-s", "2.4", "--out", name)
    case = json.loads((root / name).read_bytes())
    planned = invoke("plan", name)
    require(made["status"] == "created" and planned["status"] == "planned"
            and made["model"] == planned["model"] == AERO_MODEL
            and made["summary"]["aero"] == case["vehicle"]["aero"] == planned["input"]["vehicle"]["aero"] == values
            and planned["aero"]["model"] == "longitudinal_still_air"
            and math.isclose(planned["aero"]["factor_kg_per_m"],
                             0.5 * values["cd"] * values["front_area_m2"] * values["density_kg_m3"])
            and planned["plan_hash"] == made["plan_hash"], "Aero create and plan differ")
    trial = invoke("run", name, "--plan-hash", planned["plan_hash"])
    result = invoke("result", trial["run_id"])
    require(trial["status"] == result["status"] == "succeeded" and result["model"] == AERO_MODEL
            and trial["samples"] == result["samples"] == 2401
            and trial["plan_hash"] == result["plan_hash"] == planned["plan_hash"],
            "Aero plan did not produce a verified CPU run")
    return {"plan_hash": trial["plan_hash"], "run_id": trial["run_id"], "samples": result["samples"]}


def smoke_lab(root, invoke, command):
    sample = invoke("lab", LAB_EXAMPLE, "--check")
    require(sample["status"] == "valid" and sample["summary"]["traffic"] == ["lead"]
            and sample["summary"]["sensors"] == ["front-radar"] and sample["summary"]["acc"] is True,
            "Unexpected packaged lab example")
    name = "created-lab.json"
    made = invoke("lab-init", DRIVING_EXAMPLE, "--scene", "follow", "--acc", "--out", name)
    checked = invoke("lab", name, "--check")
    run = invoke("lab", name, "--runs-dir", "lab-runs")
    stored = invoke("lab", run["run_dir"], "--check")
    require(made["kind"] == "lab-init" and made["status"] == "created" and checked["status"] == "valid"
            and run["status"] == "succeeded" and stored["status"] == "intact"
            and made["summary"] == checked["summary"] == run["summary"] == stored["summary"]
            and run["backend"] == "cpu" and run["precision"] == "f64"
            and run["stats"]["computations"] > 0 and run["stats"]["detections"] > 0,
            "Lab initialization, simulation or verification failed")
    # Alter only the isolated smoke run to exercise the integrity failure path.
    with (root / run["run_dir"] / "signals.csv").open("ab") as signals:
        signals.write(b"\n")
    bad = command("lab", run["run_dir"], "--check")
    require(bad.returncode != 0 and json.loads(bad.stdout)["error"]["code"] == "INTEGRITY_ERROR",
            "Lab check accepted altered signals")
    return {"samples": run["summary"]["samples"], "detections": run["stats"]["detections"],
            "session_sha256": stored["summary"]["session_sha256"], "altered_run_rejected": True}


def smoke_python(root):
    # Explicitly use the archived module; no installed third-party adapter is needed.
    script = """
from pathlib import Path
import sys
from dataclasses import replace
sys.path.insert(0, "tools/python")
from vmslink import Row, Traffic
from vmslink.traffic import Origin
row = Row("lead", "sedan", 16.0, 0.0, 0.0, 0.0, 8.0, 0.0, 4.7, 1.8, 1.5)
frames = [{"lead": replace(row, x_m=row.x_m + k * 0.8)} for k in range(11)]
Traffic(100000, frames, Origin(), {"tool": "kit", "tool_version": "1", "data_origin": "synthetic"}).write(
    Path("python-lead.csv"))
"""
    def python(*args):
        proc = subprocess.run([sys.executable, "-B", "-I", "-X", "utf8", *args], cwd=root,
                              capture_output=True, timeout=120)
        require(proc.returncode == 0, f"Packaged Python workflow failed: "
                f"{proc.stderr.decode('utf-8', errors='replace')[:800]}")
        return proc.stdout

    python("-c", script)
    output = python("tools/python/examples/lab_traffic.py", "--vms", root / "vms.exe",
                    "--traffic", "python-lead.csv", "--out", "python-lab.json",
                    "--runs-dir", "python-lab-runs", "--acc")
    report = json.loads(output)
    require(report["stored"] == "intact" and report["stats"]["detections"] > 0
            and report["stats"]["computations"] > 0,
            "Packaged Python example did not replay the synthetic traffic")
    return {"stored": report["stored"], "detections": report["stats"]["detections"]}


def smoke(root, use_gpu, use_desktop, use_fit=False, all_scenarios=False):
    def command(*args):
        return subprocess.run([root / "vms.exe", *args, "--json"], cwd=root,
                              capture_output=True, timeout=100)

    def invoke(*args):
        proc = command(*args)
        require(proc.returncode == 0, f"{args[0]} exited with {proc.returncode}: "
                f"{(proc.stdout + proc.stderr).decode('utf-8', errors='replace').strip()}")
        return json.loads(proc.stdout)

    version = invoke("version")
    require(version["kind"] == "version" and version["app_version"] == VERSION, "Unexpected CLI version")
    devices = invoke("devices")
    require(devices["kind"] == "devices" and "cpu/f64" in devices["qualified"], "CPU device unavailable")
    report = {"version": version["app_version"], "devices": devices}
    report["cli_sha256"] = digest(root / "vms.exe")
    report["desktop_sha256"] = digest(root / "VMS-Desktop.exe")
    check_benchmark((root / ADVANCED_BENCHMARK).read_bytes(), report["cli_sha256"])
    check_aero_benchmark((root / AERO_BENCHMARK).read_bytes(), report["cli_sha256"])
    report["aero_receipt_matches"] = True
    report["matches_measured_cli"] = True
    check_simulink_benchmark((root / SIMULINK_BENCHMARK).read_bytes(), report["cli_sha256"],
                             digest(root / MEX_MEMBER), digest(root / MODEL_MEMBER))
    report["simulink_receipt_matches"] = True
    report["components"] = smoke_components(root)
    report["catalog"] = smoke_catalog(root, invoke)
    report["aero"] = smoke_aero(root, invoke)
    report["lab"] = smoke_lab(root, invoke, command)
    layouts = {row["id"]: row["sensors"] for row in invoke("sensors", "list")["layouts"]}
    require(all(layouts.get(name) == count for name, count in {
        "tesla-model-3-current": 7, "tesla-model-3-current-bumper": 8, "tesla-model-3": 8,
        "hyundai-ioniq-5-drive": 6, "hyundai-ioniq-5-around": 10, "hyundai-ioniq-5-parking": 12
    }.items()), "Missing documented sensor layout")
    junction = "examples/lab/junction.json"
    map_file = "examples/lab/junction.map.json"
    road = invoke("map", "inspect", map_file)["summary"]
    require(road["roads"] == 2 and road["obstacles"] == 2, "Wrong junction geometry")
    invoke("create", "--scenario", "cruise-flat", "--vehicle", "ioniq5", "--speed-kmh", "36",
           "--duration-s", "16", "--out", "reference-car.json")
    generated = invoke("lab-init", "reference-car.json", "--layout", "hyundai-ioniq-5-drive",
                       "--map", map_file, "--route", "main")
    require(generated == json.loads((root / junction).read_bytes()), "Junction does not reproduce from its map")
    moved = invoke("sensors", "edit", junction, "front-radar", "--y", "0.12")
    generated["lab"]["world"]["sensors"][0]["position_m"][1] = 0.12
    require(moved == generated, "Moving a sensor changed unrelated inputs")
    experiment = invoke("lab", junction)
    stats = experiment["stats"]
    require(experiment["status"] == "succeeded" and stats["first_obstacle_id"] == "barrier-1"
            and stats["detections"] > 0 and 0 < stats["first_obstacle_overlap_us"] < 16_000_000
            and 0 < stats["max_abs_offset_m"] < 0.5
            and invoke("lab", experiment["run_dir"], "--check")["status"] == "intact",
            "Map, obstacle or sensor tracking failed")
    report["junction"] = {"map": road, "layouts": layouts, "moved_sensor": True, "stats": stats}
    report["python"] = smoke_python(root)
    if use_fit:
        report["fit"] = smoke_fit(root, invoke)
    # The packaged examples must round-trip as cases even when the source
    # checkout and its working directory are unavailable.
    for name in EXAMPLES["full"]:
        if name.endswith(".schema.json") or not name.endswith(".json"):
            continue
        example = f"examples/full/{name}"
        spec = json.loads((root / example).read_bytes())
        trial = invoke("plan", example)
        expected = spec["solver"]["duration_us"] // spec["solver"]["step_us"] + 1
        require(trial["status"] == "planned" and trial["model"] == "full-car-14@" + spec["model"]["version"]
                and trial["samples"] == expected, f"Invalid full-car example: {name}")
    fixtures = (
        ("quarter", "examples/quarter/bump.json", "quarter-car-2@0.1.0", 10, 2401, "summary.json"),
        ("full", "examples/full/bump.json", "full-car-14@1.0.0", 72, 2401, "full-summary.json"),
        ("advanced", "examples/full/advanced.json", "full-car-14@1.1.0", 80, 4801, None),
        ("driving", DRIVING_EXAMPLE, DRIVING_MODEL, 80, 2401, None),
        ("reference", "examples/full/ioniq5.json", "full-car-14@1.4.0", 80, 9001, None),
    )
    for case, example, model, columns, expected, sample_summary in fixtures:
        run = invoke("run", example)
        require(run["kind"] == "run" and run["status"] == "succeeded" and run["samples"] == expected,
                f"Unexpected {case} run receipt")
        run_id = run["run_id"]
        result = invoke("result", run_id)
        require(result["kind"] == "result" and result["status"] == "succeeded" and result["model"] == model
                and result["run_id"] == run_id and result["plan_hash"] == run["plan_hash"], f"Invalid {case} result")
        out = f"verified-{case}.csv"
        export = invoke("export", run_id, "--out", out)
        hash_csv = digest(root / out)
        require(export["kind"] == "export" and export["status"] == "exported" and export["run_id"] == run_id
                and hash_csv == export["signals_sha256"] == result["signals_sha256"], f"Invalid {case} CSV receipt")
        with (root / out).open(encoding="utf-8", newline="") as data:
            rows = csv.reader(data)
            header = next(rows)
            require(len(header) == len(set(header)) == columns and header[0] == "time_s", f"Invalid {case} header")
            if case in ("advanced", "driving", "reference"):
                require(header[-8:] == [f"{wheel}_tire_u{axis}_m" for axis in ("x", "y")
                                        for wheel in ("fl", "fr", "rl", "rr")], "Unexpected tire state columns")
            samples = 0
            for row in rows:
                require(len(row) == columns, f"Wrong {case} CSV row width")
                require(all(math.isfinite(float(value)) for value in row), f"Nonfinite {case} CSV value")
                samples += 1
        require(samples == run["samples"] == result["samples"] == export["samples"], f"Wrong {case} sample count")
        if sample_summary:
            sample = json.loads((root / "sample" / sample_summary).read_bytes())
            require(hash_csv == digest(root / f"sample/{case}-bump.csv") == sample["signals_sha256"]
                    and result["plan_hash"] == sample["plan_hash"] and model == sample["model"]
                    and run["summary"] == sample["summary"], f"{case} sample differs from extracted run")
        report[case] = {"run_id": run_id, "samples": samples, "columns": columns, "signals_sha256": hash_csv}

    template = "examples/full/advanced.json"
    source = "examples/full/tire-test.csv"
    comparison = invoke("tire", "compare", template, "--source", source,
                        "--axle", "front", "--out", "force-errors.csv")
    # This synthetic fixture has +12 N in Fx and -5 N in Fy on purpose.
    combined = comparison["groups"]["combined"]
    require(comparison["status"] == "evaluated" and comparison["overall"]["samples"] == 21
            and comparison["source_sha256"] == digest(root / source)
            and comparison["output"]["sha256"] == digest(root / "force-errors.csv")
            and combined["samples"] == 12 and abs(combined["fx"]["bias_n"] + 12) < 1e-8
            and abs(combined["fy"]["bias_n"] - 5) < 1e-8 and abs(combined["vector_rmse_n"] - 13) < 1e-8,
            "Synthetic tire comparison did not recover the prescribed offsets")
    report["synthetic_tire_test"] = {"samples": comparison["overall"]["samples"], "combined": combined}
    profile = "generated-profile.csv"
    imported = "imported-profile.json"
    generated = invoke("road", "generate", template, "--out", profile)
    reimport = invoke("road", "import", template, "--source", profile, "--out", imported)
    regenerated = invoke("road", "generate", imported, "--out", "reimported-profile.csv")
    require(generated["status"] == regenerated["status"] == "exported" and reimport["status"] == "imported"
            and generated["csv_sha256"] == reimport["source_sha256"] == regenerated["csv_sha256"]
            == digest(root / profile) == digest(root / "reimported-profile.csv")
            and generated["profile"] == reimport["profile"] == regenerated["profile"],
            "Road CSV round trip changed the resolved profile")
    imported_run = invoke("run", imported)
    imported_result = invoke("result", imported_run["run_id"])
    require(imported_run["status"] == "succeeded" and imported_run["samples"] == report["advanced"]["samples"]
            and imported_result["signals_sha256"] == report["advanced"]["signals_sha256"],
            "Reimported road changed the full-car trace")
    report["road_round_trip"] = {"nodes": generated["profile"]["nodes"],
                                 "csv_sha256": generated["csv_sha256"], "signals_match": True}
    from_tracks = "sampled-tracks.json"
    tracks = invoke("road", "import", template, "--source", "examples/full/tracks.csv", "--out", from_tracks)
    tracks_plan = invoke("plan", from_tracks)
    require(tracks["status"] == "imported" and tracks["height_scale"] == 0.001
            and tracks_plan["status"] == "planned" and tracks_plan["model"] == "full-car-14@1.1.0",
            "Could not plan the packaged sampled road")

    def exercise_sweep(name, path, axes, count, backend):
        sweep = invoke("sweep", path, *(arg for axis in axes for arg in ("--axis", axis)),
                       "--max-cases", str(count), "--backend", backend)
        compute = sweep["compute"]
        precision = "f32" if backend == "gpu" else "f64"
        require(sweep["kind"] == "sweep" and sweep["status"] == "succeeded" and compute["backend"] == backend
                and compute["precision"] == precision and compute["cases"] == len(sweep["rows"]) == count,
                f"Invalid {name} sweep receipt")
        rechecks = compute["cpu_rechecks"]
        if backend == "gpu":
            require(compute["rechecks_passed"] is True and rechecks
                    and compute["selected_index"] in {row["index"] for row in rechecks}
                    and all(row["cpu_f64"] and row["delta"] for row in rechecks), "GPU CPU rechecks failed")
        report[f"{name}_sweep"] = {"cases": compute["cases"], "precision": precision,
                                   "cpu_rechecks": len(rechecks), "rechecks_passed": compute["rechecks_passed"]}
        # Reproduce the selected setting as an ordinary CPU experiment.
        selected = root / f"{name}-candidate.json"
        with selected.open("x", encoding="utf-8") as stream:
            json.dump(sweep["selected_input"], stream, allow_nan=False)
        candidate = invoke("run", selected)
        idx = compute["selected_index"]
        expected = (next(row["cpu_f64"] for row in rechecks if row["index"] == idx)
                    if backend == "gpu" else next(r["metrics"] for r in sweep["rows"] if r["index"] == idx))
        for key in ("peak_az_mps2", "peak_pitch_rad", "peak_heave_m", "peak_roll_rad",
                    "min_fz_n", "max_compression_m"):
            require(candidate["summary"][key] == expected[key], f"{name} candidate differs from CPU: {key}")
        report[f"{name}_sweep"]["cpu_replay"] = "matched"

    for backend in ("cpu", "gpu") if use_gpu else ("cpu",):
        exercise_sweep(backend, "examples/full/bump.json",
                       ("/speed_kmh=29,30,31", "/vehicle/damper_n_s_per_m=1750,1800"), 6, backend)
        exercise_sweep("advanced_" + backend, template,
                       ("/speed_kmh=36,54", "/vehicle/suspension/0/spring_n_per_m=26000,36000",
                        "/vehicle/tire/1/stiffness_y=12,18"), 8, backend)
        exercise_sweep("reference_" + backend, "examples/full/ioniq5.json",
                       ("/speed_kmh=60,80,90",), 3, backend)
        exercise_sweep("driving_" + backend, DRIVING_EXAMPLE,
                       ("/vehicle/damping_scale=0.85,1,1.15",), 3, backend)

    if use_desktop:
        capture = root / "workbench-smoke.png"
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = subprocess.SW_HIDE
        def capture_desktop(output, *args):
            proc = subprocess.run([root / "VMS-Desktop.exe", *args,
                                   "--capture", output, "--runs-dir", "runs", "--time", "0.71"], cwd=root,
                                  startupinfo=startup, capture_output=True, timeout=100)
            require(proc.returncode == 0, f"Desktop capture failed: {proc.stderr.decode('utf-8', errors='replace')}")
            with output.open("rb") as data:
                header = data.read(24)
            require(len(header) == 24 and header[:16] == b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR", "Invalid capture PNG")
            width, height = struct.unpack_from(">II", header, 16)
            require(width > 0 and height > 0, "Empty desktop capture")
            return {"width": width, "height": height, "sha256": digest(output)}

        def replay(name, output):
            return capture_desktop(output, "--run-id", report[name]["run_id"])

        report["desktop"] = replay("full", capture)
        report["advanced_desktop"] = replay("advanced", root / "profile-smoke.png")
        report["driving_desktop"] = replay("catalog", root / "driving-smoke.png")
        report["lab_desktop"] = capture_desktop(root / "lab-smoke.png", "--case", LAB_EXAMPLE,
                                                "--tab", "lab", "--panel", "world")

        def compare_lab(key, source, panel):
            cli = invoke("lab", source)
            expected = Path(cli["run_dir"])
            if not expected.is_absolute():
                expected = root / expected
            before = set((root / "runs").glob("lab-*/manifest.json"))
            frame = capture_desktop(root / f"{key}-app.png", "--case", source, "--tab", "lab",
                                    "--panel", panel, "--exercise", "run")
            added = set((root / "runs").glob("lab-*/manifest.json")) - before
            require(len(added) == 1, f"Expected one desktop session for {key}")
            actual = added.pop().parent
            for path in (expected, actual):
                require(invoke("lab", str(path), "--check")["status"] == "intact",
                        f"Failed to verify session {path.name}")
            manifests = [json.loads((p / "manifest.json").read_bytes()) for p in (expected, actual)]
            stats = [json.loads((p / "stats.json").read_bytes()) for p in (expected, actual)]
            # Wall-clock timings legitimately differ across profiles. Keep all simulated
            # deadlines, control decisions and sensor frame hashes in the comparison.
            for record, result in zip(manifests, stats):
                del record["run_id"], record["stats_sha256"], result["timing"]
            require(manifests[0] == manifests[1] and stats[0] == stats[1],
                    f"Desktop session and CLI differ for {key}")
            return {"matches_cli": True, "frame": frame, "samples": manifests[0]["samples"],
                    "signals_sha256": manifests[0]["signals_sha256"],
                    "frames_sha256": manifests[0]["frames_sha256"], "stats": stats[0]["stats"]}

        invoke("create", "--vehicle", "suv", "--scenario", "bump-both", "--speed-kmh", "50",
               "--duration-s", "25", "--aero", "on", "--out", "my-suv.json")
        invoke("lab-init", "my-suv.json", "--scene", "brake", "--acc", "--sensors", "3",
               "--ecu-period-us", "20000", "--delay-us", "2000", "--out", "my-lab.json")
        report["lab_replays"] = {
            "follow": compare_lab("follow", LAB_EXAMPLE, "world"),
            "brake": compare_lab("brake", "my-lab.json", "computer"),
            "junction": compare_lab("junction", junction, "map"),
        }

        # Run both binaries independently. The GUI may use a different build profile.
        # Verify the complete time series and input identity, not a plot of a CLI trace.
        def compare_run(key, cli_run_id, *arguments):
            before = set((root / "runs").glob("*/manifest.json"))
            frame = capture_desktop(root / f"{key}-new.png", *arguments, "--exercise", "run")
            added = set((root / "runs").glob("*/manifest.json")) - before
            require(len(added) == 1, f"Expected one new desktop run for {key}")
            gui_id = added.pop().parent.name
            new = invoke("result", gui_id)
            ref = invoke("result", cli_run_id)
            require(new["status"] == "succeeded" and new["run_id"] == gui_id
                    and all(new[k] == ref[k] for k in ("model", "plan_hash", "samples", "signals_sha256", "summary")),
                    f"Desktop output differs from the CLI for {key}")
            return {"run_id": gui_id, "samples": new["samples"], "signals_sha256": new["signals_sha256"],
                    "matches_cli": True, "frame": frame}

        before = set((root / "runs").glob("*/manifest.json"))
        report["setup_views"] = {
            panel: capture_desktop(root / f"editor-{panel}.png", "--staged", "--panel", panel,
                                   "--case", junction, "--width", "1060", "--height", "680")
            for panel in ["map-editor", "sensor-editor", "garage"]
        }
        require(before == set((root / "runs").glob("*/manifest.json"))
                and len({view["sha256"] for view in report["setup_views"].values()}) == 3,
                "Setup editors produced a run or displayed the same screen")
        report["desktop_runs"] = {}
        for key, source in [("catalog", "created-electric-suv.json"), ("advanced", template),
                            ("driving", DRIVING_EXAMPLE), ("reference", "examples/full/ioniq5.json")]:
            report["desktop_runs"][key] = compare_run(key, report[key]["run_id"], "--case", source)

        if all_scenarios:
            # Independent selection paths: no case file is passed to the desktop.
            # Rotate the cars and two viewport sizes over the catalog.
            library = invoke("catalog")
            cars = [v["id"] for v in library["vehicles"]]
            # Regenerate the precise model, controls, seed and profile that
            # produced every row of the hardware audit with the packaged CLI.
            audit = json.loads((root / DRIVING_BENCHMARK).read_bytes())
            for index, row in enumerate(audit["comparisons"]):
                c = row["case"]
                d = c["design"]
                sample = invoke("create", "--scenario", c["scenario"], "--vehicle", d["kind"],
                                "--drive", d["driven"], "--power", d["power"],
                                "--out", f"hardware-case-{index}.json")
                require(sample["plan_hash"] == c["case_hash"] and sample["summary"]["design"] == d,
                        f"Packaged CLI does not match driving trial {index}")
            report["driving_plans_checked"] = len(audit["comparisons"])
            reference = json.loads((root / REFERENCE_BENCHMARK).read_bytes())
            for index, row in enumerate(reference["comparisons"]):
                c = row["case"]
                sample = invoke("create", "--scenario", c["scenario"], "--vehicle", "ioniq5",
                                "--out", f"reference-case-{index}.json")
                require(sample["plan_hash"] == c["case_hash"] and sample["summary"]["design"] == c["design"],
                        f"Packaged CLI does not match reference trial {index}")
            report["reference_plans_checked"] = len(reference["comparisons"])
            report["desktop_scenarios"] = {}
            for i, case in enumerate(library["scenarios"]):
                scenario = case["id"]
                car = cars[i % len(cars)]
                choice = ["--scenario", scenario, "--vehicle", car]
                source = f"trial-{i}.json"
                created = invoke("create", *choice, "--out", source)
                cli_run = invoke("run", source, "--plan-hash", created["plan_hash"])
                size = ["--width", "1060", "--height", "680"] if i % 2 else []
                checked = compare_run(f"trial-{i}", cli_run["run_id"], *choice, *size)
                report["desktop_scenarios"][scenario] = {"vehicle": car, **checked}
        report["vehicle_selector"] = capture_desktop(root / "vehicle-selector.png", "--fresh",
                                                     "--vehicle", "suv", "--scenario", "lane-single",
                                                     "--panel", "vehicles")
        require(report["driving_desktop"]["sha256"] != report["vehicle_selector"]["sha256"],
                "Vehicle selector capture unexpectedly matches the driving replay")
        require(report["desktop"]["sha256"] != report["advanced_desktop"]["sha256"],
                "Unexpected identical basic and advanced replays")
        # Failed automation must not silently run the default case.
        bad = root / "invalid-input.png"
        invalid = subprocess.run([root / "VMS-Desktop.exe", "missing.json", "--capture", bad,
                                  "--exercise", "run", "--runs-dir", "invalid-runs"], cwd=root,
                                 startupinfo=startup, capture_output=True, timeout=100)
        require(invalid.returncode != 0 and not bad.exists() and not (root / "invalid-runs").exists(),
                "Invalid input produced a fallback capture or experiment")
        report["desktop"]["invalid_input_rejected"] = True
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kit", type=Path)
    parser.add_argument("--gpu", action="store_true", help="exercise explicit GPU sweep and CPU rechecks")
    parser.add_argument("--desktop", action="store_true", help="exercise native replay and viewport capture")
    parser.add_argument("--all-scenarios", action="store_true",
                        help="also compare every desktop scenario with CLI create and run, rotating all cars")
    parser.add_argument("--fit", action="store_true", help="exercise optional tire and damper fits (NumPy, SciPy)")
    args = parser.parse_args()
    try:
        with TemporaryDirectory(prefix="vms-win64-check-") as work:
            root = Path(work)
            report = unpack(args.kit, root)
            report.update(smoke(root, args.gpu, args.desktop or args.all_scenarios, args.fit, args.all_scenarios))
        print(json.dumps({"status": "passed", **report}, indent=2, allow_nan=False))
        return 0
    except (OSError, ValueError, KeyError, TypeError, StopIteration, csv.Error, BadZipFile,
            ET.ParseError, subprocess.SubprocessError) as error:
        print(json.dumps({"status": "failed", "error": str(error)}))
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
