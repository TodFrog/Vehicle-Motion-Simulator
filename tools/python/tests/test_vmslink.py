"""python -m unittest discover -s tools/python/tests

Real VMS tests need VMS_EXE. Real SUMO tests need eclipse-sumo and traci.
CARLA is tested against a stub of the documented API only, never a server.
"""
from dataclasses import replace
from hashlib import sha256
import importlib.util
import json
import math
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
from types import SimpleNamespace as NS
import unittest
from unittest import mock
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
sys.path[:0] = [str(ROOT), str(ROOT / "examples")]
from vmslink import Model, Row, Traffic, TrafficError, VmsClient, VmsError, carla, sumo  # noqa: E402
from vmslink.traffic import COLUMNS, Origin, Recorder  # noqa: E402
import lead_gap  # noqa: E402

SOURCE = {"tool": "test", "tool_version": "1", "data_origin": "synthetic"}
CAR = Row("a", "sedan", 10.0, 0.0, 0.0, 0.0, 8.0, 0.0, 4.7, 1.8, 1.5)
HAS_SUMO = all(importlib.util.find_spec(m) for m in ("sumo", "traci"))


class Folder(unittest.TestCase):
    def setUp(self):
        holder = tempfile.TemporaryDirectory(prefix="vmslink-test-", ignore_cleanup_errors=True)
        self.addCleanup(holder.cleanup)
        self.dir = Path(holder.name)


def drive(ticks=3, step_us=100_000, **change):
    row = replace(CAR, **change)
    dt = step_us * 1e-6
    return Traffic(step_us, [{row.actor_id: replace(row, x_m=row.x_m + row.world_vx_mps * dt * k,
                                                    y_m=row.y_m + row.world_vy_mps * dt * k)}
                             for k in range(ticks)], Origin(), SOURCE)


class ModelNames(unittest.TestCase):
    def test_known_future_and_nested(self):
        for value in ("full-car-14@1.10.0", {"id": "full-car-14", "version": "1.10.0"},
                      {"case_id": "x", "model": {"id": "full-car-14", "version": "1.10.0"}},
                      {"model": "full-car-14@1.10.0"}):
            self.assertEqual(Model.parse(value), Model("full-car-14", (1, 10, 0)))
        self.assertGreater(Model.parse("full-car-14@1.10.0"), Model.parse("full-car-14@1.9.0"))
        self.assertEqual(str(Model.parse("quarter-car-2@0.1.0")), "quarter-car-2@0.1.0")

    def test_malformed(self):
        for value in ("", "full-car-14", "full-car-14@1.2", "a@b@1.2.0", "full-car-14@1.2.0 ", None, 3, {}, {"id": "a"}):
            with self.subTest(value=value), self.assertRaises(ValueError):
                Model.parse(value)


