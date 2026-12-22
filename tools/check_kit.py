"""Verify a locally built VMS Windows kit and exercise its extracted binaries offline."""
import argparse
import csv
from hashlib import file_digest
from io import BytesIO
import json
from pathlib import Path, PureWindowsPath
import re
import stat
import struct
import subprocess
from tempfile import TemporaryDirectory
from zipfile import BadZipFile, ZipFile

from package_windows import DOCS, EXAMPLES, FMU_NAME, require


SUMS = "SHA256SUMS.txt"
NOTICE_INDEX = "notices/dependencies.txt"
RUST_FILES = {"notices/rust/COPYRIGHT-library.html", *(f"notices/rust/licenses/{name}.txt"
              for name in ("MIT", "Apache-2.0", "Unicode-3.0"))}
PAYLOAD = {"vms.exe", "VMS-Desktop.exe", "START_HERE.md", *DOCS,
           *(f"examples/{family}/{name}" for family, names in EXAMPLES.items() for name in names),
           *(f"exchange/{name}" for name in (FMU_NAME, "quarter-1.4.xodr", "quarter-1.6.xodr")),
           "sample/quarter-bump.csv", "sample/summary.json", "sample/full-bump.csv",
           "sample/full-summary.json", SUMS, NOTICE_INDEX, *RUST_FILES}


def digest(path):
    with path.open("rb") as data:
        return file_digest(data, "sha256").hexdigest()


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


def check_pe(data, name):
    require(len(data) >= 64 and data[:2] == b"MZ", f"Missing MZ header: {name}")
    offset = struct.unpack_from("<I", data, 0x3C)[0]
    require(data[offset:offset + 6] == b"PE\0\0\x64\x86", f"Expected Windows x64 image: {name}")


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
            for name in ("vms.exe", "VMS-Desktop.exe"):
                check_pe(archive.read(name), name)
            with ZipFile(BytesIO(archive.read(f"exchange/{FMU_NAME}"))) as fmu:
                dll = "binaries/win64/vms_fmi2.dll"
                require(members(fmu) == {"modelDescription.xml", dll}, "Unexpected FMU payload")
                check_pe(fmu.read(dll), dll)
            archive.extractall(root)
    return {"sha256": kit_hash, "files": len(names), "upstream_packages": package_count, "notices": len(notices)}


