"""Summarize paired Windows release runs.

Measure with bench.py BASE ART TRIALS --scratch SCRATCH --versus CANDIDATE
--same-path --repeat 5 --modes pause:7,playing:10,motion:7
Then run compare_release.py TRIALS > summary.csv.
For longer playback runs pass --modes playing:33 --repeat 2 to both scripts.
"""
import argparse
import csv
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
    return dict(
        build=folder.name, mode=mode, trial=trial,
        first_ms=issued(frames[0]), covers_ms=ready,
        private_mib=mean("tree_private") / 2**20, working_mib=mean("tree_ws") / 2**20,
        private_ws_mib=(mean("tree_private_ws") / 2**20
                        if all(r.get("tree_private_ws") for r in stable) else None),
        cpu_core_pct=cpu, logical_cpus=logical_cpus or None,
        cpu_system_pct=cpu / logical_cpus if logical_cpus else None,
        mcycles_s=mean("tree_cycles_per_s") / 1e6,
        busiest_gpu_pct=mean("tree_gpu"), seconds=elapsed, frame_count=len(times),
        cover_bytes=int(frames[-1]["covers"]),
        frame_us=statistics.median(times) if times else None,
        p95_us=statistics.quantiles(times, n=100, method="inclusive")[94] if len(times) > 1 else None,
        renderer=frames[0]["renderer"],
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("trials", type=Path)
    parser.add_argument("--repeat", type=int, default=5)
    parser.add_argument("--modes", default="pause:7,playing:10,motion:7")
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


if __name__ == "__main__":
    main()
