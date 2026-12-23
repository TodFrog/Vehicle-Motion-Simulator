"""Check real 0.2 through 0.5 full-car artifacts against a 0.6 release, entirely offline.

Run python -B tools/check_legacy.py. Use --skip-desktop for headless CI.
Each producer writes to a disposable directory under target. Original kits
and existing run directories are never modified. CPU/f64 runs only.
"""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def require(ok, detail):
    if not ok:
        raise RuntimeError(detail)


def invoke(cwd, *cmd, reject=False):
    options = {}
    if os.name == "nt":
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = subprocess.SW_HIDE
        options["startupinfo"] = startup
        options["creationflags"] = subprocess.CREATE_NO_WINDOW
    env = dict(os.environ, APPDATA=str(cwd), LOCALAPPDATA=str(cwd))
    result = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True, timeout=60, **options)
    data = (result.stderr or result.stdout) if result.returncode else result.stdout
    require((result.returncode > 0 if reject else result.returncode == 0),
            f"{cmd} returned {result.returncode}: {data[:500]!r}")
    return data


def capture(cwd, desktop, rid, name, reject=False):
    path = cwd / f"{name}.png"
    error = invoke(cwd, desktop, "--fresh", "--run-id", rid, "--runs-dir", cwd / "runs",
                   "--capture", path, "--width", "1060", "--height", "680", "--time", "0.8",
                   reject=reject)
    if reject:
        require(not path.exists() and b"INTEGRITY_ERROR" in error, f"Unexpected rejection: {error!r}")
    else:
        image = path.read_bytes()
        require(image.startswith(b"\x89PNG\r\n\x1a\n") and image.endswith(b"IEND\xaeB\x60\x82"),
                f"Incomplete capture: {name}")


