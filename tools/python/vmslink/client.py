"""Call the local vms command line. Each call is one process; nothing stays resident."""
from __future__ import annotations

import csv
from dataclasses import dataclass
from hashlib import sha256
import io
import json
import math
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

_MODEL = re.compile(r"([a-z][a-z0-9]*(?:-[a-z0-9]+)*)@(\d+)\.(\d+)\.(\d+)")
_NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)


class VmsError(RuntimeError):
    """A structured refusal or failure reported by vms, or a broken response."""

    def __init__(self, code, message, *, stage="client", path=None, retryable=False, exit_code=None):
        super().__init__(f"{code}: {message}")
        self.code, self.message, self.stage = code, message, stage
        self.path, self.retryable, self.exit_code = path, retryable, exit_code


@dataclass(frozen=True, order=True)
class Model:
    """Model identity. Versions unknown to this file still parse and compare."""

    id: str
    version: tuple[int, int, int]

    @classmethod
    def parse(cls, value):
        """Accept 'id@1.2.0', {'id':..., 'version':...} or a whole case or result."""
        if isinstance(value, cls):
            return value
        if isinstance(value, dict):
            if "model" in value:
                return cls.parse(value["model"])
            value = f"{value.get('id')}@{value.get('version')}"
        found = _MODEL.fullmatch(value) if isinstance(value, str) else None
        if not found:
            raise ValueError(f"expected a model such as full-car-14@1.2.0, got {value!r}")
        return cls(found[1], tuple(int(found[i]) for i in (2, 3, 4)))

    def __str__(self):
        return f"{self.id}@{'.'.join(map(str, self.version))}"


@dataclass(frozen=True)
class Trace:
    """Verified time history. Look signals up by name; column counts differ by model."""

    run_id: str
    model: Model
    plan_hash: str
    signals_sha256: str
    columns: dict[str, list[float]]

    def __getitem__(self, name):
        return self.columns[name]

    def __len__(self):
        return len(self.columns["time_s"])


def _flags(options):
    """speed_kmh=30 becomes --speed-kmh 30, acc=True becomes --acc. None and False are left out."""
    flags = []
    for key, value in options.items():
        if value is not None and value is not False:
            flags += ["--" + key.replace("_", "-"), *([] if value is True else [value])]
    return flags


def find_vms(explicit=None):
    """Use the given file, then VMS_EXE, then the kit this folder was unpacked in."""
    name = "vms.exe" if os.name == "nt" else "vms"
    chosen = explicit or os.environ.get("VMS_EXE") or Path(__file__).resolve().parents[3] / name
    path = Path(chosen).resolve()
    if not path.is_file():
        raise FileNotFoundError(f"{path} not found. Pass the vms path or set VMS_EXE")
    return path


