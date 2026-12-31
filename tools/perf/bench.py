"""Isolated Windows release measurements. Never attaches to a running player.

Use frame_probe.exe for counters. With --shots, use rustifly.exe built
with --features demo. All sandbox data apart from results is disposable.
"""
import argparse
import contextlib
import csv
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

import win32con
import win32event
import win32gui
import win32pdh as pdh
import win32process as wp
import win32service as ws

import win_trace as w


@contextlib.contextmanager
def desktop():
    name = f"RustiflyProbe{os.getpid()}_{time.perf_counter_ns()}"
    desk = ws.CreateDesktop(name, 0, win32con.GENERIC_ALL, None)
    try:
        yield name, desk
    finally:
        desk.CloseDesktop()


@contextlib.contextmanager
def isolated(exe, args, session=None):
    with (contextlib.nullcontext(session) if session else desktop()) as (name, desk):
        info = wp.STARTUPINFO()
        info.lpDesktop = name
        proc, thread, pid, _ = wp.CreateProcess(
            str(exe), subprocess.list2cmdline([str(exe), *map(str, args)]),
            None, None, False, win32con.CREATE_NO_WINDOW, None, os.getcwd(), info)
        thread.Close()
        try:
            yield proc, pid, desk
        finally:
            if win32event.WaitForSingleObject(proc, 500) == win32event.WAIT_TIMEOUT:
                # The handle came from this call's own CreateProcess, never a PID lookup.
                wp.TerminateProcess(proc, 1)
                win32event.WaitForSingleObject(proc, 5000)
            proc.Close()


def wait(proc, seconds):
    if win32event.WaitForSingleObject(proc, seconds * 1000) == win32event.WAIT_TIMEOUT:
        raise TimeoutError("probe did not exit")
    if code := wp.GetExitCodeProcess(proc):
        raise RuntimeError(f"probe returned {code}")


def probe_window(desk, pid):
    handles = []
    for hwnd in desk.EnumDesktopWindows():
        if (wp.GetWindowThreadProcessId(hwnd)[1] == pid
                and win32gui.IsWindowVisible(hwnd)
                and (win32gui.IsIconic(hwnd) or win32gui.GetClientRect(hwnd)[2] >= 1000)):
            handles.append(hwnd)
    if len(handles) != 1:
        raise RuntimeError("missing probe window")
    return handles[0]


def minimize(desk, pid, on):
    hwnd = probe_window(desk, pid)
    win32gui.ShowWindow(hwnd, win32con.SW_MINIMIZE if on else win32con.SW_RESTORE)
    if bool(win32gui.IsIconic(hwnd)) != on:
        raise RuntimeError("unexpected probe state")


def gpu_memory(pid):
    query = pdh.OpenQuery()
    try:
        counters = [pdh.AddEnglishCounter(query, rf"\GPU Process Memory(*)\{n} Usage")
                    for n in ("Shared", "Dedicated")]
        pdh.CollectQueryData(query)
        result = []
        for counter in counters:
            data = pdh.GetFormattedCounterArray(counter, pdh.PDH_FMT_LARGE)
            values = [v for k, v in data.items() if k.startswith(f"pid_{pid}_")]
            result.append(sum(values) if values else None)
        return result
    finally:
        pdh.CloseQuery(query)


def probe(exe, profile, folder, name, mode, seconds):
    # No inherited egui scroll offsets, play history or minimized state.
    (profile / "probe.ron").unlink(missing_ok=True)
    (profile / "state/history.json").unlink(missing_ok=True)
    frames = folder / (name + "-frames.csv")
    counters = folder / (name + "-samples.csv")
    print(name, flush=True)
    with isolated(exe, [mode, profile, seconds, frames]) as (proc, pid, desk):
        gpu = w.GPU()
        try:
            start = time.perf_counter()
            a = w.sample(pid, gpu, False)
            size = None
            with counters.open("x", newline="") as out:
                writer = None
                for i in range(1, (seconds - 1) * 4 + 1):
                    if mode == "min" and i in (12, (seconds - 2) * 4):
                        minimize(desk, pid, i == 12)
                    time.sleep(max(0, start + i * .25 - time.perf_counter()))
                    b = w.sample(pid, gpu, False)
                    row = w.interval(pid, a, b)
                    if mode not in ("bare", "data") and i == 8:
                        size = win32gui.GetClientRect(probe_window(desk, pid))[2:]
                        if size != (1920, 1032):
                            raise ValueError(f"{name} unexpected client size {size}")
                    if size:
                        row["width"], row["height"] = size
                    row["t"] = round(b[0] - start, 6)
                    row["creation_us"] = a[1][pid][4] // 10 - 11644473600000000
                    row["shared"], row["dedicated"] = gpu_memory(pid)
                    if writer is None:
                        writer = csv.DictWriter(out, fieldnames=row)
                        writer.writeheader()
                    writer.writerow(row)
                    a = b
        finally:
            gpu.close()
        wait(proc, 12)
    with frames.open() as f:
        rows = list(csv.DictReader(f))
        if (not rows and mode not in ("bare", "data")) or (mode == "stress" and rows[-1]["step"] != "200"):
            raise ValueError(f"{name} incomplete")


