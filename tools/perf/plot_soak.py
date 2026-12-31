"""Plot measured Windows memory, keeping per-second extremes across all runs."""
import argparse
import csv
import math
from collections import defaultdict
from pathlib import Path
from statistics import median

from PIL import Image, ImageDraw, ImageFont


def series(path):
    data = defaultdict(lambda: defaultdict(list))
    with path.open(newline="") as stream:
        for row in csv.DictReader(stream):
            side, scenario = row["run"].split("/")
            second = int(float(row["t"])) - 120
            if scenario.startswith("soak-") and 0 <= second < 1800:
                for key in ("app_private", "app_ws"):
                    data[side, key, second][scenario].append(float(row[key]) / 1e6)
    for (side, key, second), runs in data.items():
        if len(runs) != 3:
            raise ValueError(f"{side}: expected 3 runs at second {second}")
        values = [value for run in runs.values() for value in run]
        yield (side, key, second), (min(values), median(map(median, runs.values())), max(values))


def plot(path, out, fonts):
    samples = dict(series(path))
    image = Image.new("RGB", (1540, 1000), "#fafbfd")
    draw = ImageDraw.Draw(image)
    ink, muted = "#172838", "#506374"
    colors = {"before": ("#6741A6", "#E4DCF5"), "after": ("#00755B", "#C0EBDF")}

    def label(x, y, value, size=20, color=muted, bold=False, anchor="lm"):
        font = ImageFont.truetype(str(fonts / ("segoeuib.ttf" if bold else "segoeui.ttf")), size)
        draw.text((x, y), value, fill=color, font=font, anchor=anchor)

    label(64, 54, "Rustifly im 30-Minuten-Test", 39, ink, True)
    label(64, 105, "Simulierte Wiedergabe ohne Ton   ·   2 Minuten Aufwärmzeit   ·   Je 3 Durchläufe", 22)
    for x, name, side in [(1120, "Vorher", "before"), (1310, "Nachher", "after")]:
        draw.line((x, 59, x + 43, 59), fill=colors[side][0], width=6)
        label(x + 54, 57, name, 23, ink, True)
    left, right = 139, 1463
    for top, key, title in [(202, "app_private", "Private Bytes"), (600, "app_ws", "Working Set")]:
        bottom = top + 248
        label(64, top - 40, title + " in MB", 25, ink, True)
        both = [a for (_, k, _), a in samples.items() if k == key]
        tick = 5 if max(a[2] for a in both) - min(a[0] for a in both) < 30 else 50
        low = math.floor((min(a[0] for a in both) - 1) / tick) * tick if key == "app_private" else 0
        high = math.ceil((max(a[2] for a in both) + 1) / tick) * tick

        def y(mb):
            return bottom - (mb - low) / (high - low) * (bottom - top)

        def x(sec):
            return left + sec / 1800 * (right - left)

        for mb in range(low, high + 1, tick):
            draw.line((left, y(mb), right, y(mb)), fill="#D6DEE5", width=1)
            label(left - 18, y(mb), str(mb), anchor="rm")
        for minute in range(0, 31, 5):
            pos = x(60 * minute)
            draw.line((pos, top, pos, bottom), fill="#E0E7EB")
            label(pos, bottom + 26, str(minute), anchor="mm")
        for index in (0, 1):
            for side, (line, shade) in colors.items():
                values = [samples[side, key, s] for s in range(1800)]
                if index == 0:
                    for sec, (a, _, b) in enumerate(values):
                        draw.line((x(sec), y(a), x(sec), y(b)), fill=shade, width=2)
                else:
                    draw.line([(x(s), y(m)) for s, (_, m, _) in enumerate(values)], fill=line, width=3)
    label(801, 915, "Minuten nach dem Aufwärmen", 21, ink, True, "mm")
    label(64, 963, "Linien zeigen den Median der drei Sekundenmediane. Die hellen Flächen umfassen alle Messpunkte pro Sekunde.", 21)
    with out.open("xb") as file:
        image.save(file, format="PNG")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("timeline", type=Path)
    parser.add_argument("png", type=Path)
    parser.add_argument("--fonts", type=Path, default=Path("C:/Windows/Fonts"))
    args = parser.parse_args()
    plot(args.timeline, args.png, args.fonts)
