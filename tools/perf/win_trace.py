"""Windows counters for a single Rustifly instance. No commands or media metadata.
Run with Python 3.12 and pywin32. Outputs are measurement data, never scratch files.
"""
import argparse
import csv
import ctypes as ct
import os
import time
from ctypes import wintypes as w
from pathlib import Path
from uuid import UUID

import win32gui as gui
import win32pdh as pdh
import win32process as wp

P = ct.c_void_p
U = ct.c_uint
I = ct.c_int
L = ct.c_long
ref = ct.byref


def guid(s):
    return ct.create_string_buffer(UUID(s).bytes_le)


def call(obj, n, types, *args):
    fn = ct.WINFUNCTYPE(L, P, *types)(ct.cast(obj, ct.POINTER(ct.POINTER(P)))[0][n])
    code = fn(obj, *args)
    if code < 0:
        raise OSError(hex(code & 4294967295))


def qi(obj, s):
    x = P()
    call(obj, 0, [P, P], guid(s), ref(x))
    return x


ole = ct.oledll.ole32
ole.CoInitialize(None)


def audio(device_index=None):
    objects = []
    out = {}
    try:
        en, device, mgr, sessions = (P(), P(), P(), P())
        ole.CoCreateInstance(guid('BCDE0395-E52F-467C-8E3D-C4579291692E'),
                             None, 1, guid('A95664D2-9614-4F35-A746-DE8DB63617E6'), ref(en))
        objects.append(en)
        if device_index is None:
            call(en, 4, [I, I, P], 0, 1, ref(device))
            objects.append(device)
        else:
            coll = P()
            call(en, 3, [I, U, P], 0, 1, ref(coll))
            objects.append(coll)
            count = U()
            call(coll, 3, [P], ref(count))
            if device_index >= count.value:
                return None
            call(coll, 4, [U, P], device_index, ref(device))
            objects.append(device)
        call(device, 3, [P, U, P, P], guid('77AA99A0-1BD6-484F-8BC7-2C654C9A9B6F'), 23, None, ref(mgr))
        objects.append(mgr)
        call(mgr, 5, [P], ref(sessions))
        objects.append(sessions)
        n = I()
        call(sessions, 3, [P], ref(n))
        for j in range(n.value):
            ctrl = P()
            call(sessions, 4, [I, P], j, ref(ctrl))
            objects.append(ctrl)
            c = qi(ctrl, 'BFB7FF88-7239-4FC9-8FA2-07C950BE9C6D')
            objects.append(c)
            pid = U()
            call(c, 14, [P], ref(pid))
            state = U()
            call(c, 3, [P], ref(state))
            if not pid.value:
                continue
            peak = ct.c_float()
            m = qi(ctrl, 'C02216F6-8C67-4B5B-9D00-D008E73E0064')
            objects.append(m)
            call(m, 3, [P], ref(peak))
            out[pid.value] = max((state.value == 1, peak.value), out.get(pid.value, (False, 0)))
    finally:
        for obj in reversed(objects):
            if obj:
                call(obj, 2, [])
    return out


k = ct.windll.kernel32
LOGICAL_CPUS = os.cpu_count()
k.CreateToolhelp32Snapshot.restype = P
k.OpenProcess.restype = P


class Entry(ct.Structure):
    _fields_ = [
        ('size', w.DWORD), ('usage', w.DWORD), ('id', w.DWORD), ('heap', ct.c_size_t),
        ('mod', w.DWORD), ('threads', w.DWORD), ('parent', w.DWORD), ('base', w.LONG),
        ('flags', w.DWORD), ('file', w.WCHAR * 260),
    ]


class Mem(ct.Structure):
    _fields_ = [('size', w.DWORD), ('faults', w.DWORD)] + [
        (s, ct.c_size_t) for s in 'peak working p1 p2 p3 p4 pf ppf commit private shared'.split()
    ]


def processes():
    h = w.HANDLE(k.CreateToolhelp32Snapshot(2, 0))
    d = Entry()
    d.size = ct.sizeof(d)
    result = {}
    try:
        ok = k.Process32FirstW(h, ref(d))
        while ok:
            result[d.id] = (d.file.lower(), d.parent, d.threads)
            ok = k.Process32NextW(h, ref(d))
    finally:
        k.CloseHandle(h)
    return result


def family(pid):
    ps = processes()
    if pid not in ps:
        raise ProcessLookupError(pid)
    # Toolhelp retains the original parent PID after a parent exits. Windows
    # may already have reused that number for a new probe. Check every edge,
    # not just the root, before admitting any descendant or its GPU counters.
    data = {pid: mem(pid)}
    pending = [pid]
    while pending:
        parent = pending.pop()
        for child, (_, par, _) in ps.items():
            if par != parent or child in data:
                continue
            child_info = mem(child)
            if child_info[4] >= data[parent][4]:
                data[child] = child_info
                pending.append(child)
    return data, {i for i in data if ps[i][0] == 'soloist.exe'}, ps[pid][2]


