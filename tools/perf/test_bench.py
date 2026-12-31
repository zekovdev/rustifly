"""Verify the release fixture without starting a player or creating a desktop."""
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

import bench
import report


class FixtureTests(unittest.TestCase):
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