def shots(exe, profile, folder, skins, session):
    pages = ("home top-songs new-releases search liked albums artists podcasts episodes "
             "queue settings playlist:pl1 album:alb0 artist:art0 artist-liked:art0 "
             "show:show0 radio:rustifly:dj prerelease lyrics lyrics-fullscreen").split()
    for skin in skins:
        for style in ["dark", "light"]:
            for page in pages:
                path = folder / f"{skin}_{style}_{page.replace(':', '-')}.png"
                flags = ["soloist-audio", "focus", "skin-" + skin, style]
                if page.startswith("lyrics"):
                    flags.append(page)
                    page = "home"
                cmd = ["--demo", "--demo-data", profile, "--demo-size", "1920x1032",
                       "--demo-language", "en", "--demo-page", page, "--demo-show",
                       ",".join(flags), "--demo-shot", path, "--demo-shot-delay", "1200"]
                with isolated(exe, cmd, session) as (proc, _, _):
                    wait(proc, 30)
                if not path.is_file():
                    raise RuntimeError(path)
            print(skin, style, "complete", flush=True)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("exe", type=Path)
    p.add_argument("art", type=Path)
    p.add_argument("folder", type=Path)
    p.add_argument("--scratch", type=Path, required=True)
    p.add_argument("--versus", type=Path, help="second frame probe, alternate which version goes first")
    p.add_argument("--repeat", type=int, default=3)
    p.add_argument("--same-path", action="store_true",
                   help="launch each probe at the same disposable EXE path (Windows)")
    p.add_argument("--start-at", help="resume at a fresh pair, for example min-2")
    p.add_argument("--modes", default="bare:6,data:6,empty:9,required:9,playing:126,pause:18,karaoke:18,min:18,motion:9,stress:92")
    p.add_argument("--shots", help="comma separated skin names")
    p.add_argument("--sources-only", action="store_true", help="prime cover sources without pixel caches")
    p.add_argument("--numeric-pixels-only", action="store_true",
                   help="reproduce the initial partial pixel cache comparison")
    opts = p.parse_args()
    folder = opts.folder.resolve()
    if opts.start_at and (opts.shots or not folder.is_dir()):
        p.error("--start-at requires an existing measurement directory")
    folder.mkdir(exist_ok=bool(opts.start_at), parents=True)
    def prime(profile):
        art = profile / "cache/art"
        art.mkdir(parents=True)
        # images::raster::Batch::key uses 128 buckets named with two hex digits.
        pixel_name = r"pixels-[0-7][0-9]" if opts.numeric_pixels_only else r"pixels-[0-7][0-9a-f]"
        for file in opts.art.iterdir():
            if (re.fullmatch("[0-9a-f]{40}", file.name) or
                    (not opts.shots and not opts.sources_only and
                     re.fullmatch(pixel_name, file.name))) and file.is_file():
                shutil.copyfile(file, art / file.name)
        if not any(art.iterdir()):
            raise ValueError("empty fixture cache")
    exe = opts.exe.resolve(strict=True)
    if opts.shots:
        with tempfile.TemporaryDirectory(dir=opts.scratch, prefix="shots-") as root:
            profile = Path(root)
            prime(profile)
            # Keep one private desktop for the whole series. Each process
            # still exits before the next screenshot starts.
            with desktop() as session:
                shots(exe, profile, folder, opts.shots.split(","), session)
        return
    versions = [(exe, folder)]
    if opts.versus:
        versions = [(exe, folder / "before"), (opts.versus.resolve(strict=True), folder / "after")]
        for _, destination in versions:
            destination.mkdir(exist_ok=bool(opts.start_at))
    with contextlib.ExitStack() as cleanup:
        launch = None
        if opts.same_path:
            scratch = cleanup.enter_context(
                tempfile.TemporaryDirectory(dir=opts.scratch, prefix="launch-"))
            launch = Path(scratch).resolve() / "frame_probe.exe"
        waiting = opts.start_at
        for i in range(opts.repeat):
            for n, spec in enumerate(opts.modes.split(",")):
                mode, length = spec.split(":")
                if waiting:
                    if f"{mode}-{i+1}" != waiting:
                        continue
                    waiting = None
                for binary, destination in versions[::(-1 if (i + n) % 2 else 1)]:
                    print(destination.name, end=" ", flush=True)
                    with tempfile.TemporaryDirectory(dir=opts.scratch, prefix="probe-") as root:
                        profile = Path(root)
                        prime(profile)
                        if launch is not None:
                            shutil.copyfile(binary, launch)
                        probe(launch or binary, profile, destination, f"{mode}-{i+1}", mode, int(length))
    if waiting:
        p.error("unknown --start-at pair")


if __name__ == "__main__":
    main()
