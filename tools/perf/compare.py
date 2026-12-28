"""Compare two local lib test binaries, alternating order and never opening a window.
Run from the crate root with Python 3 and psutil. Both binaries must include
demo::tests::offline_frame_probe. A zero-renderer test has no GPU measurement.
"""
import argparse
import csv
import os
from pathlib import Path
import statistics
import subprocess
import time
import psutil


def bench(exe, folder, count):
    folder.mkdir(parents=True, exist_ok=True)
    env = dict(os.environ, RUSTIFLY_FRAME_PROBE=str(folder.resolve()), RUSTIFLY_FRAMES=str(count))
    env.pop("RUSTIFLY_SCREENSHOTS", None)
    csv_path = folder / "frames.csv"
    # Never accept a stale result if a test binary omits its fixture.
    if csv_path.exists():
        csv_path.unlink()
    start = time.perf_counter()
    with subprocess.Popen([str(exe.resolve()), "--exact", "demo::tests::offline_frame_probe"],
                          env=env, stdout=subprocess.PIPE) as runner:
        proc = psutil.Process(runner.pid)
        if os.name == 'nt':
            proc.nice(psutil.BELOW_NORMAL_PRIORITY_CLASS)
        rss, cpu = [], 0
        while runner.poll() is None:
            try:
                rss.append(proc.memory_info().rss)
                t = proc.cpu_times()
                cpu = t.user + t.system
            except psutil.NoSuchProcess:
                break
            time.sleep(.025)
        if runner.wait() or b"1 passed" not in runner.stdout.read():
            raise RuntimeError("Probe failed")
    wall = time.perf_counter() - start
    with csv_path.open() as f:
        rows = list(csv.DictReader(f))
    expected = {(str(w), str(h), str(page)) for w,h in
                [(760,520), (1280,800), (1920,1080)] for page in [9,0,1,2,4]}
    actual = {(r["width"],r["height"],r["page"]) for r in rows}
    if actual != expected or len(rows) != count * 15 or any(int(r["vertices"]) <= 0 for r in rows):
        raise ValueError("Missing frames")
    metrics = dict(cpu_seconds=cpu, rss_peak_mib=max(rss)/1048576, wall_seconds=wall)
    for width in ("760", "1280", "1920"):
        data = sorted(int(r["micros"]) for r in rows if r["width"] == width)
        for pct in [50, 95, 99]:
            metrics[f"{width}_p{pct}_us"] = data[(len(data)*pct-1)//100]
        for hz in [60,144,240,360]:
            metrics[f"{width}_over_{hz}hz"] = sum(d*hz>1000000 for d in data)
    return metrics


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--rounds",type=int,default=5)
    parser.add_argument("--frames",type=int,default=100)
    parser.add_argument("--max-regression",type=float,help="Fail on median CPU, RSS or p95 increases over this fraction")
    args = parser.parse_args()
    pairs = [("before",args.before),("after",args.after)]
    data = {"before":[], "after":[]}
    for i in range(args.rounds):
        for label,exe in pairs:
            data[label].append(bench(exe, args.output/f"{label}-{i}", args.frames))
        pairs.reverse()
    failed = []
    with (args.output/"summary.csv").open("w",newline="") as out:
        report = csv.writer(out)
        report.writerow(["metric","before","after","delta_pct"])
        for key in data["before"][0]:
            old,new = [statistics.median(m[key] for m in group) for group in data.values()]
            report.writerow([key,old,new,round((new-old)*100/old,2) if old else ""])
            if args.max_regression is not None and (key.endswith("p95_us") or key in ("rss_peak_mib","cpu_seconds")) and new>old*(1+args.max_regression):
                failed.append(key)
    if failed:
        raise SystemExit("Check regression in " + ", ".join(failed))


if __name__ == "__main__":
    main()
