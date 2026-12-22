"""Create a local Windows x64 kit from this build and a fixed allowlist of synthetic files."""
import argparse
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
from subprocess import check_output
import struct
from tempfile import TemporaryDirectory
from zipfile import ZipFile, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parents[1]
DIST = ROOT / "dist"
CLI = ROOT / "target/release/vms.exe"
DESKTOP = ROOT / "target/release/VMS-Desktop.exe"
FMU_NAME = "vms-quarter-0.2.0-win64.fmu"
WINDOWS_TARGET = "x86_64-pc-windows-msvc"
GPU_LICENSE_PACKAGES = {"gpu-alloc", "gpu-alloc-types", "gpu-descriptor", "gpu-descriptor-types"}
DOCS = ("README.md", "LICENSE", "docs/pilot.md", "docs/workbench.md", "docs/compute.md",
        "docs/interop.md", "docs/validation.md", "crates/vms-vehicle/MODEL.md",
        "crates/vms-gpu/README.md", "docs/preview/workbench.png", "docs/preview/gpu-sweep.png",
        "docs/preview/steer.png", "docs/benchmarks/windows-rtx4060.json",
        "docs/benchmarks/full-car-check.json", "docs/benchmarks/maneuvers-rtx4060.json",
        "docs/benchmarks/wall-rtx4060.json")
EXAMPLES = {
    "quarter": ("bump.json", "replay.json", "si.map.json", "text.map.json", "synthetic.dat",
                "mapping.schema.json", "request.schema.json"),
    "full": ("bump.json", "left.json", "right.json", "steer.json", "brake.json", "request.schema.json"),
}


def require(condition, msg):
    if not condition:
        raise ValueError(msg)


