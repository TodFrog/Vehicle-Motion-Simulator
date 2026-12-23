"""Record traffic from a SUMO process that this module starts and stops itself.

It never connects to a SUMO that is already running and sends no vehicle command.
Needs the optional packages eclipse-sumo and traci, which VMS does not ship.
"""
from __future__ import annotations

import contextlib
import math
import os
from pathlib import Path
import subprocess
import sys

from .traffic import Origin, Recorder, Row, TrafficError, whole_us, wrap


def find_binary(name, explicit=None):
    """Use the given file, then SUMO_HOME, then the installed eclipse-sumo package."""
    if explicit:
        path = Path(explicit)
    else:
        home = os.environ.get("SUMO_HOME")
        if not home:
            try:
                import sumo
            except ImportError:
                raise FileNotFoundError("SUMO not found. Install eclipse-sumo or set SUMO_HOME") from None
            home = sumo.SUMO_HOME
        path = Path(home) / "bin" / (name + (".exe" if os.name == "nt" else ""))
    if not path.is_file():
        raise FileNotFoundError(f"{path} not found")
    return str(path.resolve())


def build_net(nodes, edges, out, binary=None):
    """Turn plain node and edge files into a new SUMO network."""
    out = Path(out).resolve()
    if out.exists():
        raise FileExistsError(f"{out} already exists")
    done = subprocess.run([find_binary("netconvert", binary), "--node-files", str(Path(nodes).resolve()),
                           "--edge-files", str(Path(edges).resolve()), "--output-file", str(out),
                           "--xml-validation", "never"],
                          capture_output=True, text=True, errors="replace", timeout=120)
    if done.returncode or not out.is_file():
        raise RuntimeError(f"netconvert failed: {done.stderr.strip()[-500:]}")
    return out


def center(front, sumo_angle_deg, length_m):
    """SUMO gives the front bumper and a compass angle: 0 is north, clockwise."""
    yaw = wrap(math.radians(90.0 - sumo_angle_deg))
    return (front[0] - length_m / 2 * math.cos(yaw), front[1] - length_m / 2 * math.sin(yaw), front[2], yaw)


def record(net, routes, *, duration_s, step_s=0.1, start_s=0.0, origin=Origin(), seed=42,
           lane_change_s=3.0, binary=None, **choices):
    """Run SUMO and return Traffic. choices: kinds, default_kind, only, exclude."""
    import traci

    step_us, start_us, duration_us = map(whole_us, (step_s, start_s, duration_s))
    recorder = Recorder(step_us, origin, **choices)
    if step_us <= 0 or start_us < 0 or duration_us <= 0 or start_us % step_us or duration_us % step_us:
        raise TrafficError("start and duration must be multiples of a positive step")
    if step_us % 1000:
        raise TrafficError("SUMO steps are whole milliseconds")
    first, count = start_us // step_us, duration_us // step_us + 1
    command = [find_binary("sumo", binary), "--net-file", str(Path(net).resolve()),
               "--route-files", str(Path(routes).resolve()), "--begin", "0",
               "--step-length", str(step_us / 1e6), "--seed", str(seed),
               "--lanechange.duration", str(lane_change_s), "--time-to-teleport", "-1",
               "--xml-validation", "never", "--xml-validation.net", "never",
               "--no-step-log", "true", "--duration-log.disable", "true"]
    label = f"vmslink-{os.getpid()}-{id(recorder)}"
    # traci and sumo print progress, which would corrupt JSON on our stdout.
    with contextlib.redirect_stdout(sys.stderr):
        traci.start(command, label=label, numRetries=20, stdout=subprocess.DEVNULL)
    link = traci.getConnection(label)
    try:
        version = link.getVersion()[1]
        known = {}
        for index in range(first + count):
            # The state after this step belongs to index * step, as in SUMO's own
            # FCD output, although getTime() already reports the following step.
            link.simulationStep()
            known, rows = _states(link, recorder, known, step_us * 1e-6)
            if index >= first:
                recorder.add(rows)
    finally:
        with contextlib.redirect_stdout(sys.stderr):
            link.close()
    return recorder.finish({"tool": "sumo", "tool_version": version, "data_origin": "synthetic",
                            "start_s": start_us / 1e6, "seed": seed, "lane_change_s": lane_change_s,
                            "net": Path(net).name, "routes": Path(routes).name})


def _states(link, recorder, known, dt):
    vehicle, now, rows = link.vehicle, {}, []
    jumped = [a for a in link.simulation.getStartingTeleportIDList() if recorder.wants(a)]
    if jumped:
        raise TrafficError(f"SUMO teleported {', '.join(jumped)}. Fix the scenario or exclude them")
    for actor in vehicle.getIDList():
        if not recorder.wants(actor):
            continue
        if actor in known:
            body = known[actor][0]
        else:
            body = (recorder.kind(vehicle.getTypeID(actor)), vehicle.getLength(actor),
                    vehicle.getWidth(actor), vehicle.getHeight(actor))
        x, y, z, yaw = center(vehicle.getPosition3D(actor), vehicle.getAngle(actor), body[1])
        speed = vehicle.getSpeed(actor)
        if actor in known:
            # getSpeed runs along the lane, not along the tilted body during a lane
            # change. The motion of the center covers lane changes and bends.
            _, old_x, old_y = known[actor]
            vx, vy = (x - old_x) / dt, (y - old_y) / dt
            expected = math.hypot(speed, vehicle.getLateralSpeed(actor))
            if abs(math.hypot(vx, vy) - expected) * dt > 0.3 + 0.25 * expected * dt:
                raise TrafficError(f"{actor}: SUMO moved it by {math.hypot(vx, vy) * dt:.2f} m in one step")
        else:
            vx, vy = speed * math.cos(yaw), speed * math.sin(yaw)
        now[actor] = body, x, y
        rows.append(Row(actor, body[0], x, y, z, yaw, vx, vy, *body[1:]))
    return now, rows