class Contract(Folder):
    def test_round_trip_and_exact_keys(self):
        path = self.dir / "t.csv"
        meta = drive().write(path)
        self.assertEqual(path.read_bytes().split(b"\n")[0].decode(), ",".join(COLUMNS))
        self.assertEqual(meta["csv_sha256"], sha256(path.read_bytes()).hexdigest())
        self.assertEqual(json.loads(path.with_suffix(".json").read_text("utf-8")), meta)
        self.assertEqual(Traffic.read(path).frames, drive().frames)
        with self.assertRaises(FileExistsError):
            drive().write(path)

    def damage(self, edit_csv=None, **meta_change):
        path = self.dir / f"d{len(list(self.dir.iterdir()))}.csv"
        meta = drive().write(path)
        if edit_csv:
            path.write_bytes(edit_csv(path.read_bytes()))
            meta["csv_sha256"] = sha256(path.read_bytes()).hexdigest()
        path.with_suffix(".json").write_text(json.dumps(meta | meta_change), "utf-8")
        with self.assertRaises(TrafficError):
            Traffic.read(path)

    def test_damaged_files(self):
        self.damage(csv_sha256="0" * 64)
        self.damage(rows=9)
        self.damage(samples=2)
        self.damage(actors=2)
        self.damage(extra=1)
        self.damage(reference="center_of_gravity")
        self.damage(origin={"x_m": float("nan"), "y_m": 0, "z_m": 0, "yaw_rad": 0})
        self.damage(lambda b: b.replace(b"\n0.1,", b"\n0.1005,"))
        self.damage(lambda b: b.replace(b"\n0.1,", b"\nnan,"))
        self.damage(lambda b: b.replace(b"sedan", b"truck"))
        self.damage(lambda b: b"".join([(p := b.splitlines(True))[0], p[2], p[1], p[3]]))
        self.damage(lambda b: b.replace(b"y_m,z_m", b"z_m,y_m", 1))

    def test_limits(self):
        with self.assertRaisesRegex(TrafficError, "missing between"):
            Traffic(100_000, [{"a": CAR}, {}, {"a": CAR}], Origin(), SOURCE)
        with self.assertRaisesRegex(TrafficError, "changes"):
            Traffic(100_000, [{"a": CAR}, {"a": replace(CAR, length_m=5.0)}], Origin(), SOURCE)
        crowd = {f"v{i:02}": replace(CAR, actor_id=f"v{i:02}") for i in range(17)}
        with self.assertRaisesRegex(TrafficError, "17 vehicles"):
            Traffic(100_000, [crowd, crowd], Origin(), SOURCE)
        self.assertEqual(drive(401).duration_us, 40_000_000)
        with self.assertRaises(TrafficError):
            drive(402)
        for bad in ("", "a b", "x" * 65, "차"):
            with self.assertRaises(TrafficError):
                drive(actor_id=bad)
        # An empty instant is valid: nobody is visible.
        Traffic(100_000, [{}, {"a": CAR}, {}], Origin(), SOURCE)

    def test_origin_moves_position_velocity_and_yaw(self):
        # A car 5 m north of an origin that faces north is straight ahead.
        row = Origin(100, 50, 1, math.pi / 2).apply(replace(
            CAR, x_m=100, y_m=55, z_m=1, yaw_rad=math.pi, world_vx_mps=-3, world_vy_mps=2))
        for got, want in zip((row.x_m, row.y_m, row.z_m, row.yaw_rad, row.world_vx_mps, row.world_vy_mps),
                             (5, 0, 0, math.pi / 2, 2, 3)):
            self.assertAlmostEqual(got, want)

    def test_replay(self):
        t = Traffic(100_000, [{"a": replace(CAR, yaw_rad=math.radians(179)), "b": replace(CAR, actor_id="b")},
                              {"a": replace(CAR, x_m=11, yaw_rad=math.radians(-179))}], Origin(), SOURCE)
        middle = t.at(0.05)
        self.assertEqual(set(middle), {"a"})
        self.assertAlmostEqual(middle["a"].x_m, 10.5)
        self.assertAlmostEqual(abs(middle["a"].yaw_rad), math.pi)
        self.assertEqual(set(t.at(0.0)), {"a", "b"})
        self.assertEqual(t.at(0.1)["a"].x_m, 11)
        self.assertEqual(drive(4).at(0.3), drive(4).frames[3])
        for outside in (-0.01, 0.11, math.inf, math.nan):
            with self.subTest(outside), self.assertRaises((TrafficError, ValueError, OverflowError)):
                t.at(outside)

    def test_jump_and_undeclared_kind(self):
        t = drive()
        t.frames[2]["a"] = replace(t.frames[2]["a"], y_m=3.2)
        with self.assertRaisesRegex(TrafficError, "jumps"):
            t.check_motion()
        with self.assertRaisesRegex(TrafficError, "has no kind"):
            Recorder(100_000).kind("DEFAULT_VEHTYPE")


