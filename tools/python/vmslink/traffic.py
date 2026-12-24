"""vms-traffic@1: recorded traffic as one CSV and one JSON file of the same name.

Right-handed world axes: x forward, y left, z up, yaw positive counterclockwise.
Positions are the center of the bottom face of the vehicle's box. SI units.
time_s counts from the start of the test and is never a wall clock.
"""
from __future__ import annotations

import csv
from dataclasses import astuple, dataclass, fields, replace
from hashlib import sha256
import io
import json
import math
from pathlib import Path
import re

FORMAT = "vms-traffic@1"
FRAME = "world_x_forward_y_left_z_up"
REFERENCE = "box_bottom_center"
KINDS = ("sedan", "suv", "hatchback", "sport", "coupe", "minivan", "pickup")
ACTOR_LIMIT, DURATION_LIMIT_US, STEP_RANGE_US = 16, 40_000_000, (10_000, 1_000_000)
CSV_LIMIT, META_LIMIT = 32 * 1024 * 1024, 1024 * 1024
META_KEYS = {"schema_version", "kind", "format", "csv", "csv_sha256", "rows", "step_us", "samples",
             "actors", "frame", "reference", "origin", "source"}
_ID = re.compile(r"[A-Za-z0-9._-]{1,64}")


class TrafficError(ValueError):
    pass


def wrap(angle):
    """Same direction in (-pi, pi]."""
    angle = math.remainder(angle, math.tau)
    return math.pi if angle == -math.pi else angle


def whole_us(seconds):
    """Whole microseconds. Tolerates only decimal and single precision rounding."""
    us = round(seconds * 1e6)
    if abs(seconds * 1e6 - us) > 1e-2:
        raise TrafficError(f"{seconds} s is not a whole number of microseconds")
    return us


@dataclass(frozen=True)
class Row:
    """One vehicle at one instant. The fields after the time are the CSV columns."""

    actor_id: str
    kind: str
    x_m: float
    y_m: float
    z_m: float
    yaw_rad: float
    world_vx_mps: float
    world_vy_mps: float
    length_m: float
    width_m: float
    height_m: float

    def check(self):
        if not _ID.fullmatch(self.actor_id):
            raise TrafficError(f"actor_id {self.actor_id!r}: use 1 to 64 letters, digits, '.', '_' or '-'")
        if self.kind not in KINDS:
            raise TrafficError(f"{self.actor_id}: kind {self.kind!r} is not one of {', '.join(KINDS)}")
        if not all(map(math.isfinite, astuple(self)[2:])):
            raise TrafficError(f"{self.actor_id}: nonfinite value")
        if not all(0 < size <= 30 for size in self.body[1:]):
            raise TrafficError(f"{self.actor_id}: size outside 0 to 30 m")

    @property
    def body(self):
        return self.kind, self.length_m, self.width_m, self.height_m


COLUMNS = ("time_s", *(f.name for f in fields(Row)))


@dataclass(frozen=True)
class Origin:
    """Where the VMS origin lies in the source's axes, after they are right-handed."""

    x_m: float = 0.0
    y_m: float = 0.0
    z_m: float = 0.0
    yaw_rad: float = 0.0

    def __post_init__(self):
        if not all(map(math.isfinite, astuple(self))):
            raise TrafficError("origin must be finite")

    def apply(self, row):
        c, s = math.cos(self.yaw_rad), math.sin(self.yaw_rad)
        dx, dy, vx, vy = row.x_m - self.x_m, row.y_m - self.y_m, row.world_vx_mps, row.world_vy_mps
        return replace(row, x_m=c * dx + s * dy, y_m=c * dy - s * dx, z_m=row.z_m - self.z_m,
                       yaw_rad=wrap(row.yaw_rad - self.yaw_rad),
                       world_vx_mps=c * vx + s * vy, world_vy_mps=c * vy - s * vx)


