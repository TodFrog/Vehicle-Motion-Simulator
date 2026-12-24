"""Run the test binaries of the workspace at the same time. Same tests as `cargo test --release --workspace`.

    python -B tools/run_tests.py [--jobs 4] [--threads 4] [-p CRATE ...] [FILTER]

Needs cargo on the PATH. Builds the binaries if needed, then runs each from its package root next to the
doc tests. The output of each binary goes to target/test-logs. Without -p it also checks that vms-simulink
builds alone, as MATLAB does it: only there vms-runner has no `batch` feature.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
LOGS = ROOT / "target/test-logs"
RESULT = re.compile(r"test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered")

parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
parser.add_argument("--jobs", type=int, default=4, help="test binaries at once")
parser.add_argument("--threads", type=int, default=4, help="test threads per binary")
parser.add_argument("-p", "--package", action="append", default=[])
parser.add_argument("--no-doc", action="store_true")
parser.add_argument("filter", nargs="?")
args = parser.parse_args()

if not args.package:
    alone = ["cargo", "check", "--release", "--locked", "--offline", "-p", "vms-simulink"]
    if subprocess.run(alone, cwd=ROOT).returncode:
        sys.exit("vms-simulink does not build alone")
scope = [x for p in args.package for x in ("-p", p)] or ["--workspace"]
cargo = ["cargo", "test", "--release", "--locked", "--offline", *scope]
start = time.time()
build = subprocess.run([*cargo, "--no-run", "--message-format=json"], cwd=ROOT, stdout=subprocess.PIPE,
                       encoding="utf-8")
if build.returncode:
    for line in build.stdout.splitlines():
        message = json.loads(line).get("message")
        if isinstance(message, dict) and message.get("level") == "error":
            print(message["rendered"])
    sys.exit("test build failed")
print(f"build {time.time() - start:.1f}s", flush=True)
units = []
for line in build.stdout.splitlines():
    item = json.loads(line)
    if item.get("reason") == "compiler-artifact" and item.get("executable") and item["profile"]["test"]:
        package = Path(item["manifest_path"]).parent
        units.append((package.name, item["target"]["name"], item["executable"], package))
LOGS.mkdir(exist_ok=True)
env = dict(os.environ, RUST_TEST_THREADS=str(args.threads))
env["PATH"] = os.pathsep.join([str(ROOT / "target/release/deps"), str(ROOT / "target/release"), env["PATH"]])


def run(unit):
    crate, name, exe, package = unit
    begin = time.time()
    done = subprocess.run([exe, *([args.filter] if args.filter else [])], cwd=package,
                          env=dict(env, CARGO_MANIFEST_DIR=str(package)), stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT, encoding="utf-8", errors="replace")
    return crate, name, done.returncode, done.stdout, time.time() - begin


def docs():
    begin = time.time()
    done = subprocess.run([*cargo, "--doc"], cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          encoding="utf-8", errors="replace")
    none = "no library targets found" in done.stdout
    return "doc-tests", "doc", 0 if none else done.returncode, done.stdout, time.time() - begin


failed, totals = [], {}
tests = time.time()
with ThreadPoolExecutor(args.jobs) as pool:
    work = [pool.submit(run, unit) for unit in units]
    if not args.no_doc and not args.filter:
        work.insert(0, pool.submit(docs))
    for job in work:
        crate, name, code, output, seconds = job.result()
        (LOGS / f"{crate}-{name}.txt").write_text(output, encoding="utf-8")
        counts = [sum(int(m[i]) for m in RESULT.findall(output)) for i in range(5)]
        old = totals.setdefault(crate, [0] * 5)
        totals[crate] = [a + b for a, b in zip(old, counts)]
        print(f"{crate:14} {name:20} exit {code} passed {counts[0]:4} failed {counts[1]} ignored {counts[2]} {seconds:6.1f}s",
              flush=True)
        if code:
            failed.append((crate, name))
            print(output[-6000:])
print(f"tests {time.time() - tests:.1f}s")
for crate, counts in sorted(totals.items()):
    print(f"{crate:14} passed {counts[0]:4} failed {counts[1]} ignored {counts[2]} filtered {counts[4]}")
everything = [sum(c[i] for c in totals.values()) for i in range(5)]
print(f"{'TOTAL':14} passed {everything[0]:4} failed {everything[1]} ignored {everything[2]}")
sys.exit(f"FAILED: {failed}" if failed else 0)
