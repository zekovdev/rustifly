"""Compare two local Windows player traces. Never starts or controls a player."""
from collections import defaultdict
import json
from pathlib import Path
from statistics import median
import sys


def state(sample):
    if sample["minimized"]:
        return "minimized"
    return "foreground" if sample["fg"] else "background"


def verify_pair(left, right):
    for key in ("quality", "offset", "volume", "client", "logical", "active_device"):
        if left[key] != right[key]:
            raise ValueError(f"Different {key}")
    if not (left["same_track"] and right["same_track"]):
        raise ValueError("Track changed")
    if abs(left["start"] - right["start"]) > 1.5:
        raise ValueError("The sampled playback positions differ by more than 1.5 s")
    if not left["formats"] or not right["formats"]:
        raise ValueError("No decoder format evidence")
    if left["formats"][-1] != right["formats"][-1]:
        raise ValueError("Different decoder formats")


def summarize(trace, phase, indices):
    rows = trace[phase]["samples"]
    cpu = seconds = 0.0
    gpu = defaultdict(int)
    endpoints = set()
    for i in indices:
        a, b = rows[i:i + 2]
        if a["proc"].keys() != b["proc"].keys():
            raise ValueError("Process tree changed during a measured interval")
        seconds += b["ts"] - a["ts"]
        cpu += sum(v[0] - a["proc"][p][0] for p, v in b["proc"].items())
        counters = a["eng"].keys() & b["eng"].keys()
        if not counters:
            raise ValueError("No shared GPU counter in interval")
        for counter in counters:
            delta = b["eng"][counter] - a["eng"][counter]
            if delta < 0:
                raise ValueError("GPU counter reset")
            gpu[counter.split("_", 2)[-1]] += delta
        endpoints.update((i, i + 1))
    result = dict(seconds=seconds, intervals=len(indices),
                  cpu=100 * cpu / seconds / trace["logical"],
                  gpu=100 * max(gpu.values()) / 10_000_000 / seconds,
                  MHz=median(rows[i].get("MHz", 0) for i in endpoints),
                  signal=sum(rows[i]["level"] > 0.00001 for i in endpoints),
                  points=len(endpoints))
    for j, field in enumerate(("private", "commit", "working"), 1):
        result[field] = median(sum(v[j] for v in rows[i]["proc"].values())
                               for i in endpoints) / 1048576
    return result


def compare(left, right):
    verify_pair(left, right)
    report = {}
    for phase in ("Playing", "Paused"):
        a, b = left[phase]["samples"], right[phase]["samples"]
        if len(a) != len(b):
            raise ValueError("Different trace lengths")
        groups = defaultdict(list)
        for i in range(len(a) - 1):
            # Reject the same interval on both sides when the window changes.
            samples = (a[i], a[i + 1], b[i], b[i + 1])
            states = {state(x) for x in samples}
            if len(states) != 1 or any(x["size"] != left["client"][2:] for x in samples):
                continue
            groups[state(a[i])].append(i)
        comparisons = {mode: [summarize(trace, phase, indices) for trace in (left, right)]
                       for mode, indices in groups.items()}
        report[phase] = dict(paired=comparisons, total=len(a) - 1,
                             unmatched=len(a) - 1 - sum(map(len, groups.values())))
    return report


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("Pass the before and after JSON traces from one measurement pair.")
    print(json.dumps(compare(*(json.loads(Path(p).read_text(encoding="utf-8"))
                               for p in sys.argv[1:])), indent=2))
