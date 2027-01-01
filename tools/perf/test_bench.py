"""Verify the release fixture without starting a player or creating a desktop."""
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import bench
import compare_release
import report


class FixtureTests(unittest.TestCase):
    def test_budget_rejects_regressions_even_when_the_rounded_cpu_is_zero(self):
        data = [dict(mode=mode, trial=1, build=build, seconds=4.25,
                     peak_private_ws_bytes=25_000_000, logical_cpus=16, cpu_system_pct=0.0,
                     cover_bytes=4030464, frame_count=int(mode == "playing"))
                for mode in ("pause", "playing") for build in ("before", "after")]
        self.assertEqual(list(compare_release.budget_errors(data)), [])
        data[1].update(cpu_system_pct=0.00001, peak_private_ws_bytes=25_000_001)
        data[3].update(cpu_system_pct=.05)
        errors = list(compare_release.budget_errors(data))
        self.assertEqual(len(errors), 3)
        self.assertIn("25,000,001", errors[0])
        self.assertIn("CPU increased", errors[1])
        self.assertIn("playing", errors[2])

    def test_budget_requires_both_modes_complete_counters_and_matching_content(self):
        data = [dict(mode="playing", trial=1, build=build, seconds=4.25,
                     peak_private_ws_bytes=20_000_000, logical_cpus=16, cpu_system_pct=.01,
                     cover_bytes=4030464, frame_count=8) for build in ("before", "after")]
        for missing in (dict(peak_private_ws_bytes=None), dict(cpu_system_pct=float("nan")),
                        dict(cover_bytes=1), dict(frame_count=0)):
            with self.subTest(missing=missing):
                errors = list(compare_release.budget_errors([data[0], data[1] | missing]))
                self.assertEqual(len(errors), 2)
                self.assertIn("pause: missing", errors[0])
                self.assertIn("playing:", errors[1])

    def test_summary_uses_recorded_cpu_count_and_handles_legacy_logs(self):
        samples = [dict(t=3+i/4, elapsed=.25, width="1920", height="1032",
                        stable="1", soloist_count="0", tree_cpu=".8", tree_private=2**20,
                        tree_ws=2**21, tree_cycles_per_s=2_000_000, tree_gpu=0,
                        creation_us=0) for i in range(5)]
        frames = [dict(epoch_us=0, issued_us=1000, covers=1, pending="0", renderer="mock")]

        def summarize():
            with patch.object(compare_release, "rows", side_effect=[frames, samples]):
                return compare_release.summarize(Path("test"), "playing", 1, 5)

        legacy = summarize()
        self.assertIsNone(legacy["cpu_system_pct"])
        self.assertIsNone(legacy["peak_private_ws_bytes"])
        self.assertIsNone(legacy["private_ws_mib"])
        for sample in samples:
            sample.update(logical_cpus="16", tree_private_ws=2**19)
        current = summarize()
        self.assertAlmostEqual(current["cpu_system_pct"], .05)
        self.assertAlmostEqual(current["private_ws_mib"], .5)
        samples[2]["tree_private_ws"] = 25_000_001
        self.assertEqual(summarize()["peak_private_ws_bytes"], 25_000_001)
        samples[2]["tree_private_ws"] = ""
        self.assertIsNone(summarize()["peak_private_ws_bytes"])
        samples[0]["logical_cpus"] = "8"
        with self.assertRaises(ValueError):
            summarize()

    @unittest.skipUnless(sys.platform == "win32", "Windows process counters")
    def test_recycled_parent_ids_do_not_pull_in_unrelated_process_trees(self):
        import win_trace

        ps = {1: ("app.exe", 0, 7), 2: ("soloist.exe", 1, 1),
              3: ("unrelated.exe", 1, 1), 4: ("child.exe", 3, 1),
              5: ("stale.exe", 2, 1), 6: ("helper.exe", 2, 1)}
        starts = {1: 20, 2: 30, 3: 10, 5: 25, 6: 30}
        with patch.object(win_trace, "processes", return_value=ps), patch.object(
            win_trace, "mem", side_effect=lambda i: (0, 0, 0, 0, starts[i], 0, 0)
        ):
            data, solo, threads = win_trace.family(1)
        self.assertEqual((set(data), solo, threads), ({1, 2, 6}, {2}, 7))

    @unittest.skipUnless(sys.platform == "win32", "Windows process counters")
    def test_reused_child_pid_does_not_subtract_the_previous_cpu_time(self):
        import win_trace

        def sample(t, created, cpu):
            processes = {10: (80, 65, 1, t, 1, 0, 47), 11: (40, 35, 1, cpu, created, 0, 20)}
            return t, processes, {11}, {}, 2, ("demo", 0, 0), 0

        values = win_trace.interval(10, sample(0, 2, 90), sample(1, 3, 0))
        self.assertEqual(values["stable"], 0)
        self.assertEqual(values["tree_cpu"], 100)

    @unittest.skipUnless(sys.platform == "win32", "Windows process counters")
    def test_resident_private_bytes_include_children_and_preserve_missing_data(self):
        import win_trace

        def sample(t, child_ws):
            processes = {10: (80, 65, 1, 0, 1, 0, 47), 11: (40, 35, 1, 0, 2, 0, child_ws)}
            return t, processes, {11}, {}, 2, ("demo", 0, 0), 0

        values = win_trace.interval(10, sample(0, 20), sample(1, 25))
        self.assertEqual(values["app_private_ws"], 47)
        self.assertEqual(values["tree_private_ws"], 72)
        self.assertEqual(values["tree_private"], 120)
        self.assertEqual(values["tree_ws"], 100)
        missing = win_trace.interval(10, sample(0, 20), sample(1, None))
        self.assertIsNone(missing["tree_private_ws"])
        self.assertEqual(missing["app_private_ws"], 47)

    def test_start_phases_include_process_offset_and_outstanding_covers(self):
        frames = [
            dict(begin_us=1000, built_us=2300, issued_us=4000, covers=0, pending=0),
            dict(issued_us=9000, covers=99, pending=1),
            dict(issued_us=14_000, covers=99, pending=0),
            dict(issued_us=2_100_000, covers=99, pending=0),
        ]
        times = report.startup(frames, 1000, True)
        self.assertEqual(times["first_submit_ms"], 5)
        self.assertEqual(times["covers_submit_ms"], 15)
        self.assertEqual(times["pre_ui_ms"], 2)
        self.assertEqual(times["first_ui_ms"], 1.3)
        self.assertEqual(times["first_gl_ms"], 1.7)
        self.assertEqual(times["remaining_covers_ms"], 10)
        self.assertNotIn("covers_submit_ms", report.startup(frames, 1000, False))
        self.assertNotIn("covers_submit_ms", report.startup(frames[:1], 1000, True))

    def test_same_launch_path_switches_bytes_and_cleans_up(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            art = root / "art"
            art.mkdir()
            (art / ("e" * 40)).touch()
            old, new = root / "old.exe", root / "new.exe"
            old.write_bytes(b"a")
            new.write_bytes(b"b")
            seen = []

            def observe(exe, *_):
                seen.append((exe, exe.read_bytes()))

            argv = ["bench", str(old), str(art), str(root / "out"), "--scratch", work,
                    "--versus", str(new), "--same-path", "--repeat", "2", "--modes", "playing:8"]
            with patch.object(sys, "argv", argv), patch.object(bench, "probe", observe):
                bench.main()
            self.assertEqual(len({exe for exe, _ in seen}), 1)
            self.assertEqual([data for _, data in seen], [b"a", b"b", b"b", b"a"])
            self.assertFalse(seen[0][0].exists())

    def test_pixel_cache_uses_all_128_hex_buckets(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            art = root / "art"
            art.mkdir()
            source = "e" * 40
            expected = {source} | {f"pixels-{i:02x}" for i in range(128)}
            for name in expected | {"pixels-80", "pixels-ff", "pixels-01.part", "other"}:
                (art / name).touch()
            seen = set()

            def observe(exe, profile, *args):
                seen.update(p.name for p in (profile / "cache/art").iterdir())

            argv = ["bench", sys.executable, str(art), str(root / "out"),
                    "--scratch", work, "--repeat", "1", "--modes", "playing:9"]
            with patch.object(sys, "argv", argv), patch.object(bench, "probe", observe):
                bench.main()
            self.assertSetEqual(seen, expected)


if __name__ == "__main__":
    unittest.main()
