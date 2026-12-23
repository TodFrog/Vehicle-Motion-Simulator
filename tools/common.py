"""What the tools of this repository share.

Scripts that ship in the kit cannot import this file: check_dynamics.py,
check_fmu.py, check_lateral.py, check_road.py, fit_damper.py and fit_tire.py.
"""
from hashlib import file_digest
from pathlib import Path
import tomllib

ROOT = Path(__file__).resolve().parents[1]
CLI = ROOT / "target/release/vms.exe"
DESKTOP = ROOT / "target/release/VMS-Desktop.exe"
# Of every crate in the workspace.
VERSION = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def digest(path):
    with path.open("rb") as data:
        return file_digest(data, "sha256").hexdigest()
