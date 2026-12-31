"""Compare all native-size screenshot pairs, keeping dynamic content in the scores."""
import argparse
import csv
from pathlib import Path
from statistics import median

import numpy as np
from PIL import Image


def pixels(path):
    with Image.open(path) as image:
        expected = (1920, 1080) if path.name.endswith("_lyrics-fullscreen.png") else (1920, 1032)
        if image.size != expected:
            raise ValueError(f"{path.name}: {image.size}")
        return np.asarray(image.convert("RGB"), dtype=np.int16)


def compare(before, after):
    left, right = [{p.name for p in root.glob("*.png")} for root in (before, after)]
    if not left or left != right:
        raise ValueError(f"unmatched screenshots: {left ^ right}")
    for name in sorted(left):
        diff = np.abs(pixels(before / name) - pixels(after / name))
        worst = diff.max(axis=2)
        yield dict(image=name, mean_channel_error=round(float(diff.mean()), 6),
                   pixels_over_20_pct=round(float((worst > 20).mean()) * 100, 6),
                   pixels_over_80=int((worst > 80).sum()), maximum=int(worst.max()))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ["before", "after", "csv"]:
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    pairs = list(compare(args.before, args.after))
    with args.csv.open("x", newline="") as out:
        writer = csv.DictWriter(out, fieldnames=pairs[0].keys())
        writer.writeheader()
        writer.writerows(pairs)
    print("pairs", len(pairs))
    for key in ["mean_channel_error", "pixels_over_20_pct", "pixels_over_80"]:
        print(key, "median", median(row[key] for row in pairs), "worst", max(row[key] for row in pairs))
    for row in sorted(pairs, key=lambda row: -row["pixels_over_20_pct"])[:8]:
        print(row["image"], row["mean_channel_error"], row["pixels_over_20_pct"])


if __name__ == "__main__":
    main()
