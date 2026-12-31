"""Check test isolation even when Cargo exits early or cannot launch."""
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import run_tests


class TestRunner(unittest.TestCase):
    def test_child_files_and_unowned_cache(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            shared = root / "existing"
            shared.mkdir()
            keep = shared / "keep"
            keep.touch()
            for cache, code in [("", 0), (str(shared), 101)]:
                def cargo(command, *, cwd, env):
                    self.assertEqual(command, ["cargo", "test", "--locked", "--lib"])
                    self.assertEqual(cwd, run_tests.ROOT)
                    folder = Path(env["TEMP"])
                    self.assertEqual(folder.parent, root.resolve())
                    self.assertEqual(env["TEMP"], env["TMP"])
                    self.assertEqual(env["TMPDIR"], env["TMP"])
                    (folder / "test-profile").mkdir()
                    target = Path(env["CARGO_TARGET_DIR"])
                    self.assertEqual(target, shared if cache else folder / "target")
                    target.mkdir(exist_ok=True)
                    return subprocess.CompletedProcess(command, code)

                with patch.dict(os.environ, CARGO_TARGET_DIR=cache), \
                        patch.object(subprocess, "run", side_effect=cargo):
                    self.assertEqual(run_tests.main(["--scratch", tmp, "--", "--lib"]), code)
                self.assertEqual(list(root.iterdir()), [shared])
                self.assertTrue(keep.exists())

    def test_spawn_failure_removes_the_suite(self):
        with tempfile.TemporaryDirectory() as tmp, \
                patch.object(subprocess, "run", side_effect=FileNotFoundError):
            with self.assertRaises(FileNotFoundError):
                run_tests.main(["--scratch", tmp])
            self.assertEqual(list(Path(tmp).iterdir()), [])