class Traffic:
    """Checked frames on a fixed step that starts at 0 s. frames[tick] maps actor_id to Row."""

    def __init__(self, step_us, frames, origin, source):
        self.step_us, self.origin, self.source = step_us, origin, dict(source)
        self.frames = [dict(sorted(frame.items())) for frame in frames]
        low, high = STEP_RANGE_US
        if type(step_us) is not int or not low <= step_us <= high:
            raise TrafficError(f"step_us must be a whole number from {low} to {high}")
        if len(self.frames) < 2 or self.duration_us > DURATION_LIMIT_US:
            raise TrafficError("expected at least 2 samples and at most 40 s")
        if not all(isinstance(self.source.get(k), str) for k in ("tool", "tool_version", "data_origin")):
            raise TrafficError("source needs tool, tool_version and data_origin")
        last = {}
        for tick, frame in enumerate(self.frames):
            for actor, row in frame.items():
                row.check()
                if actor in last:
                    before, old = last[actor]
                    if before != tick - 1:
                        raise TrafficError(f"{actor}: missing between ticks {before} and {tick}")
                    if old.body != row.body:
                        raise TrafficError(f"{actor}: kind or size changes at tick {tick}")
                last[actor] = tick, row
        self.actors = sorted(last)
        if not 1 <= len(self.actors) <= ACTOR_LIMIT:
            raise TrafficError(f"{len(self.actors)} vehicles; expected 1 to {ACTOR_LIMIT}. Select actors")

    @property
    def duration_us(self):
        return (len(self.frames) - 1) * self.step_us

    def check_motion(self):
        """Reject jumps that the recorded velocity cannot explain, such as teleports."""
        dt = self.step_us * 1e-6
        for tick, (old, new) in enumerate(zip(self.frames, self.frames[1:]), 1):
            for actor in old.keys() & new.keys():
                a, b = old[actor], new[actor]
                ex = b.x_m - a.x_m - dt * (a.world_vx_mps + b.world_vx_mps) / 2
                ey = b.y_m - a.y_m - dt * (a.world_vy_mps + b.world_vy_mps) / 2
                speed = max(math.hypot(r.world_vx_mps, r.world_vy_mps) for r in (a, b))
                if math.hypot(ex, ey) > 0.3 + 0.25 * speed * dt:
                    raise TrafficError(f"{actor}: jumps {math.hypot(ex, ey):.2f} m at tick {tick}")

    def at(self, time_s):
        """Replay at any recorded time. Between samples, a vehicle must exist in both."""
        position = time_s * 1e6 / self.step_us
        tick = round(position)
        if abs(position - tick) * self.step_us > 1e-3:
            tick = math.floor(position)
        if not 0 <= tick < len(self.frames) or position > len(self.frames) - 1 + 1e-6:
            raise TrafficError(f"{time_s} s is outside the recording; it is never extrapolated")
        f = max(0.0, position - tick)
        if f * self.step_us <= 1e-3:
            return dict(self.frames[tick])
        old, new = self.frames[tick], self.frames[tick + 1]
        rows = {}
        for actor, a in old.items():
            b = new.get(actor)
            if b is None:
                continue
            mixed = {name: getattr(a, name) + f * (getattr(b, name) - getattr(a, name))
                     for name in ("x_m", "y_m", "z_m", "world_vx_mps", "world_vy_mps")}
            rows[actor] = replace(a, yaw_rad=wrap(a.yaw_rad + f * wrap(b.yaw_rad - a.yaw_rad)), **mixed)
        return rows

    def write(self, path):
        """Write NAME.csv and NAME.json. Existing files are never replaced."""
        path = Path(path)
        if path.suffix != ".csv":
            raise TrafficError("the output name must end in .csv")
        text = io.StringIO(newline="")
        out = csv.writer(text, lineterminator="\n")
        out.writerow(COLUMNS)
        for tick, frame in enumerate(self.frames):
            out.writerows([tick * self.step_us / 1e6, *astuple(row)] for row in frame.values())
        data = text.getvalue().encode("utf-8")
        o = self.origin
        meta = {"schema_version": "1.0", "kind": "traffic", "format": FORMAT, "csv": path.name,
                "csv_sha256": sha256(data).hexdigest(), "rows": sum(map(len, self.frames)),
                "step_us": self.step_us, "samples": len(self.frames), "actors": len(self.actors),
                "frame": FRAME, "reference": REFERENCE,
                "origin": {"x_m": o.x_m, "y_m": o.y_m, "z_m": o.z_m, "yaw_rad": o.yaw_rad},
                "source": self.source}
        body = json.dumps(meta, ensure_ascii=False, allow_nan=False, indent=2).encode("utf-8") + b"\n"
        if len(data) > CSV_LIMIT or len(body) > META_LIMIT:
            raise TrafficError("recording too large")
        side = path.with_suffix(".json")
        for target in (path, side):
            if target.exists():
                raise FileExistsError(f"{target} already exists")
        with open(path, "xb") as stream:
            stream.write(data)
        # Written last: a CSV without its JSON is an incomplete recording.
        with open(side, "xb") as stream:
            stream.write(body)
        return meta

    @classmethod
    def read(cls, path):
        path = Path(path)
        try:
            meta = json.loads(_bounded(path.with_suffix(".json"), META_LIMIT))
            data = _bounded(path.with_suffix(".csv"), CSV_LIMIT)
            if not isinstance(meta, dict) or set(meta) != META_KEYS:
                raise TrafficError("metadata keys differ from vms-traffic@1")
            expected = ("1.0", "traffic", FORMAT, path.with_suffix(".csv").name, FRAME, REFERENCE)
            if tuple(meta[k] for k in ("schema_version", "kind", "format", "csv", "frame", "reference")) != expected:
                raise TrafficError("unsupported metadata identity")
            if sha256(data).hexdigest() != meta["csv_sha256"]:
                raise TrafficError("the CSV differs from csv_sha256")
            samples, step = meta["samples"], meta["step_us"]
            if any(type(meta[k]) is not int for k in ("samples", "step_us", "rows", "actors")):
                raise TrafficError("counts must be whole numbers")
            if step <= 0 or not 2 <= samples <= DURATION_LIMIT_US // STEP_RANGE_US[0] + 1:
                raise TrafficError("invalid step or sample count")
            frames = [{} for _ in range(samples)]
            rows = csv.reader(io.StringIO(data.decode("utf-8"), newline=""), strict=True)
            if tuple(next(rows, ())) != COLUMNS:
                raise TrafficError("unexpected columns")
            previous, count = (-1, ""), 0
            for cells in rows:
                if len(cells) != len(COLUMNS):
                    raise TrafficError(f"row {count + 2}: expected {len(COLUMNS)} cells")
                time_s = float(cells[0])
                tick = round(time_s * 1e6 / step) if math.isfinite(time_s) else -1
                if not 0 <= tick < samples or abs(time_s - tick * step / 1e6) > 1e-9:
                    raise TrafficError(f"row {count + 2}: time is off the grid")
                row = Row(cells[1], cells[2], *map(float, cells[3:]))
                if (tick, row.actor_id) <= previous:
                    raise TrafficError(f"row {count + 2}: order or duplicate")
                previous = tick, row.actor_id
                frames[tick][row.actor_id] = row
                count += 1
            traffic = cls(step, frames, Origin(**meta["origin"]), meta["source"])
        except TrafficError:
            raise
        except (ValueError, TypeError, csv.Error) as e:
            raise TrafficError(f"invalid recording: {e}") from e
        if (count, len(traffic.actors)) != (meta["rows"], meta["actors"]):
            raise TrafficError("row or vehicle count differs from the metadata")
        return traffic


