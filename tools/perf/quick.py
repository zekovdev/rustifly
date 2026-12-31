"""Short paired Windows run. Concurrent counters are distinct from solo timings."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

BENCH = Path(__file__).with_name("bench.py")
# Never run motion or live lyrics timing alongside other probes.
PARALLEL = (("playing", 126), ("pause", 96), ("stress", 92), ("min", 18), ("empty", 9))


def order(first):
    for run in range(1, 4):
        for index in (0, 1):
            yield (first + run - 1 + index) % 2, run


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("before", "after", "art", "folder"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--scratch", type=Path, required=True)
    opts = parser.parse_args()
    binaries = (opts.before, opts.after)
    common = ["--scratch", opts.scratch]
    outputs = [opts.folder / side for side in ("before", "after")]
    for dest in outputs:
        dest.mkdir(exist_ok=True, parents=True)
        if any(dest.iterdir()):
            parser.error(f"nonempty output {dest}")

    def measure(mode, duration, side, run):
        with tempfile.TemporaryDirectory(dir=opts.scratch, prefix="trial-") as root:
            data = Path(root) / "data"
            subprocess.run([sys.executable, "-B", BENCH, binaries[side], opts.art, data,
                            *common, "--modes", f"{mode}:{duration}", "--repeat", "1"],
                           check=True)
            for kind in ("frames", "samples"):
                shutil.move(data / f"{mode}-1-{kind}.csv",
                            outputs[side] / f"{mode}-{run}-{kind}.csv")

    with ThreadPoolExecutor(max_workers=6) as pool:
        for index, (mode, duration) in enumerate(PARALLEL):
            print(f"Shared load: {mode}", flush=True)
            jobs = []
            for side, run in order(index % 2):
                if jobs:
                    time.sleep(3)
                jobs.append(pool.submit(measure, mode, duration, side, run))
            for job in jobs:
                job.result()
    print("Solo: karaoke, motion", flush=True)
    subprocess.run([sys.executable, "-B", BENCH, opts.before, opts.art, opts.folder,
                    *common, "--versus", opts.after, "--modes", "karaoke:18,motion:9",
                    "--start-at", "karaoke-1"], check=True)


if __name__ == "__main__":
    main()
