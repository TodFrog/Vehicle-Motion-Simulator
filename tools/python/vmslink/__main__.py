"""python -m vmslink check | sumo-net | sumo | carla. One JSON object on stdout."""
import argparse
import json
import math
import sys

from . import carla, sumo
from .traffic import KINDS, Origin, Traffic


def _pair(text):
    name, mark, kind = text.rpartition("=")
    if not mark or not name:
        raise argparse.ArgumentTypeError("expected TYPE=KIND")
    return name, kind


def _origin(text):
    try:
        x, y, z, yaw = map(float, text.split(","))
        return Origin(x, y, z, math.radians(yaw))
    except ValueError:
        raise argparse.ArgumentTypeError("expected X,Y,Z,YAW_DEG") from None


def parser():
    top = argparse.ArgumentParser(prog="vmslink", description="Recorded traffic for VMS, vms-traffic@1")
    commands = top.add_subparsers(dest="command", required=True)
    check = commands.add_parser("check", help="verify a recording")
    check.add_argument("file")
    net = commands.add_parser("sumo-net", help="build a SUMO network from plain node and edge files")
    net.add_argument("--nodes", required=True)
    net.add_argument("--edges", required=True)
    net.add_argument("--out", required=True)
    net.add_argument("--netconvert", help="netconvert program")
    shared = argparse.ArgumentParser(add_help=False)
    shared.add_argument("--out", required=True, help="new .csv file; the .json is written next to it")
    shared.add_argument("--duration-s", type=float, required=True)
    shared.add_argument("--origin", type=_origin, default=Origin(), metavar="X,Y,Z,YAW_DEG",
                        help="VMS origin in right-handed source axes. Write --origin=-1,2,0,90")
    shared.add_argument("--kind", type=_pair, action="append", default=[], metavar="TYPE=KIND",
                        help=f"source type to one of {', '.join(KINDS)}")
    shared.add_argument("--default-kind", choices=KINDS)
    shared.add_argument("--only", action="append", default=[], metavar="ACTOR_ID")
    shared.add_argument("--exclude", action="append", default=[], metavar="ACTOR_ID")
    run = commands.add_parser("sumo", parents=[shared], help="start SUMO, record it and stop it")
    run.add_argument("--net", required=True)
    run.add_argument("--routes", required=True)
    run.add_argument("--start-s", type=float, default=0.0)
    run.add_argument("--step-s", type=float, default=0.1)
    run.add_argument("--seed", type=int, default=42)
    run.add_argument("--sumo", help="sumo program without a window")
    watch = commands.add_parser("carla", parents=[shared], help="observe a running local CARLA world")
    watch.add_argument("--host", required=True)
    watch.add_argument("--port", type=int, required=True)
    return top


def execute(a):
    if a.command == "check":
        t = Traffic.read(a.file)
        return {"status": "valid", "samples": len(t.frames), "step_us": t.step_us, "actors": t.actors}
    if a.command == "sumo-net":
        return {"status": "created", "file": str(sumo.build_net(a.nodes, a.edges, a.out, a.netconvert))}
    options = {"duration_s": a.duration_s, "origin": a.origin, "kinds": dict(a.kind),
               "default_kind": a.default_kind, "only": a.only, "exclude": a.exclude}
    if a.command == "sumo":
        traffic = sumo.record(a.net, a.routes, start_s=a.start_s, step_s=a.step_s, seed=a.seed,
                              binary=a.sumo, **options)
    else:
        traffic = carla.record(a.host, a.port, **options)
    return {"status": "recorded", "file": a.out, "metadata": traffic.write(a.out)}


def main(argv=None):
    a = parser().parse_args(argv)
    try:
        body, code = execute(a), 0
    except Exception as e:  # the optional libraries raise their own types
        body, code = {"status": "failed", "error": {"type": type(e).__name__, "message": str(e)}}, 2
    print(json.dumps(body, ensure_ascii=False))
    return code


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.exit(main())
