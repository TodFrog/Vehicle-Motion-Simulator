"""Rehydrate missing crate notices from the Cargo package's pinned GitHub revision."""
import argparse
from functools import cache
from hashlib import sha256
import json
from pathlib import Path, PurePosixPath
from urllib.parse import quote, urlsplit
from urllib.request import Request, urlopen

from common import ROOT, require
from package_windows import GPU_LICENSE_PACKAGES, read_licenses


@cache
def get(url):
    request = Request(url, headers={"User-Agent": "VehicleMotionSim-notice-fetcher"})
    with urlopen(request, timeout=30) as response:
        return response.read()


def fetch(package, out):
    name, version = package["name"], package["version"]
    directory = Path(package["manifest_path"]).parent
    vcs = json.loads((directory / ".cargo_vcs_info.json").read_bytes())
    commit = vcs["git"]["sha1"]
    repo = urlsplit(package["repository"])
    require(repo.scheme == "https" and repo.hostname == "github.com", f"Unexpected repository for {name}")
    slug = "/".join(repo.path.strip("/").split("/")[:2]).removesuffix(".git")
    api = f"https://api.github.com/repos/{slug}/git/trees/{commit}?recursive=1"
    tree = json.loads(get(api))
    require(not tree["truncated"], f"Truncated upstream tree for {name}")
    package_path = PurePosixPath(vcs.get("path_in_vcs", name))
    parents = {package_path, *package_path.parents, PurePosixPath(".")}
    license_paths = []
    for entry in tree["tree"]:
        path = PurePosixPath(entry["path"])
        license_folder = path.parent.name.lower() in ("license", "licenses") and path.parent.parent in parents
        if (entry["type"] == "blob" and entry["mode"] == "100644" and (path.parent in parents or license_folder)
                and path.name.lower().startswith(("license", "notice", "copying", "copyright"))):
            license_paths.append(path)
    originals = {}
    receipt = [f"Cargo package: {name} v{version}", f"Commit: {commit}", "SHA256 | Local file | Source URL"]
    if name == "hexf-parse" and version == "0.2.1" and package["license"] == "CC0-1.0" and not license_paths:
        # The exact revision declares CC0-1.0 in its manifest, with no separate license file.
        url = f"https://raw.githubusercontent.com/{slug}/{commit}/Cargo.toml"
        manifest = get(url)
        require(b'license = "CC0-1.0"' in manifest, "hexf-parse revision does not declare CC0-1.0")
        originals["NOTICE-Cargo.toml"] = manifest
        receipt.append(f"{sha256(manifest).hexdigest()} | NOTICE-Cargo.toml | {url}")
        url = "https://creativecommons.org/publicdomain/zero/1.0/legalcode.txt"
        originals["LICENSE-CC0-1.0.txt"] = get(url)
        receipt.append(f"{sha256(originals['LICENSE-CC0-1.0.txt']).hexdigest()} | LICENSE-CC0-1.0.txt | {url}")
    else:
        require(license_paths, f"No original notices at revision {commit} for {name}")
    for path in sorted(license_paths):
        url = f"https://raw.githubusercontent.com/{slug}/{commit}/{quote(path.as_posix())}"
        filename = path.name if path.parent == PurePosixPath(".") else path.name + "-" + "-".join(path.parent.parts)
        content = get(url)
        originals[filename] = content
        receipt.append(f"{sha256(content).hexdigest()} | {filename} | {url}")
    if name in GPU_LICENSE_PACKAGES and "COPYING" in originals:
        # COPYING offers a choice and links to the full Apache-2.0 terms, absent from these revisions.
        require(b"apache.org/licenses/LICENSE-2.0" in originals["COPYING"], f"Unexpected COPYING terms for {name}")
        url = "https://www.apache.org/licenses/LICENSE-2.0.txt"
        originals["LICENSE-Apache-2.0.txt"] = get(url)
        receipt.append(f"{sha256(originals['LICENSE-Apache-2.0.txt']).hexdigest()} | LICENSE-Apache-2.0.txt | {url}")
    destination = out / f"{name}-v{version}"
    destination.mkdir(parents=True, exist_ok=True)
    for filename, content in originals.items():
        (destination / filename).write_bytes(content)
    (destination / "SOURCE.txt").write_bytes(("\n".join(receipt) + "\n").encode("utf-8"))
    print(f"{name} v{version}: {', '.join(originals)}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=ROOT / "target/vms-notices")
    args = parser.parse_args()
    packages = read_licenses({}, args.out, find_missing=True)
    failures = []
    for package in packages:
        try:
            fetch(package, args.out)
        except (OSError, ValueError, KeyError) as error:
            failures.append(f"{package['name']}: {error}")
    require(not failures, "\n".join(failures))


if __name__ == "__main__":
    main()