def carla_stub(frames=(5, 6, 7), sync=True, elapsed=0.05):
    """Only the calls the adapter may use exist here, so any command raises AttributeError."""
    v = lambda x, y, z: NS(x=x, y=y, z=z)
    box = NS(location=v(0.5, 0.0, 0.8), extent=v(2.0, 0.9, 0.75))
    actors = [NS(id=7, type_id="vehicle.test.car", bounding_box=box),
              NS(id=8, type_id="vehicle.test.hero", bounding_box=box), NS(id=9, type_id="walker.x")]

    def snapshot(frame):
        # Facing +y, which is to the right in CARLA, at 10 m/s.
        states = [NS(id=a.id, get_transform=lambda: NS(location=v(20.0, 3.0 + 0.5 * (frame - 5), 0.1), rotation=NS(yaw=90.0)),
                     get_velocity=lambda: v(0.0, 10.0, 0.0)) for a in actors]

        class Snapshot(list):
            pass
        s = Snapshot(states)
        s.frame, s.timestamp = frame, NS(elapsed_seconds=100 + elapsed * frame)
        return s

    world = NS(get_settings=lambda: NS(synchronous_mode=sync, fixed_delta_seconds=0.05000000074505806),
               on_tick=lambda put: [put(snapshot(f)) for f in frames] and 1, remove_on_tick=lambda i: None,
               get_map=lambda: NS(name="Carla/Maps/Stub"),
               get_actors=lambda ids: [a for a in actors if a.id in ids])
    client = NS(set_timeout=lambda s: None, get_world=lambda: world, get_server_version=lambda: "stub")
    return NS(Client=mock.Mock(return_value=client))


class CarlaStub(unittest.TestCase):
    def record(self, module, host="127.0.0.1"):
        return carla.record(host, 2000, duration_s=0.1, module=module, kinds={"vehicle.test.car": "sedan"},
                            exclude=["carla-8"])

    def test_left_to_right_handed(self):
        t = self.record(carla_stub())
        self.assertEqual((t.actors, t.step_us, len(t.frames)), (["carla-7"], 50_000, 3))
        row = t.frames[0]["carla-7"]
        # The box center lies 0.5 m further along the car, toward CARLA +y.
        for got, want in zip((row.x_m, row.y_m, row.z_m, row.yaw_rad, row.world_vx_mps, row.world_vy_mps,
                              row.length_m, row.width_m, row.height_m),
                             (20, -3.5, 0.15, -math.pi / 2, 0, -10, 4, 1.8, 1.5)):
            self.assertAlmostEqual(got, want)

    def test_refusals(self):
        for host in ("192.168.0.2", "example.com", "0.0.0.0", ""):
            module = carla_stub()
            with self.subTest(host), self.assertRaisesRegex(TrafficError, "this computer"):
                self.record(module, host)
            module.Client.assert_not_called()
        for module, text in ((carla_stub(sync=False), "synchronous"), (carla_stub(frames=(5, 7, 8)), "missed"),
                             (carla_stub(elapsed=0.04), "changed its step")):
            with self.subTest(text), self.assertRaisesRegex(TrafficError, text):
                self.record(module)


