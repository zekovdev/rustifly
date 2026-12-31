"""Aggregate independent runs, preserving peaks and missing measurements."""
import argparse
from bisect import bisect_right
import csv
import math
import zipfile
from pathlib import Path
from statistics import median


def quantile(values, q):
    return sorted(values)[math.ceil(len(values) * q) - 1] if values else None


def read(path):
    with path.open(newline="") as stream:
        return [{k: float(v) if v else None for k, v in r.items() if k not in ("renderer", "state")}
                for r in csv.DictReader(stream)]


def rate(samples, key):
    valid = [s for s in samples if s[key] is not None]
    if valid and len(valid) == len(samples):
        return sum(s[key] * s["elapsed"] for s in valid) / sum(s["elapsed"] for s in valid)


def startup(frames, offset, include_covers):
    """Split the existing submission metric without changing either endpoint."""
    first = frames[0]
    result = {
        "first_submit_ms": (offset + first["issued_us"]) / 1000,
        "pre_ui_ms": (offset + first["begin_us"]) / 1000,
        "first_ui_ms": (first["built_us"] - first["begin_us"]) / 1000,
        "first_gl_ms": (first["issued_us"] - first["built_us"]) / 1000,
    }
    # The steady texture total is a proxy for cached readiness, not presentation.
    if include_covers:
        steady = [r for r in frames if 2e6 <= r["issued_us"] <= 5e6]
        if steady:
            target = max(r["covers"] for r in steady)
            result["steady_covers"] = target
            ready = next((r for r in frames if target and r["covers"] >= target
                          and not r["pending"]), None)
            if ready:
                result["covers_submit_ms"] = (offset + ready["issued_us"]) / 1000
                result["remaining_covers_ms"] = (ready["issued_us"] - first["issued_us"]) / 1000
    return result


def analyze(path):
    scenario = path.name.split("-")[0]
    counters = read(path)
    frames = read(path.with_name(path.name.replace("-samples", "-frames")))
    start = 2 if scenario in ("bare", "data", "empty", "required", "scroll", "motion") else 5
    stop = counters[-1]["t"] - (2 if scenario == "min" else 0)
    if scenario in ("home", "playing", "soak") and stop > 121:
        start = 120
    if scenario == "soak":
        if stop < 1920:
            raise ValueError(f"incomplete 30-minute sample {path}")
        stop = 1920
    samples = [s for s in counters if start <= s["t"] <= stop]
    steady_start = 5 if scenario == "playing" else start
    rates = [s for s in counters if steady_start <= s["t"] <= stop]
    if not samples:
        raise ValueError(f"short run {path}")
    result = {"samples": len(samples), "start_s": start, "stop_s": stop,
              "rate_start_s": steady_start}
    # Detect differences already present at launch, before the steady window.
    if counters[0]["app_private"] is not None:
        result["initial_private"] = counters[0]["app_private"]
        result["initial_sample_ms"] = counters[0]["t"] * 1000
    for k in ("app_private", "app_ws", "dedicated", "shared", "threads"):
        values = [s[k] for s in samples if s[k] is not None]
        if values:
            result[k] = median(values)
            result[k + "_max"] = max(values)
            if k == "app_private":
                if "initial_private" in result:
                    result["since_launch_sample"] = result[k] - result["initial_private"]
                result["range"] = max(values) - min(values)
                result["end_drift"] = values[-1] - values[0]
                if scenario == "soak":
                    late = [s[k] for s in samples if s["t"] >= 1020]
                    result["second_half_range"] = max(late) - min(late)
            if k == "app_ws":
                result["ws_range"] = max(values) - min(values)
                result["ws_min"] = min(values)
    for k in ("app_cpu", "app_gpu", "app_faults"):
        result[k] = rate(rates, k)
        vals = [s[k] for s in rates if s[k] is not None]
        result[k + "_max"] = max(vals, default=None)
    if not frames:
        return result
    offset = frames[0]["epoch_us"] - counters[0]["creation_us"]
    result.update(startup(frames, offset, scenario in ("home", "pause", "min", "playing", "soak")))
    active = [r for r in frames if steady_start <= (offset + r["issued_us"]) / 1e6 <= stop]
    result["frames_per_s"] = len(active) / (stop - steady_start)
    if scenario in ("playing", "soak"):
        timestamps = [steady_start, *[(offset + r["issued_us"]) / 1e6 for r in active], stop]
        result["longest_silence_s"] = max(b-a for a, b in zip(timestamps, timestamps[1:]))
    for k in ("atlas", "icons", "covers", "other", "decoded"):
        result[k] = frames[-1][k]
        result[k + "_max"] = max(r[k] for r in frames)
    for key in ("built_us", "issued_us"):
        values = [(r[key] - r["begin_us"]) / 1000 for r in active]
        result[key + "_ms_p99"] = quantile(values, .99)
        result[key + "_ms_peak"] = max(values, default=None)
    if scenario == "stress":
        changes = [r for r, prev in zip(frames[1:], frames) if r["step"] > prev["step"]]
        result["pages"] = len(changes)
        result["track_events"] = sum(r["step"] % 2 == 0 for r in changes)
        if [r["step"] for r in changes] != list(range(1, 201)):
            raise ValueError("missed step in stress fixture")
        latency = [(r["issued_us"] - r["begin_us"]) / 1000 for r in changes]
        result["page_submit_p99_ms"] = quantile(latency, .99)
        result["page_submit_max_ms"] = max(latency)
        end = (offset + changes[-1]["issued_us"]) / 1e6
        base = median(s["app_private"] for s in counters if 4 <= s["t"] < 6)
        result["initial"] = base
        result["step_peak"] = max(s["app_private"] for s in counters if 6 <= s["t"] <= end) - base
        during = [s["app_private"] for s in counters if 6 <= s["t"] <= end]
        result["step_range"] = max(during) - min(during)
        result["step_end"] = min(counters, key=lambda s: abs(s["t"]-end))["app_private"] - base
        if counters[-1]["t"] > end + 30:
            result["after30"] = min(counters, key=lambda s: abs(s["t"]-end-30))["app_private"] - base
        for label, field in [("gpu", "dedicated"), ("shared", "shared")]:
            before = [s[field] for s in counters if 4 <= s["t"] < 6 and s[field] is not None]
            if before and counters[-1][field] is not None:
                result[label + "_drift"] = counters[-1][field] - median(before)
    if scenario in ("scroll", "motion") and len(active) >= 2:
        gaps = [(r["issued_us"] - prev["issued_us"]) / 1000
                for r, prev in zip(active[1:], active)]
        late = [gap > 1000 / 239 for gap in gaps]
        result.update(submit_gap_p99=quantile(gaps, .99), submit_gap_max=max(gaps),
                      within_239hz=100 * (1 - sum(late) / len(late)),
                      over16=sum(t > 16 for t in gaps),
                      successive=sum(a and b for a, b in zip(late, late[1:])))
    return result


