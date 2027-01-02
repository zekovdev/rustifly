"""Compare two signed portable Windows builds on isolated sign-in desktops.

Run from the project root with TEMP and TMP in D:/Temp/rustifly/rustifly-<run>.
Pass the old and new executables, version numbers and an empty output folder.
"""
import argparse
import csv
import ctypes
import hashlib
import json
import os
from pathlib import Path
import shutil
import statistics
import sys
import tempfile
import time

sys.path.insert(0, str(Path("tools/perf").resolve()))
import bench
import win_trace as w
import win32event
import win32gui as gui
import win32process as wp

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("old", type=Path)
parser.add_argument("new", type=Path)
parser.add_argument("before")
parser.add_argument("after")
parser.add_argument("out", type=Path)
args = parser.parse_args()
out = args.out
out.mkdir(exist_ok=True)
scratch = Path(os.environ["TEMP"]).resolve()
assert scratch.parent == Path("D:/Temp/rustifly") and scratch.name.startswith("rustifly-")
assert not list(out.iterdir())
clock = time.perf_counter
def now():
    t = ctypes.c_uint64()
    ctypes.windll.kernel32.GetSystemTimePreciseAsFileTime(ctypes.byref(t))
    return t.value

def residency(proc):
    # Only count resident pages of the child we created, after the timed run.
    # Shared marks potentially shareable mappings, not uniquely owned RAM.
    pages = (ctypes.c_size_t * 262145)()
    if not ctypes.windll.kernel32.K32QueryWorkingSet(
            ctypes.c_void_p(int(proc)), ctypes.byref(pages), ctypes.sizeof(pages)):
        raise ctypes.WinError()
    shareable = sum(bool(page & 0x100) for page in pages[1:pages[0]+1])
    return {"shareable_mb":shareable*4096/1e6,
            "private_resident_mb":(pages[0]-shareable)*4096/1e6}

def run(root, binary, seconds, label, index, desktop):
    exe = root / "rustifly.exe"
    if not exe.exists():
        shutil.copyfile(binary, exe)
    sha = hashlib.sha256(exe.read_bytes()).hexdigest()
    (root / "rustifly-portable.txt").write_text("rustifly-portable-v1")
    data = root / "rustifly-data"
    data.mkdir()
    try:
        for folder in ("config","state","cache"):
            (data / folder).mkdir()
        (data / "state/app.ron").write_text("{}")
        (data / "config/settings.json").write_text(json.dumps(dict(
            check_for_updates=False,update_automatically=False)))
        rows = []
        with bench.isolated(exe, [], desktop) as (proc,pid,desk):
            start = clock()
            hwnd = None
            while hwnd is None:
                if clock() - start > 10 or win32event.WaitForSingleObject(proc,0) == 0:
                    raise RuntimeError("no main window, code "+str(wp.GetExitCodeProcess(proc)))
                try:
                    handles = desk.EnumDesktopWindows()
                except bench.win32gui.error as err:
                    if err.winerror != 0:
                        raise
                    handles = ()
                for h in handles:
                    if wp.GetWindowThreadProcessId(h)[1] != pid or not gui.IsWindowVisible(h):
                        continue
                    size = gui.GetClientRect(h)[2:]
                    if size[0] >= 700 and size[1] >= 480 and not gui.IsIconic(h):
                        hwnd = h
                        break
                if hwnd is None:
                    time.sleep(.001)
            shown = now()
            born = w.mem(pid)[4]
            ms = (shown-born)/10000
            # A visible window might still be busy with startup. Ask the
            # owning UI thread to process WM_NULL before sampling idle load.
            gui.SendMessageTimeout(hwnd, 0, 0, 0, 2, 5000)
            responding_ms = (now() - born) / 10000
            print(label,index,"visible",ms,size,flush=True)
            time.sleep(2)
            gpu = w.GPU()
            try:
                a = w.sample(pid,gpu,False)
                begin = clock()
                for i in range(1,4*seconds+1):
                    time.sleep(max(0,begin+i*.25-clock()))
                    b = w.sample(pid,gpu,False)
                    row = w.interval(pid,a,b)
                    assert not row["soloist_count"] and gui.IsWindowVisible(hwnd)
                    assert gui.GetClientRect(hwnd)[2:] == size
                    rows.append(dict(version=label,run=index,t=b[0]-begin,**{
                        k:row[k] for k in ("elapsed","app_private","app_ws","app_cpu","app_gpu","app_cycles_per_s","app_faults","soloist_count")}))
                    a = b
            finally:
                gpu.close()
            assert (data / "state/credential-profile").exists()
            state = data / "state/session.json"
            if state.exists():
                assert not json.loads(state.read_text(encoding="utf-8")).get("recent_contexts")
            assert not (data / "state/credential-profile-source").exists()
            extra = residency(proc)
            cfg = json.loads((data / "config/settings.json").read_text(encoding="utf-8"))
            assert cfg.get("newest_run") == label, cfg.get("newest_run")
            assert not cfg.get("check_for_updates")
            assert not cfg.get("update_automatically")
            # Exercise the single-instance handoff only after sampling.
            # The second copy must exit successfully and leave the first
            # window responsive on this same test desktop.
            launched = clock()
            with bench.isolated(exe, [], desktop) as (second, _, _):
                bench.wait(second, 5)
                handoff_ms = (clock() - launched) * 1000
            assert wp.GetWindowThreadProcessId(hwnd)[1] == pid
            gui.SendMessageTimeout(hwnd, 0, 0, 0, 2, 5000)
            gui.PostMessage(hwnd,0x10,0,0)
            win32event.WaitForSingleObject(proc,600)
        active = rows
        gpu_ok = all(r["app_gpu"] is not None for r in active)
        def rate(k):
            return sum(r[k]*r["elapsed"] for r in active)/sum(r["elapsed"] for r in active)
        def mb(k):
            return statistics.median(r[k] for r in active)/1e6
        stats = dict(version=label,run=index,sha256=sha,seconds=seconds,width=size[0],
            height=size[1],start_ms=ms,private_mb=mb("app_private"),ws_mb=mb("app_ws"),
            cpu_one_core=rate("app_cpu"),gpu=rate("app_gpu") if gpu_ok else None,
            cpu_machine=rate("app_cpu")/w.LOGICAL_CPUS,logical_cpus=w.LOGICAL_CPUS,
            cycles_per_s=rate("app_cycles_per_s"),faults_per_s=rate("app_faults"))
        stats.update(extra)
        stats.update(responding_ms=responding_ms, handoff_ms=handoff_ms)
        stats["exe_bytes"] = exe.stat().st_size
        return stats,rows
    finally:
        shutil.rmtree(data)

def write(name,items):
    with (out / name).open("x",newline="") as file:
        writer=csv.DictWriter(file,fieldnames=items[0])
        writer.writeheader()
        writer.writerows(items)

with tempfile.TemporaryDirectory(dir=scratch,prefix="comparison-") as directory, bench.desktop() as desktop:
    root = Path(directory)
    versions = [(args.before, args.old.resolve()), (args.after, args.new.resolve())]
    stats, raw = [], []
    for i in range(8):
        for slot in ([0, 1] if i % 2 == 0 else [1, 0]):
            sub = root / str(slot)
            sub.mkdir(exist_ok=True)
            label, exe = versions[slot]
            result, samples = run(sub, exe, 4, label, i, desktop)
            if i:
                stats.append(result)
                raw.extend(samples)
    assert len({(row['width'], row['height']) for row in stats}) == 1
    write("runs.csv", stats)
    write("samples.csv", raw)