def read_licenses(files, notice_dir=ROOT / "target/vms-notices", find_missing=False):
    """Include upstream notices for the locked Windows CLI, desktop and FMI dependency tree."""
    def cargo(*args):
        return check_output(["cargo", *args, "--locked", "--offline"], cwd=ROOT)

    metadata = json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", WINDOWS_TARGET))
    tree = cargo("tree", "-p", "vms-cli", "-p", "vms-desktop", "-p", "vms-fmi2", "-e", "normal,build",
                 "--target", WINDOWS_TARGET, "--prefix", "none", "--format", "{p}").decode("utf-8")
    deps = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    index = ["Package | Upstream license | Cargo source | Upstream repository | Archived notice paths"]
    missing = []
    for pkg in metadata["packages"]:
        key = (pkg["name"], "v" + pkg["version"])
        if key not in deps:
            continue
        deps.remove(key)
        if pkg["id"] in metadata["workspace_members"]:
            continue
        folder = Path(pkg["manifest_path"]).parent
        notices = {f for f in folder.rglob("*") if f.is_file() and
                   f.name.lower().startswith(("license", "notice", "copying", "copyright"))}
        if pkg["license_file"]:
            license_file = (folder / pkg["license_file"]).resolve()
            require(license_file.is_relative_to(folder.resolve()), f"License outside crate: {key}")
            notices.add(license_file)
        if pkg["name"] == "epaint_default_fonts":
            notices.update((folder / "fonts").glob("*.txt"))
            for name in ("OFL.txt", "UFL.txt"):
                require((folder / "fonts" / name).is_file(), f"Missing bundled font license: {name}")
        paths = []
        for f in sorted(notices):
            path = f"notices/{'-'.join(key)}/{f.relative_to(folder).as_posix()}"
            files[path] = f.read_bytes()
            paths.append(path)
        needs_upstream = not paths or pkg["name"] == "epaint_default_fonts"
        if notice_dir and needs_upstream:
            supplement = notice_dir / '-'.join(key)
            if supplement.is_dir():
                originals = sorted(f for f in supplement.iterdir() if f.is_file() and
                                   f.name.lower().startswith(("license", "notice", "copying", "copyright")))
                source = supplement / "SOURCE.txt"
                require(originals and source.is_file() and source.read_text(encoding="utf-8").strip(),
                        f"Supply original license files and SOURCE.txt for {key}")
                receipt = source.read_text(encoding="utf-8").splitlines()[3:]
                checksums = {name: digest for digest, name, _ in (line.split(" | ", 2) for line in receipt)}
                for f in originals:
                    require(checksums.get(f.name) == sha256(f.read_bytes()).hexdigest(),
                            f"Upstream notice checksum differs from receipt: {f}")
                for f in (*originals, source):
                    path = f"notices/{'-'.join(key)}/upstream/{f.name}"
                    files[path] = f.read_bytes()
                    paths.append(path)
                needs_upstream = (pkg["name"] in GPU_LICENSE_PACKAGES and
                                  "LICENSE-Apache-2.0.txt" not in checksums)
        license_source = pkg["license"] or f"See {pkg['license_file']}"
        require(pkg["license"] or pkg["license_file"], f"Missing upstream license metadata for {key}")
        if needs_upstream:
            missing.append(pkg)
        index.append(f"{' '.join(key)} | {license_source} | {pkg['source']} | "
                     f"{pkg['repository'] or ''} | {', '.join(paths)}")
    require(not deps, f"Missing packages: {deps}")
    if find_missing:
        return missing
    require(not missing, "Missing original upstream notices: " + ", ".join(
        f"{pkg['name']} v{pkg['version']}" for pkg in missing))
    files["notices/dependencies.txt"] = ("\n".join([index[0], *sorted(index[1:])]) + "\n").encode("utf-8")
    sysroot = Path(check_output(["rustc", "--print", "sysroot"], text=True).strip())
    docs = sysroot / "share/doc/rust"
    files["notices/rust/COPYRIGHT-library.html"] = (docs / "COPYRIGHT-library.html").read_bytes()
    for name in ["MIT.txt", "Apache-2.0.txt", "Unicode-3.0.txt"]:
        files[f"notices/rust/licenses/{name}"] = (docs / "licenses" / name).read_bytes()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=DIST / "VMS-0.2.0-win64.zip")
    parser.add_argument("--fmu", type=Path, default=ROOT / "target" / FMU_NAME)
    parser.add_argument("--notice-dir", type=Path, default=ROOT / "target/vms-notices",
                        help="verified originals in <crate>-v<version>/ with upstream URLs in SOURCE.txt")
    args = parser.parse_args()
    require(not args.out.exists(), f"Output archive already exists: {args.out}")
    files = {"START_HERE.md": (
        "# Vehicle Motion Simulator 0.2.0 | Windows x64\n\n"
        "1. 쓰기 가능한 폴더에 압축을 모두 풀고 **VMS-Desktop.exe**를 실행하세요.\n"
        "2. 양쪽 방지턱에서 스페이스바로 재생하거나 시간을 드래그하세요. "
        "F5를 누르면 CPU로 시험하고 실행 기록을 남깁니다.\n"
        "3. 배치 시험에서 GPU를 선택하면 여러 속도와 감쇠계수를 동시에 계산합니다. "
        "결과의 열기를 눌러 선택한 조건을 CPU로 다시 계산하세요.\n\n"
        "터미널에서는 이 폴더의 PowerShell에서 "
        "`.\\vms.exe run examples/full/bump.json --json`을 실행하세요.\n\n"
        "[화면과 단축키](docs/workbench.md) / [AI와 CLI](README.md) / "
        "[연산 성능과 한계](docs/compute.md) / [1/4 차량 연동](docs/interop.md)\n"
    ).encode("utf-8")}
    for binary in (CLI, DESKTOP):
        exe = binary.read_bytes()
        header = struct.unpack_from("<I", exe, 0x3C)[0]
        require(exe[:2] == b"MZ" and exe[header:header + 6] == b"PE\0\0\x64\x86",
                f"Expected Windows x64 executable: {binary}")
        files[binary.name] = exe
    for name in DOCS:
        files[name] = (ROOT / name).read_bytes()
    for family, names in EXAMPLES.items():
        for name in names:
            path = f"examples/{family}/{name}"
            files[path] = (ROOT / path).read_bytes()
    fmu = args.fmu.read_bytes()
    with ZipFile(BytesIO(fmu)) as archive:
        require(set(archive.namelist()) == {"modelDescription.xml", "binaries/win64/vms_fmi2.dll"}
                and len(archive.namelist()) == 2, "Unexpected files inside the FMU")
        require(archive.read("modelDescription.xml") == (ROOT / "crates/vms-fmi2/modelDescription.xml").read_bytes(),
                "FMU description differs from this workspace")
        require(archive.read("binaries/win64/vms_fmi2.dll") == (ROOT / "target/release/vms_fmi2.dll").read_bytes(),
                "Rebuild the FMU after compiling the DLL")
    files["exchange/" + FMU_NAME] = fmu
    with TemporaryDirectory(prefix="vms-kit-") as work:
        case = ROOT / "examples/quarter/bump.json"

        def invoke(*parts):
            return json.loads(check_output([CLI, *parts, "--json"], cwd=work, timeout=30))

        for rev in ("1.4", "1.6"):
            name = f"quarter-{rev}.xodr"
            reply = invoke("export-road", case, "--revision", rev, "--out", name)
            files["exchange/" + name] = (Path(work) / name).read_bytes()
            require(reply["sha256"] == sha256(files["exchange/" + name]).hexdigest(), "road mismatch")
        for family, model, summary in [("quarter", "quarter-car-2@0.1.0", "summary.json"),
                                       ("full", "full-car-14@1.0.0", "full-summary.json")]:
            example = f"examples/{family}/bump.json"
            run = invoke("run", ROOT / example)
            require(run["status"] == "succeeded" and run["samples"] == 2401, f"{family} trial failed")
            name = f"{family}-bump.csv"
            reply = invoke("export", run["run_id"], "--out", name)
            data = (Path(work) / name).read_bytes()
            require(reply["signals_sha256"] == sha256(data).hexdigest(), "signal hash mismatch")
            files["sample/" + name] = data
            files["sample/" + summary] = json.dumps({
                "model": model, "case": example, "source": "VMS synthetic CPU example",
                "plan_hash": run["plan_hash"], "signals_sha256": reply["signals_sha256"],
                "summary": run["summary"],
            }, indent=2, allow_nan=False).encode("utf-8")
    read_licenses(files, args.notice_dir)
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