class VmsClient:
    def __init__(self, exe=None, runs_dir="runs", timeout_s=600.0):
        self.exe = find_vms(exe)
        self.runs_dir = Path(runs_dir).resolve()
        self.timeout_s = timeout_s

    def call(self, *args, stdin=None, timeout_s=None):
        """Run any vms command and return its JSON object. Raises VmsError otherwise."""
        command = [str(self.exe), "--json", "--runs-dir", str(self.runs_dir), *map(str, args)]
        feed = {"stdin": subprocess.DEVNULL} if stdin is None else {"input": stdin}
        try:
            done = subprocess.run(command, capture_output=True, creationflags=_NO_WINDOW,
                                  timeout=self.timeout_s if timeout_s is None else timeout_s, **feed)
        except subprocess.TimeoutExpired as e:
            raise VmsError("CLIENT_TIMEOUT", f"stopped vms after {e.timeout} s") from None
        try:
            body = json.loads(done.stdout.decode("utf-8"))
        except ValueError:
            body = None
        if not isinstance(body, dict):
            detail = done.stderr.decode("utf-8", "replace").strip()[-500:]
            raise VmsError("BAD_RESPONSE", f"expected one JSON object. {detail}", exit_code=done.returncode)
        if done.returncode or body.get("kind") == "error":
            e = body.get("error")
            e = e if isinstance(e, dict) else {}
            raise VmsError(e.get("code", "UNKNOWN"), e.get("message", "no detail"), stage=e.get("stage", "unknown"),
                           path=e.get("path"), retryable=e.get("retryable") is True, exit_code=done.returncode)
        return body

    def _case(self, command, case, *args, **options):
        if isinstance(case, dict):
            text = json.dumps(case, ensure_ascii=False, allow_nan=False)
            return self.call(command, "-", *args, stdin=text.encode("utf-8"), **options)
        return self.call(command, Path(case).resolve(), *args, **options)

    def version(self):
        return self.call("version")

    def catalog(self):
        return self.call("catalog")

    def models(self):
        """Every installed model, including ones newer than this file."""
        return [Model.parse(m) for m in self.call("models", "list")["models"]]

    def create(self, scenario, out=None, **options):
        """Return a case dict, or the creation report when out names a new file.

        Options are the long flags of `vms create`, such as speed_kmh=30.
        """
        flags = _flags(options)
        if out is not None:
            flags += ["--out", Path(out).resolve()]
        return self.call("create", "--scenario", scenario, *flags)

    def validate(self, case):
        return self._case("validate", case)

    def plan(self, case):
        return self._case("plan", case)

    def run(self, case, *, plan_hash=None, request_id=None, wait_s=0.0):
        """Run once. With a request_id, wait up to wait_s while another process owns that key.

        Only errors that vms marks retryable are repeated, always with the same
        key, so waiting never starts a second experiment.
        """
        flags = [] if plan_hash is None else ["--plan-hash", plan_hash]
        if request_id is not None:
            flags += ["--request-id", request_id]
        deadline, pause = time.monotonic() + wait_s, 0.05
        while True:
            try:
                return self._case("run", case, *flags)
            except VmsError as e:
                left = deadline - time.monotonic()
                if not e.retryable or request_id is None or left <= 0:
                    raise
            time.sleep(min(pause, left))
            pause = min(2 * pause, 1.0)

    def lab_init(self, case, out=None, **options):
        """Add traffic, sensors or a controller to a case. Needs vms 0.5.

        Return the session dict, or the creation report when out names a new
        file. Options are the long flags of `vms lab-init`, such as scene="brake", acc=True.
        """
        flags = _flags({k: Path(v).resolve() if k in ("traffic", "driver") and v is not None else v
                        for k, v in options.items()})
        if out is not None:
            flags += ["--out", Path(out).resolve()]
        return self._case("lab-init", case, *flags)

    def lab(self, session, *, check=False):
        """Run a session dict or file into a new folder. check=True only verifies, also a run folder."""
        return self._case("lab", session, *(["--check"] if check else []))

    def result(self, run_id):
        return self.call("result", run_id)

    def trace(self, run_id):
        """Export a run to a temporary file, check it against the result and read it."""
        info = self.result(run_id)
        with tempfile.TemporaryDirectory(prefix="vmslink-") as folder:
            path = Path(folder) / "signals.csv"
            self.call("export", run_id, "--out", path)
            data = path.read_bytes()
        if sha256(data).hexdigest() != info["signals_sha256"]:
            raise VmsError("INTEGRITY", "exported signals differ from the result")
        rows = csv.reader(io.StringIO(data.decode("utf-8"), newline=""))
        names = next(rows)
        table = [[float(x) for x in row] for row in rows]
        if ("time_s" not in names or len(set(names)) != len(names) or len(table) != info["samples"]
                or any(len(r) != len(names) or not all(map(math.isfinite, r)) for r in table)):
            raise VmsError("INTEGRITY", "unexpected signal table")
        return Trace(run_id, Model.parse(info), info["plan_hash"], info["signals_sha256"],
                     dict(zip(names, map(list, zip(*table)))))
