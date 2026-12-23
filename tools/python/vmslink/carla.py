"""Observe vehicles in a CARLA world that somebody else runs. Read only.

This module never spawns, controls, ticks or changes a setting. Another client
has to advance the world. Needs the optional carla package matching the server.
Its older wheels need Python 3.7, so this module, traffic and __main__ stay valid there.
"""
from __future__ import annotations

import ipaddress
import math
import queue

from .traffic import Origin, Recorder, Row, TrafficError, whole_us, wrap


def convert(actor_id, kind, transform, velocity, box):
    """CARLA is left-handed: x forward, y right, z up, yaw clockwise in degrees."""
    yaw = math.radians(transform.rotation.yaw)
    c, s = math.cos(yaw), math.sin(yaw)
    place, offset, half = transform.location, box.location, box.extent
    return Row(actor_id, kind,
               place.x + c * offset.x - s * offset.y,
               -(place.y + s * offset.x + c * offset.y),
               place.z + offset.z - half.z,
               wrap(-yaw), velocity.x, -velocity.y, 2 * half.x, 2 * half.y, 2 * half.z)


def _loopback(host):
    try:
        return host == "localhost" or ipaddress.ip_address(host).is_loopback
    except ValueError:
        return False


def record(host, port, *, duration_s, origin=Origin(), timeout_s=10.0, module=None, **choices):
    """Return Traffic seen from the next tick on. host and port have no default.

    choices: kinds, default_kind, only, exclude. module replaces the carla package in tests.
    """
    if not _loopback(host):
        raise TrafficError("only a CARLA server on this computer is allowed, such as 127.0.0.1")
    if module is None:
        import carla as module
    client = module.Client(host, port)
    client.set_timeout(timeout_s)
    world = client.get_world()
    settings = world.get_settings()
    if not settings.synchronous_mode or not settings.fixed_delta_seconds:
        raise TrafficError("the world must already run in synchronous mode with fixed_delta_seconds")
    step_us, duration_us = whole_us(settings.fixed_delta_seconds), whole_us(duration_s)
    recorder = Recorder(step_us, origin, **choices)
    if duration_us <= 0 or duration_us % step_us:
        raise TrafficError(f"the duration must be a positive multiple of {step_us} us")

    # Snapshots queue up while a new vehicle is looked up, so none is lost.
    arrived = queue.Queue()
    listener = world.on_tick(arrived.put)
    try:
        _collect(world, arrived, recorder, step_us, duration_us // step_us + 1, timeout_s)
    finally:
        world.remove_on_tick(listener)
    return recorder.finish({"tool": "carla", "tool_version": client.get_server_version(),
                            "data_origin": "synthetic", "map": world.get_map().name.rsplit("/", 1)[-1]})


def _collect(world, arrived, recorder, step_us, count, timeout_s):
    known, previous = {}, None
    for _ in range(count):
        try:
            snapshot = arrived.get(timeout=timeout_s)
        except queue.Empty:
            raise TrafficError(f"no tick for {timeout_s} s. Another client has to advance the world") from None
        if previous is not None:
            if snapshot.frame != previous.frame + 1:
                raise TrafficError(f"missed frames {previous.frame + 1} to {snapshot.frame - 1}")
            elapsed = snapshot.timestamp.elapsed_seconds - previous.timestamp.elapsed_seconds
            if abs(elapsed * 1e6 - step_us) > 1:
                raise TrafficError("the server changed its step during the recording")
        previous = snapshot
        present = {state.id: state for state in snapshot}
        new = [i for i in present if i not in known]
        if new:
            for actor in world.get_actors(new):
                known[actor.id] = None
                name = f"carla-{actor.id}"
                if actor.type_id.startswith("vehicle.") and recorder.wants(name):
                    known[actor.id] = name, recorder.kind(actor.type_id), actor.bounding_box
        recorder.add(convert(*known[i][:2], state.get_transform(), state.get_velocity(), known[i][2])
                     for i, state in present.items() if known.get(i))