def _bounded(path, limit):
    with open(path, "rb") as stream:
        data = stream.read(limit + 1)
    if len(data) > limit:
        raise TrafficError(f"{path.name} exceeds {limit} bytes")
    return data


class Recorder:
    """Shared by the adapters: choose vehicles, name their kind, move them to VMS axes."""

    def __init__(self, step_us, origin=Origin(), kinds=None, default_kind=None, only=(), exclude=()):
        self.step_us, self.origin = step_us, origin
        self.kinds, self.default_kind = dict(kinds or {}), default_kind
        self.only, self.exclude = set(only), set(exclude)
        self.frames, self.used = [], {}
        for kind in (*self.kinds.values(), *([default_kind] if default_kind else [])):
            if kind not in KINDS:
                raise TrafficError(f"kind {kind!r} is not one of {', '.join(KINDS)}")

    def wants(self, actor):
        return actor not in self.exclude and (not self.only or actor in self.only)

    def kind(self, source_type):
        """Kinds are declared by the user, never guessed from a name or a size."""
        kind = self.kinds.get(source_type, self.default_kind)
        if kind is None:
            raise TrafficError(f"type {source_type!r} has no kind. Add --kind {source_type}=sedan or --default-kind")
        self.used[source_type] = kind
        return kind

    def add(self, rows):
        self.frames.append({row.actor_id: self.origin.apply(row) for row in rows})

    def finish(self, source):
        traffic = Traffic(self.step_us, self.frames, self.origin, {**source, "kinds": self.used})
        missing = self.only - set(traffic.actors)
        if missing:
            raise TrafficError(f"selected vehicles never appeared: {', '.join(sorted(missing))}")
        traffic.check_motion()
        return traffic
