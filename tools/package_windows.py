"""Create a local Windows x64 kit from this build and a fixed allowlist of synthetic files."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
from subprocess import check_output
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist"
CLI = ROOT / "target/release/vms.exe"
FMU_NAME = "vms-quarter-win64.fmu"
EXAMPLES = ("bump.json", "replay.json", "si.map.json", "text.map.json", "synthetic.dat",
            "mapping.schema.json", "request.schema.json")


def require(condition, msg):
    if not condition:
        raise ValueError(msg)


def read_licenses(files):
    """Include the upstream notices for the locked Windows CLI dependency tree."""
    def cargo(*args):
        return check_output(["cargo", *args, "--locked", "--offline"], cwd=ROOT)

    metadata = json.loads(cargo("metadata", "--format-version", "1"))
    tree = cargo("tree", "-p", "vms-cli", "-e", "normal,build", "--target",
                 "x86_64-pc-windows-msvc", "--prefix", "none").decode("utf-8")
    deps = {tuple(x.split()[:2]) for x in tree.splitlines() if not x.startswith("vms-")}
    index = []
    for pkg in metadata["packages"]:
        key = (pkg["name"], "v" + pkg["version"])
        if key not in deps:
            continue
        deps.remove(key)
        folder = Path(pkg["manifest_path"]).parent
        notices = [f for f in folder.iterdir() if f.is_file() and
                   f.name.lower().startswith(("license", "notice", "copying", "copyright"))]
        require(notices, f"No license files found for {key}")
        index.append(" ".join(key) + "    " + pkg["license"])
        for f in notices:
            files[f"notices/{'-'.join(key)}/{f.name}"] = f.read_bytes()
    require(not deps, f"Missing packages: {deps}")
    files["notices/dependencies.txt"] = ("\n".join(sorted(index)) + "\n").encode("utf-8")
    sysroot = Path(check_output(["rustc", "--print", "sysroot"], text=True).strip())
    docs = sysroot / "share/doc/rust"
    files["notices/rust/COPYRIGHT-library.html"] = (docs / "COPYRIGHT-library.html").read_bytes()
    for name in ["MIT.txt", "Apache-2.0.txt", "Unicode-3.0.txt"]:
        files[f"notices/rust/licenses/{name}"] = (docs / "licenses" / name).read_bytes()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=DIST / "VMS-0.1.0-win64.zip")
    args = parser.parse_args()
    files = {"vms.exe": CLI.read_bytes(), "START_HERE.md": (ROOT / "docs/pilot.md").read_bytes()}
    for name in EXAMPLES:
        files["examples/quarter/" + name] = (ROOT / "examples/quarter" / name).read_bytes()
    with ZipFile(DIST / FMU_NAME) as archive:
        require(archive.read("modelDescription.xml") == (ROOT / "crates/vms-fmi2/modelDescription.xml").read_bytes(),
                "FMU description differs from this workspace")
        require(archive.read("binaries/win64/vms_fmi2.dll") == (ROOT / "target/release/vms_fmi2.dll").read_bytes(),
                "Rebuild the FMU after compiling the DLL")
    files["exchange/" + FMU_NAME] = (DIST / FMU_NAME).read_bytes()
    with TemporaryDirectory(prefix="vms-kit-") as work:
        case = ROOT / "examples/quarter/bump.json"

        def invoke(*parts):
            return json.loads(check_output([CLI, *parts, "--json"], cwd=work, timeout=30))

        run = invoke("run", case)
        require(run["status"] == "succeeded" and run["samples"] == 2401, "trial case failed")
        for rev in ("1.4", "1.6"):
            name = f"quarter-{rev}.xodr"
            reply = invoke("export-road", case, "--revision", rev, "--out", name)
            files["exchange/" + name] = (Path(work) / name).read_bytes()
            require(reply["sha256"] == sha256(files["exchange/" + name]).hexdigest(), "road mismatch")
        reply = invoke("export", run["run_id"], "--out", "quarter-bump.csv")
        data = (Path(work) / "quarter-bump.csv").read_bytes()
        require(reply["signals_sha256"] == sha256(data).hexdigest(), "signal hash mismatch")
        files["sample/quarter-bump.csv"] = data
        files["sample/summary.json"] = json.dumps({
            "model": "quarter-car-2@0.1.0", "case": "examples/quarter/bump.json",
            "source": "VMS synthetic CPU example", "plan_hash": run["plan_hash"],
            "signals_sha256": reply["signals_sha256"], "summary": run["summary"],
        }, indent=2).encode("utf-8")
    read_licenses(files)
    files["SHA256SUMS.txt"] = "".join(
        f"{sha256(data).hexdigest()}  {name}\n" for name, data in sorted(files.items())
    ).encode("utf-8")
    args.out.parent.mkdir(parents=True, exist_ok=True)
    with ZipFile(args.out, "x", compression=ZIP_DEFLATED) as archive:
        for name, data in sorted(files.items()):
            archive.writestr(name, data)
    print(args.out, len(files), "files", sha256(args.out.read_bytes()).hexdigest())


if __name__ == "__main__":
    main()
