"""Offline regression checks for local Windows builds. No player or account needed."""
import argparse
import csv
import json
import os
from pathlib import Path
from statistics import median
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
REFERENCE = os.environ.get("RUSTIFLY_BASELINE", "HEAD")


def run_fixture(script, *args, output, hours=None):
    env = os.environ.copy()
    env.pop("RUSTIFLY_STRESS_HOURS", None)
    if hours:
        env["RUSTIFLY_STRESS_HOURS"] = str(hours)
    with output.open("wb") as target:
        subprocess.run([sys.executable, "-B", script, *args], cwd=ROOT, env=env,
                       check=True, stdout=target, stderr=subprocess.STDOUT if hours else None)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--rounds", default=5, type=int)
    parser.add_argument("--frames", default=60, type=int)
    parser.add_argument("--limit", default=0.1, type=float, help="Maximum relative regression")
    parser.add_argument("--hours", default=0, type=int, help="Optional accelerated stress test")
    args = parser.parse_args()
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    if min(args.frames, args.rounds) < 1 or args.limit < 0:
        parser.error("Use positive counts and a nonnegative limit.")
    run_fixture("tools/audio/blocks.py", output=out/"blocks.csv")
    run_fixture("tools/audio/blocks.py", "--peaks", output=out/"peaks.csv")
    if args.hours:
        run_fixture("tools/audio/blocks.py", hours=args.hours, output=out/"stress.log")
    run_fixture("tools/perf/glass.py", REFERENCE, out/"gpu.json", output=out/"gpu.log")
    run_fixture("tools/perf/compare.py", args.before.resolve(), args.after.resolve(), out,
                "--rounds", str(args.rounds), "--frames", str(args.frames), output=out/"ui.log")
    errors = []

    def check(label, old, new):
        print(f"{label}: {old:.4f} -> {new:.4f}")
        if new > old * (1 + args.limit):
            errors.append(label)

    with (out/"peaks.csv").open() as f:
        peaks = list(csv.DictReader(f))
        if len(peaks) != 128 or any(r["previous"] != r["current"] for r in peaks):
            errors.append("intersample peak response")
    with (out/"blocks.csv").open() as f:
        blocks = list(csv.DictReader(f))
        if len(blocks) != 112 or any(int(r["allocs"]) for r in blocks if r["build"] == "after"):
            errors.append("steady-state allocations or incomplete run")
        for mode in "1234":
            for volume in ("60", "100"):
                pair = [median(float(r["ns_per_frame"]) for r in blocks if
                               (r["mode"], r["volume"], r["build"]) == (mode, volume, build))
                        for build in ("before", "after")]
                check(f"mode {mode} at {volume}%", *pair)
    for name, pairs in json.loads((out/"gpu.json").read_text()).items():
        check(f"GPU {name}", *(median(side) for side in zip(*pairs)))
    with (out/"summary.csv").open() as f:
        for r in csv.DictReader(f):
            if r["metric"].endswith("p95_us") or r["metric"] in ("cpu_seconds", "rss_peak_mib"):
                check(r["metric"], float(r["before"]), float(r["after"]))
    if errors:
        raise SystemExit("Check regression in " + ", ".join(errors))


if __name__ == "__main__":
    main()