@unittest.skipUnless(HAS_SUMO, "eclipse-sumo and traci are not installed")
class RealSumo(Folder):
    KINDS = {"lead_car": "sedan", "tall_car": "suv", "work_truck": "pickup"}

    def setUp(self):
        super().setUp()
        plain = ROOT / "examples/sumo"
        self.routes = plain / "traffic.rou.xml"
        self.net = sumo.build_net(plain / "road.nod.xml", plain / "road.edg.xml", self.dir / "road.net.xml")

    def record(self, **options):
        return sumo.record(self.net, self.routes, **{"duration_s": 6, "kinds": self.KINDS} | options)

    def test_matches_the_file_sumo_writes_itself(self):
        fcd = self.dir / "fcd.xml"
        subprocess.run([sumo.find_binary("sumo"), "-n", self.net, "-r", self.routes, "--step-length", "0.1",
                        "--begin", "0", "--end", "10", "--seed", "42", "--lanechange.duration", "3.0",
                        "--time-to-teleport", "-1", "--fcd-output", fcd, "--precision", "6",
                        "--xml-validation", "never", "--no-step-log", "true"], check=True, capture_output=True)
        t, compared = self.record(duration_s=9), 0
        for node in ET.parse(fcd).iter("timestep"):
            tick = round(float(node.get("time")) * 10)
            if tick >= len(t.frames):
                continue
            self.assertEqual({v.get("id") for v in node}, set(t.frames[tick]))
            for v in node:
                row = t.frames[tick][v.get("id")]
                # Back to SUMO's front bumper and compass angle.
                self.assertAlmostEqual(row.x_m + row.length_m / 2 * math.cos(row.yaw_rad), float(v.get("x")), 4)
                self.assertAlmostEqual(row.y_m + row.length_m / 2 * math.sin(row.yaw_rad), float(v.get("y")), 4)
                self.assertAlmostEqual(math.remainder(90 - math.degrees(row.yaw_rad) - float(v.get("angle")), 360), 0, 4)
                compared += 1
        self.assertGreater(compared, 300)
        lateral = [f["passing"].world_vy_mps for f in t.frames]
        self.assertLess(min(lateral), -0.5)  # the lane change to the right is really in the data

    def test_window_repeat_and_files(self):
        whole, again, late = self.record(), self.record(), self.record(start_s=2, duration_s=4)
        self.assertEqual(whole.frames, again.frames)
        self.assertNotIn("late", whole.frames[19])
        for a, b in zip(whole.frames[20:], late.frames, strict=True):
            self.assertEqual(a.keys(), b.keys())
            self.assertTrue(all(abs(a[k].x_m - b[k].x_m) < 1e-9 for k in a))
        whole.write(self.dir / "lead.csv")
        self.assertEqual(Traffic.read(self.dir / "lead.csv").frames, whole.frames)

    def test_undeclared_type_and_missing_selection(self):
        with self.assertRaisesRegex(TrafficError, "has no kind"):
            self.record(kinds={})
        with self.assertRaisesRegex(TrafficError, "never appeared"):
            self.record(only=["lead", "ghost"])


