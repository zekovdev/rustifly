"""Summarize paired Windows release runs.

Measure with bench.py BASE ART TRIALS --scratch SCRATCH --versus CANDIDATE
--same-path --repeat 5 --modes pause:7,playing:10,motion:7
Then run compare_release.py TRIALS --check-budget > summary.csv.
For longer playback runs pass --modes playing:33 --repeat 2 to both scripts.
"""
import argparse
import csv
import math
from pathlib import Path
import statistics
import sys


def rows(path):
    with path.open(newline="", encoding="utf-8-sig") as file:
        return list(csv.DictReader(file))


def summarize(folder, mode, trial, duration):
    name = f"{mode}-{trial}"
    frames = rows(folder / f"{name}-frames.csv")
    samples = rows(folder / f"{name}-samples.csv")
    end = duration - 1
    stable = [r for r in samples if 2.98 < float(r["t"]) <= end + 0.05]
    if len(stable) < (end - 3) * 4 - 1 or any(
        (r["width"], r["height"], r["stable"], r["soloist_count"]) != ("1920", "1032", "1", "0")
        for r in stable
    ):
        raise ValueError(f"{folder}/{name}: incomplete or inconsistent samples")
    elapsed = sum(float(r["elapsed"]) for r in stable)

    def mean(key):
        return sum(float(r[key]) * float(r["elapsed"]) for r in stable) / elapsed

    offset = int(frames[0]["epoch_us"]) - int(samples[0]["creation_us"])

    def issued(frame):
        return (int(frame["issued_us"]) + offset) / 1000

    # Scrolling introduces new covers. There is no single final Home texture set.
    ready = None
    if mode != "motion":
        last = frames[-1]
        if last["pending"] != "0" or int(last["covers"]) <= 0:
            raise ValueError(f"{folder}/{name}: covers never settled")
        ready = next(issued(f) for f in frames if f["covers"] == last["covers"] and f["pending"] == "0")
    stable_frames = [f for f in frames if 3000 < issued(f) <= end * 1000]
    times = [int(f["issued_us"]) - int(f["begin_us"]) for f in stable_frames]
    # Normalize with the measurement host, even if the CSV is read elsewhere.
    counts = {r.get("logical_cpus") for r in stable}
    if len(counts) != 1:
        raise ValueError(f"{folder}/{name}: CPU count changed during trial")
    logical_cpus = int(counts.pop() or 0)
    cpu = mean("tree_cpu")
    resident = [int(r.get("tree_private_ws") or 0) for r in stable]
    return dict(
        build=folder.name, mode=mode, trial=trial,
        first_ms=issued(frames[0]), covers_ms=ready,
        private_mib=mean("tree_private") / 2**20, working_mib=mean("tree_ws") / 2**20,
        private_ws_mib=mean("tree_private_ws") / 2**20 if min(resident) > 0 else None,
        peak_private_ws_bytes=max(resident) if min(resident) > 0 else None,
        cpu_core_pct=cpu, logical_cpus=logical_cpus or None,
        cpu_system_pct=cpu / logical_cpus if logical_cpus else None,
        mcycles_s=mean("tree_cycles_per_s") / 1e6,
        busiest_gpu_pct=mean("tree_gpu"), seconds=elapsed, frame_count=len(times),
        cover_bytes=int(frames[-1]["covers"]),
        frame_us=statistics.median(times) if times else None,
        p95_us=statistics.quantiles(times, n=100, method="inclusive")[94] if len(times) > 1 else None,
        renderer=frames[0]["renderer"],
    )


def budget_errors(data):
    """Check full-process-tree measurements before rounding any displayed values."""
    for mode in ("pause", "playing"):
        runs = [r for r in data if r["mode"] == mode]
        before = {r["trial"]: r for r in runs if r["build"] == "before"}
        after = {r["trial"]: r for r in runs if r["build"] == "after"}
        if not before or before.keys() != after.keys() or len(runs) != 2 * len(before):
            yield f"{mode}: missing or duplicate paired trials"
            continue
        if any((r["peak_private_ws_bytes"] or 0) <= 0 or (r["logical_cpus"] or 0) <= 0
               or not math.isfinite(r["seconds"]) or r["seconds"] <= 0
               or r["cpu_system_pct"] is None or not math.isfinite(r["cpu_system_pct"])
               or r["cpu_system_pct"] < 0 for r in runs):
            yield f"{mode}: incomplete memory or CPU counters"
            continue
        if len({r["cover_bytes"] for r in runs}) != 1 or any(
                r["cover_bytes"] <= 0 or (mode == "playing" and not r["frame_count"])
                for r in runs):
            yield f"{mode}: inconsistent covers or inactive playback timeline"
        peak = max(r["peak_private_ws_bytes"] for r in after.values())
        if peak > 25_000_000:
            yield f"{mode}: peak private working set {peak:,} bytes exceeds 25 MB"
        highest = max(r["cpu_system_pct"] for r in after.values())
        if highest >= 0.05:
            yield f"{mode}: highest trial CPU {highest:.6f}% must be below 0.050%"
        if mode == "pause":
            def cpu(group):
                seconds = sum(r["seconds"] for r in group.values())
                return sum(r["cpu_system_pct"] * r["seconds"] for r in group.values()) / seconds

            old, new = cpu(before), cpu(after)
            if new > old:
                yield f"pause: CPU increased from {old:.6f}% to {new:.6f}%"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trials", type=Path)
    parser.add_argument("--repeat", type=int, default=5)
    parser.add_argument("--modes", default="pause:7,playing:10,motion:7")
    parser.add_argument("--check-budget", action="store_true",
                        help="Fail on missing data, CPU/RAM over budget or a pause CPU increase")
    opts = parser.parse_args()
    if opts.repeat < 1:
        parser.error("repeat must be positive")
    modes = {}
    for spec in opts.modes.split(","):
        mode, _, seconds = spec.partition(":")
        if (mode not in ("pause", "playing", "motion") or mode in modes
                or not seconds.isdecimal() or int(seconds) < 5):
            parser.error(f"invalid or repeated measurement: {spec}")
        modes[mode] = int(seconds)
    data = [
        summarize(opts.trials / build, mode, trial, duration)
        for mode, duration in modes.items()
        for trial in range(1, opts.repeat + 1)
        for build in ("before", "after")
    ]
    if len({r["renderer"] for r in data}) != 1:
        raise ValueError("renderer changed between trials")
    if len({r["logical_cpus"] for r in data}) != 1:
        raise ValueError("CPU count changed between trials")
    writer = csv.DictWriter(sys.stdout, fieldnames=data[0].keys(), lineterminator="\n")
    writer.writeheader()
    writer.writerows(data)
    if opts.check_budget and (errors := list(budget_errors(data))):
        raise SystemExit("Offline performance check failed:\n" + "\n".join(errors))


if __name__ == "__main__":
    main()