def check(cwd, version, producer, cli, desktop, example, width):
    cwd.mkdir()
    source = ROOT / "examples/full" / f"{example}.json"
    receipt = json.loads(invoke(cwd, producer, "run", source))
    rid = receipt["run_id"]
    run = cwd / "runs" / rid
    manifest = json.loads((run / "manifest.json").read_bytes())
    spec = json.loads(source.read_bytes())
    model = "full-car-14@" + spec["model"]["version"]
    require(manifest["app_version"] == version and manifest["model"] == model, "Wrong producer/model")
    old = json.loads(invoke(cwd, producer, "result", rid))
    new = json.loads(invoke(cwd, cli, "result", rid))
    require(old == new and receipt["summary"] == new["summary"], "Result changed")
    signals = run / "signals.csv"
    data = signals.read_bytes()
    sha = hashlib.sha256(data).hexdigest()
    require(sha == new["signals_sha256"] and new["plan_hash"] == receipt["plan_hash"], "Hash mismatch")
    with signals.open(encoding="utf8", newline="") as stream:
        rows = csv.reader(stream)
        require(len(next(rows)) == width, "Wrong column count")
        count = 0
        for row in rows:
            require(len(row) == width, "Ragged CSV")
            count += 1
        require(count == new["samples"] == receipt["samples"], "Wrong sample count")
    invoke(cwd, cli, "export", rid, "--out", "export.csv")
    require((cwd / "export.csv").read_bytes() == data, "Export is not byte-identical")
    if desktop:
        capture(cwd, desktop, rid, "replay")

    # Independently rerun the unmodified input with the current solver.
    replay = json.loads(invoke(cwd, cli, "--runs-dir", "fresh", "run", source))
    fresh = cwd / "fresh" / replay["run_id"]
    require((fresh / "signals.csv").read_bytes() == data, "Fresh calculation changed the CSV")
    require(replay["summary"] == new["summary"], "Fresh calculation changed the summary")
    artifacts = [signals]
    if spec["road"]["kind"] != "raised_cosine":
        profile = run / "profile.vmsroad"
        require(profile.read_bytes() == (fresh / profile.name).read_bytes(), "Profile changed")
        artifacts.append(profile)

    for artifact in artifacts:
        original = artifact.read_bytes()
        # Change just one bit without changing the file size, then restore it.
        try:
            altered = bytearray(original)
            altered[len(altered) // 2] ^= 1
            artifact.write_bytes(altered)
            for cmd in [("result", rid), ("export", rid, "--out", "rejected.csv")]:
                failed = json.loads(invoke(cwd, cli, *cmd, reject=True))
                require(failed["error"]["code"] == "INTEGRITY_ERROR", failed)
                require(not (cwd / "rejected.csv").exists(), "Exported corrupted data")
            if desktop:
                capture(cwd, desktop, rid, "rejected", reject=True)
        finally:
            artifact.write_bytes(original)
    require(json.loads(invoke(cwd, cli, "result", rid)) == new, "Restored data failed")
    return dict(version=version, model=model, example=example, samples=count, columns=width,
                signals_sha256=sha, plan_hash=new["plan_hash"], desktop=bool(desktop),
                rejected=[p.name for p in artifacts], fresh_csv_identical=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--v02", type=Path, default=ROOT / "dist/VMS-0.2.0-win64/vms.exe")
    parser.add_argument("--v03", type=Path, default=ROOT / "dist/VMS-0.3.0-win64/vms.exe")
    parser.add_argument("--v04", type=Path, default=ROOT / "dist/VMS-0.4.0-win64/vms.exe")
    parser.add_argument("--v05", type=Path, default=ROOT / "dist/VMS-0.5.0-win64/vms.exe")
    parser.add_argument("--cli", type=Path, default=ROOT / "target/release/vms.exe")
    parser.add_argument("--desktop", type=Path, default=ROOT / "target/release/VMS-Desktop.exe")
    parser.add_argument("--skip-desktop", action="store_true")
    args = parser.parse_args()
    cli = args.cli.resolve()
    desktop = None if args.skip_desktop else args.desktop.resolve()
    (ROOT / "target").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="legacy-") as temp:
        root = Path(temp)
        for binary, version in [(cli, "0.6.0"), (desktop, "0.6.0"), (args.v05.resolve(), "0.5.0"),
                                (args.v04.resolve(), "0.4.0"),
                                (args.v02.resolve(), "0.2.0"), (args.v03.resolve(), "0.3.0")]:
            if binary:
                require(invoke(root, binary, "--version").decode().split()[-1] == version,
                        f"Expected {version} at {binary}")
        for version, producer, example, width in [
            ("0.2.0", args.v02, "bump", 72),
            ("0.3.0", args.v03, "bump", 72),
            ("0.3.0", args.v03, "advanced", 80),
            ("0.4.0", args.v04, "bump", 72),
            ("0.4.0", args.v04, "advanced", 80),
            ("0.4.0", args.v04, "driving", 80),
            ("0.5.0", args.v05, "bump", 72),
            ("0.5.0", args.v05, "advanced", 80),
            ("0.5.0", args.v05, "driving", 80),
            ("0.5.0", args.v05, "aero", 80),
        ]:
            report = check(root / f"{version}-{example}", version, producer.resolve(),
                           cli, desktop, example, width)
            print(json.dumps(report), flush=True)
        source = ROOT / "examples/lab/follow.json"
        saved = json.loads(invoke(root, args.v05.resolve(), "lab", source))
        directory = root / saved["run_dir"]
        current = json.loads(invoke(root, cli, "lab", directory, "--check"))
        require(current["status"] == "intact", "0.5 lab integrity failed")
        if desktop:
            capture(root, desktop, directory.name, "old-lab")
        fresh = json.loads(invoke(root, cli, "lab", source, "--runs-dir", "new"))
        require(saved["stats"] == fresh["stats"], "Lab metrics changed")
        for name in ("signals.csv", "frames.jsonl", "session.json"):
            require((directory / name).read_bytes() == (root / fresh["run_dir"] / name).read_bytes(),
                    f"0.5 lab replay changed {name}")
        print(json.dumps({"version": "0.5.0", "example": "lab/follow", "desktop": bool(desktop),
                          "fresh_csv_identical": True, "frames_identical": True}), flush=True)


if __name__ == "__main__":
    main()