def smoke(root, use_gpu, use_desktop):
    def invoke(*args):
        proc = subprocess.run([root / "vms.exe", *args, "--json"], cwd=root,
                              capture_output=True, timeout=100)
        require(proc.returncode == 0, f"{args[0]} exited with {proc.returncode}: "
                f"{(proc.stdout + proc.stderr).decode('utf-8', errors='replace').strip()}")
        return json.loads(proc.stdout)

    version = invoke("version")
    require(version["kind"] == "version" and version["app_version"] == "0.2.0", "Unexpected CLI version")
    devices = invoke("devices")
    require(devices["kind"] == "devices" and "cpu/f64" in devices["qualified"], "CPU device unavailable")
    report = {"version": version["app_version"], "devices": devices}
    # A rebuild on a different host can legitimately produce another hash.
    # Disclose whether this binary is exactly the one behind the measurements.
    report["cli_sha256"] = digest(root / "vms.exe")
    report["desktop_sha256"] = digest(root / "VMS-Desktop.exe")
    report["matches_measured_cli"] = all(
        json.loads((root / name).read_bytes())["exe_sha256"] == report["cli_sha256"]
        for name in DOCS if name.startswith("docs/benchmarks/")
    )
    # The packaged examples must round-trip as cases even when the source
    # checkout and its working directory are unavailable.
    for name in EXAMPLES["full"]:
        if not name.endswith(".schema.json"):
            trial = invoke("plan", f"examples/full/{name}")
            require(trial["status"] == "planned" and trial["model"] == "full-car-14@1.0.0"
                    and trial["samples"] == 2401, f"Invalid full-car example: {name}")
    for case, model, columns in (("quarter", "quarter-car-2@0.1.0", 10), ("full", "full-car-14@1.0.0", 72)):
        run = invoke("run", f"examples/{case}/bump.json")
        require(run["kind"] == "run" and run["status"] == "succeeded" and run["samples"] == 2401,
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
            samples = 0
            for row in rows:
                require(len(row) == columns, f"Wrong {case} CSV row width")
                samples += 1
        require(samples == run["samples"] == result["samples"] == export["samples"], f"Wrong {case} sample count")
        summary = "summary.json" if case == "quarter" else "full-summary.json"
        sample = json.loads((root / "sample" / summary).read_bytes())
        require(hash_csv == digest(root / f"sample/{case}-bump.csv") == sample["signals_sha256"]
                and result["plan_hash"] == sample["plan_hash"] and model == sample["model"]
                and run["summary"] == sample["summary"], f"{case} sample differs from extracted run")
        report[case] = {"run_id": run_id, "samples": samples, "columns": columns, "signals_sha256": hash_csv}

    for backend in ("cpu", "gpu") if use_gpu else ("cpu",):
        sweep = invoke("sweep", "examples/full/bump.json", "--axis", "/speed_kmh=29,30,31",
                       "--axis", "/vehicle/damper_n_s_per_m=1750,1800", "--max-cases", "6", "--backend", backend)
        compute = sweep["compute"]
        precision = "f32" if backend == "gpu" else "f64"
        require(sweep["kind"] == "sweep" and sweep["status"] == "succeeded" and compute["backend"] == backend
                and compute["precision"] == precision and compute["cases"] == len(sweep["rows"]) == 6,
                f"Invalid {backend} sweep receipt")
        rechecks = compute["cpu_rechecks"]
        if backend == "gpu":
            require(compute["rechecks_passed"] is True and rechecks
                    and compute["selected_index"] in {row["index"] for row in rechecks}
                    and all(row["cpu_f64"] and row["delta"] for row in rechecks), "GPU CPU rechecks failed")
        report[f"{backend}_sweep"] = {"cases": compute["cases"], "precision": precision,
                                       "cpu_rechecks": len(rechecks), "rechecks_passed": compute["rechecks_passed"]}
        # Reproduce the selected setting as an ordinary CPU experiment.
        selected = root / f"{backend}-candidate.json"
        with selected.open("x", encoding="utf-8") as stream:
            json.dump(sweep["selected_input"], stream, allow_nan=False)
        candidate = invoke("run", selected)
        idx = compute["selected_index"]
        expected = (next(row["cpu_f64"] for row in rechecks if row["index"] == idx)
                    if backend == "gpu" else sweep["rows"][idx]["metrics"])
        for key in ("peak_az_mps2", "peak_pitch_rad", "peak_heave_m", "peak_roll_rad",
                    "min_fz_n", "max_compression_m"):
            require(candidate["summary"][key] == expected[key], f"{backend} candidate differs from CPU: {key}")
        report[f"{backend}_sweep"]["cpu_replay"] = "matched"

    if use_desktop:
        capture = root / "workbench-smoke.png"
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = subprocess.SW_HIDE
        proc = subprocess.run([root / "VMS-Desktop.exe", "--run-id", report["full"]["run_id"],
                               "--capture", capture, "--runs-dir", "runs", "--time", "0.71"], cwd=root,
                              startupinfo=startup, capture_output=True, timeout=100)
        require(proc.returncode == 0, f"Desktop capture failed: {proc.stderr.decode('utf-8', errors='replace')}")
        with capture.open("rb") as data:
            header = data.read(24)
        require(len(header) == 24 and header[:16] == b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR", "Invalid capture PNG")
        width, height = struct.unpack_from(">II", header, 16)
        require(width > 0 and height > 0, "Empty desktop capture")
        # Failed automation must not silently run the default case.
        bad = root / "invalid-input.png"
        invalid = subprocess.run([root / "VMS-Desktop.exe", "missing.json", "--capture", bad,
                                  "--exercise", "run", "--runs-dir", "invalid-runs"], cwd=root,
                                 startupinfo=startup, capture_output=True, timeout=100)
        require(invalid.returncode != 0 and not bad.exists() and not (root / "invalid-runs").exists(),
                "Invalid input produced a fallback capture or experiment")
        report["desktop"] = {"width": width, "height": height, "sha256": digest(capture),
                             "invalid_input_rejected": True}
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kit", type=Path)
    parser.add_argument("--gpu", action="store_true", help="exercise explicit GPU sweep and CPU rechecks")
    parser.add_argument("--desktop", action="store_true", help="exercise native replay and viewport capture")
    args = parser.parse_args()
    try:
        with TemporaryDirectory(prefix="vms-win64-check-") as work:
            root = Path(work)
            report = unpack(args.kit, root)
            report.update(smoke(root, args.gpu, args.desktop))
        print(json.dumps({"status": "passed", **report}, indent=2, allow_nan=False))
        return 0
    except (OSError, ValueError, KeyError, TypeError, StopIteration, csv.Error, BadZipFile, subprocess.SubprocessError) as error:
        print(json.dumps({"status": "failed", "error": str(error)}))
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