def mem(pid):
    h = w.HANDLE(k.OpenProcess(1040, False, pid))
    if not h:
        raise ProcessLookupError(pid)
    try:
        m = Mem()
        m.size = ct.sizeof(m)
        if not k.K32GetProcessMemoryInfo(h, ref(m), m.size):
            raise ct.WinError()
        begin, end, kern, user = (ct.c_ulonglong() for _ in range(4))
        if not k.GetProcessTimes(h, ref(begin), ref(end), ref(kern), ref(user)):
            raise ct.WinError()
        # CPU time can be quantized to a scheduler tick. Keep cycle counts
        # separate: they are useful for short trials, but aren't wall time.
        cycles = ct.c_ulonglong()
        if not k.QueryProcessCycleTime(h, ref(cycles)):
            raise ct.WinError()
        # PROCESS_MEMORY_COUNTERS_EX2: PrivateUsage is commit, not the
        # private resident RAM shown by Task Manager. Keep both. Older
        # Windows versions can leave the extended fields unpopulated.
        return (m.commit, m.working, m.faults, (kern.value + user.value) / 10000000.0,
                begin.value, cycles.value, m.private if m.private or not m.working else None)
    finally:
        k.CloseHandle(h)


def window(pid):
    found = []

    def visit(hwnd, _):
        if wp.GetWindowThreadProcessId(hwnd)[1] == pid and gui.IsWindowVisible(hwnd):
            x, y = gui.GetClientRect(hwnd)[2:]
            found.append((x * y, hwnd, x, y))
    gui.EnumWindows(visit, None)
    if not found:
        return ('hidden', 0, 0)
    _, h, x, y = max(found)
    return ('min' if gui.IsIconic(h) else 'front' if gui.GetForegroundWindow() == h else 'back', x, y)


class GPU:

    def __init__(self):
        self.q = pdh.OpenQuery()
        self.c = pdh.AddEnglishCounter(self.q, '\\GPU Engine(*)\\Running Time')
        self.count()

    def count(self):
        pdh.CollectQueryData(self.q)
        return pdh.GetFormattedCounterArray(self.c, pdh.PDH_FMT_LARGE)

    def close(self):
        pdh.CloseQuery(self.q)


def sample(pid, gpu, live):
    raw = gpu.count()
    ts = time.perf_counter()
    data, soloists, threads = family(pid)
    ids = data.keys()
    engines = {s: v for s, v in raw.items() if s.startswith('pid_') and int(s.split('_')[1]) in ids}
    peak = -1
    if live:
        for i in range(32):
            dev = audio(i)
            if dev is None:
                break
            peak = max(peak, max((dev[p][1] for p in ids if p in dev), default=-1))
    return (ts, data, soloists, engines, threads, window(pid) if live else ('demo', 0, 0), peak)


def interval(pid, a, b):
    ts, d, s, eng, threads, (state, x, y), level = b
    dt = ts - a[0]
    if pid not in a[1] or d[pid][4] != a[1][pid][4]:
        raise ProcessLookupError(pid)
    continuing = {i for i in d if i in a[1] and d[i][4] == a[1][i][4]}
    r = dict(elapsed=dt, state=state, width=x, height=y, peak=level, threads=threads,
             logical_cpus=LOGICAL_CPUS,
             soloist_count=len(s), stable=int(a[1].keys() == continuing == d.keys() and state == a[5][0]))
    for label, group in [('app', {pid}), ('solo', s), ('pair', {pid} | s), ('tree', set(d))]:
        for key, idx in [('private', 0), ('ws', 1)]:
            r[label + '_' + key] = sum(d[i][idx] for i in group)
        r[label + '_private_ws'] = (sum(d[i][6] for i in group)
                                    if all(d[i][6] is not None for i in group) else None)
        for key, idx, scale in [('faults', 2, 1), ('cpu', 3, 100), ('cycles_per_s', 5, 1)]:
            diff = sum(d[i][idx] - a[1][i][idx] for i in group if i in continuing)
            r[label + '_' + key] = diff * scale / dt
        # PDH running times use 100 ns units. Add activity on the same
        # adapter and engine, then report the busiest engine per group.
        sums = {}
        stable_group = continuing & group
        for key, v in eng.items():
            if key in a[3] and int(key.split('_')[1]) in stable_group:
                engine = key.split('_', 2)[2]
                sums[engine] = sums.get(engine, 0) + max(0, v - a[3][key])
        r[label + '_gpu'] = max(sums.values()) / 100000.0 / dt if sums else None
    return r


def log(pid, duration, path, period=1, live=True):
    gpu = GPU()
    try:
        a = sample(pid, gpu, live)
        start = a[0]
        with open(path, 'x', newline='') as f:
            writer = None
            for i in range(1, round(duration / period) + 1):
                time.sleep(max(0, start + i * period - time.perf_counter()))
                b = sample(pid, gpu, live)
                r = interval(pid, a, b)
                r['t'] = round(b[0] - start, 6)
                if not writer:
                    writer = csv.DictWriter(f, fieldnames=r.keys())
                    writer.writeheader()
                writer.writerow(r)
                f.flush()
                a = b
                if i == 1 or i % 120 == 0:
                    print('s', r['t'], r['state'], 'private MiB', round(r['app_private'] / 2**20, 2),
                          'pair', round(r['pair_private'] / 2**20, 2), 'signal', r['peak'] > 0,
                          flush=True)
    finally:
        gpu.close()


if __name__ == '__main__':
    p = argparse.ArgumentParser()
    p.add_argument('pid', type=int)
    p.add_argument('seconds', type=int)
    p.add_argument('csv', type=Path)
    p.add_argument('--period', type=float, default=1)
    args = p.parse_args()
    ct.windll.user32.SetProcessDPIAware()
    log(args.pid, args.seconds, args.csv, args.period)