def summary(records):
    """Keep averages, worst runs and individual interval peaks distinct."""
    for mode in sorted({r["scenario"] for r in records}):
        for side in sorted({r["version"] for r in records}):
            rows = [r for r in records if r["version"] == side and r["scenario"] == mode]
            if not rows:
                continue
            for name in sorted(set().union(*rows) - {"version", "scenario", "run"}):
                values = [r[name] for r in rows if r.get(name) is not None]
                if values:
                    yield dict(version=side, scenario=mode, metric=name,
                               runs=len(values), median=median(values),
                               minimum=min(values), maximum=max(values))


def timeline(sources):
    """Align the last submitted texture counts with each OS sample, without interpolation."""
    for dest, path in sources.items():
        if not dest.split("/")[1].startswith(("soak-", "stress-")):
            continue
        counters = read(path)
        frames = read(path.with_name(path.name.replace("-samples", "-frames")))
        offset = frames[0]["epoch_us"] - counters[0]["creation_us"]
        when = [(offset + f["issued_us"]) / 1e6 for f in frames]
        for sample in counters:
            index = bisect_right(when, sample["t"]) - 1
            if index < 0:
                continue
            frame = frames[index]
            yield dict(run=dest, t=sample["t"], frame_s=round(when[index], 6),
                       **{k: sample[k] for k in ("app_private", "app_ws", "dedicated", "shared")},
                       **{k: frame[k] for k in ("step", "atlas", "covers", "icons", "decoded")})


def write(path, rows):
    if not rows:
        raise ValueError(f"no records for {path}")
    with path.open("x", newline="") as out:
        writer = csv.DictWriter(out, fieldnames=dict.fromkeys(k for r in rows for k in r))
        writer.writeheader()
        writer.writerows(rows)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("out", type=Path)
    parser.add_argument("folder", type=Path, nargs="+")
    parser.add_argument("--summary", type=Path, help="per-metric medians and extrema across runs")
    parser.add_argument("--raw", type=Path, help="archive matching sample and frame CSV files only")
    parser.add_argument("--timeline", type=Path, help="CSV of memory and texture counts over time")
    args = parser.parse_args()
    records = []
    sources = {}
    for path in args.folder:
        for sample in sorted(path.glob("*-samples.csv")):
            mode, number, _ = sample.name.split("-")
            version = path.name
            if mode == "soak" and "-dauer-" in version:
                side, number = version.split("-dauer-")
                version = {"vorher": "before", "nachher": "after"}[side]
            dest = f"{version}/{mode}-{number}"
            if dest in sources:
                raise ValueError(f"duplicate run {dest}")
            sources[dest] = sample
            records.append(dict(version=version, scenario=mode, run=number, **analyze(sample)))
    write(args.out, records)
    if args.summary:
        write(args.summary, list(summary(records)))
    if args.timeline:
        write(args.timeline, list(timeline(sources)))
    if args.raw:
        with zipfile.ZipFile(args.raw, "x", zipfile.ZIP_DEFLATED) as out:
            for dest, sample in sources.items():
                for kind in ("samples", "frames"):
                    raw = sample.with_name(sample.name.replace("-samples", "-" + kind))
                    out.write(raw, f"{dest}-{kind}.csv")


if __name__ == "__main__":
    main()