@unittest.skipUnless(os.environ.get("VMS_EXE"), "set VMS_EXE to a vms program")
class RealVms(Folder):
    def setUp(self):
        super().setUp()
        self.vms = VmsClient(runs_dir=self.dir / "runs 결과")

    def test_whole_path(self):
        out = self.dir / "시험 case.json"
        made = self.vms.create("lane-single", out, vehicle="suv", ride="firm", speed_kmh=60, duration_s=1)
        case = json.loads(out.read_text("utf-8"))
        self.assertEqual(self.vms.validate(out)["status"], "valid")
        plan = self.vms.plan(case)
        self.assertEqual(plan["plan_hash"], made["plan_hash"])
        self.assertIn(Model.parse(case), self.vms.models())
        done = self.vms.run(out, plan_hash=plan["plan_hash"])
        self.assertEqual(self.vms.result(done["run_id"])["summary"], done["summary"])
        trace = self.vms.trace(done["run_id"])
        self.assertEqual((len(trace), trace.model), (1001, Model.parse(case)))
        self.assertAlmostEqual(trace["vx_mps"][0], 60 / 3.6)
        peak = max(map(abs, trace["body_az_mps2"]))
        self.assertEqual(peak, done["summary"]["peak_az_mps2"])

    def test_structured_errors(self):
        for call, code, exit_code in (
                (lambda: self.vms.create("no-such-test"), "UNKNOWN_SCENARIO", 2),
                (lambda: self.vms.run(self.vms.create("bump-both"), plan_hash="0" * 64), "PLAN_CHANGED", 3),
                (lambda: self.vms.result("run-0"), "NO_COMPLETE_RUN", 3)):
            with self.subTest(code), self.assertRaises(VmsError) as caught:
                call()
            self.assertEqual((caught.exception.code, caught.exception.exit_code, caught.exception.retryable),
                             (code, exit_code, False))

    @unittest.skipUnless(os.name == "nt", "uses the Windows file lock")
    def test_busy_key_waits_for_its_owner(self):
        import msvcrt
        case = self.vms.create("bump-both", duration_s=0.5)
        folder = self.vms.runs_dir / ("req-" + sha256(b"busy").hexdigest()[:40])
        folder.mkdir(parents=True)
        with open(folder / "writer.lock", "wb+") as owner:
            msvcrt.locking(owner.fileno(), msvcrt.LK_NBLCK, 1)
            with self.assertRaises(VmsError) as caught:
                self.vms.run(case, request_id="busy")
            self.assertEqual((caught.exception.code, caught.exception.retryable), ("RUN_IN_PROGRESS", True))

            def release():
                owner.seek(0)
                msvcrt.locking(owner.fileno(), msvcrt.LK_UNLCK, 1)
            timer = threading.Timer(0.5, release)
            timer.start()
            done = self.vms.run(case, request_id="busy", wait_s=30)
            timer.join()
        self.assertFalse(done["reused"])
        self.assertTrue(self.vms.run(case, request_id="busy")["reused"])

    def test_same_key_from_many_processes_runs_once(self):
        case, results = self.vms.create("lane-single", duration_s=5), []
        def work():
            try:
                results.append(self.vms.run(case, request_id="shared", wait_s=60))
            except VmsError as e:
                results.append(e)
        threads = [threading.Thread(target=work) for _ in range(6)]
        for t in threads:
            t.start()
        for t in threads:
            t.join()
        self.assertFalse([r for r in results if isinstance(r, VmsError)])
        self.assertEqual(len({r["run_id"] for r in results}), 1)
        self.assertEqual(sum(not r["reused"] for r in results), 1)

    def test_recorded_lead_car_stays_ahead(self):
        lead = drive(21, world_vx_mps=30 / 3.6, length_m=4.7)
        case = self.vms.create("bump-both", speed_kmh=30, duration_s=2)
        case["road"]["height_m"] = 0.0
        found = lead_gap.gaps(self.vms.trace(self.vms.run(case)["run_id"]), lead, "a", 2.0)
        self.assertEqual(len(found), 21)
        self.assertAlmostEqual(found[0], 10 - 4.7 / 2 - 2.0)
        self.assertTrue(all(5 < gap < 8 for gap in found))

    def test_lab_replays_recorded_traffic(self):
        if tuple(map(int, self.vms.version()["app_version"].split(".")[:2])) < (0, 5):
            self.skipTest("lab needs vms 0.5")
        path = self.dir / "lead.csv"
        drive(21, world_vx_mps=30 / 3.6, length_m=4.7).write(path)
        case = self.vms.create("bump-both", speed_kmh=30, duration_s=2)
        case["road"]["height_m"] = 0.0
        session = self.vms.lab_init(case, traffic=path, sensors=1)
        self.assertEqual(session["case"], case)
        first, second = self.vms.lab(session), self.vms.lab(session)
        self.assertEqual(first["stats"], second["stats"])
        self.assertNotEqual(first["run_dir"], second["run_dir"])
        self.assertEqual(self.vms.lab(first["run_dir"], check=True)["summary"], first["summary"])
        # The lead starts 10 m ahead, center to center of gravity.
        size = next(v["size"] for v in self.vms.catalog()["vehicles"] if v["id"] == "sedan")
        least = 10 - 4.7 / 2 - case["vehicle"]["a_m"] - (size["length_m"] - size["wheelbase_m"])
        self.assertTrue(least < first["stats"]["min_gap_m"] < 10 - 4.7 / 2 - case["vehicle"]["a_m"])
        self.assertGreater(first["stats"]["detections"], 0)


if __name__ == "__main__":
    unittest.main()
