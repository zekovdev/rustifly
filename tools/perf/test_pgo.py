"""Exercise the local profile lifecycle without building or opening the app."""
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import pgo


class ProfileTests(unittest.TestCase):
    def setUp(self):
        context = tempfile.TemporaryDirectory()
        self.addCleanup(context.cleanup)
        self.root = Path(context.name)
        self.art = self.root / "art"
        self.art.mkdir()
        (self.art / "fixture").write_bytes(b"fixture")
        self.scratch = self.root / "scratch"
        self.out = self.root / "path with spaces" / "test.profdata"
        self.out.parent.mkdir()
        self.out.write_bytes(b"previous")
        self.args = ["--scratch", str(self.scratch)]

    def test_build_flags_are_process_local_and_v3_is_opt_in(self):
        with patch.object(pgo, "OUT", self.out), patch.object(subprocess, "run") as run:
            for options in [[], ["--v3"]]:
                pgo.main([*self.args, "--build", *options])
                env = run.call_args.kwargs["env"]
                flags = env["CARGO_ENCODED_RUSTFLAGS"].split("\x1f")
                self.assertIn("target-feature=+crt-static", flags)
                self.assertIn(f"profile-use={self.out.as_posix()}", flags)
                self.assertEqual("target-cpu=x86-64-v3" in flags, bool(options))
                self.assertFalse(Path(env["TEMP"]).exists())

    def test_failed_training_preserves_prior_profile_and_other_runs(self):
        self.scratch.mkdir()
        keep = self.scratch / "other"
        keep.touch()
        with patch.object(pgo, "OUT", self.out), patch.object(pgo, "profdata_tool"), \
                patch.object(subprocess, "run", side_effect=subprocess.CalledProcessError(1, "cargo")):
            with self.assertRaises(subprocess.CalledProcessError):
                pgo.main([*self.args, "--art", str(self.art)])
        self.assertEqual(list(self.scratch.iterdir()), [keep])
        self.assertEqual(self.out.read_bytes(), b"previous")

    def test_training_merges_only_current_run(self):
        def fake_run(command, **kwargs):
            env = kwargs["env"]
            if command[0] == "cargo":
                self.assertIn("profile-generate=", env["CARGO_ENCODED_RUSTFLAGS"])
            elif command[0] == "llvm-profdata":
                self.assertEqual(self.out.read_bytes(), b"previous")
                self.assertEqual(Path(command[3]).read_bytes(), b"recorded")
                Path(command[-1]).write_bytes(b"merged")
            else:
                Path(env["LLVM_PROFILE_FILE"].replace("%p%m", "12")).write_bytes(b"recorded")

        with patch.object(pgo, "OUT", self.out), \
                patch.object(pgo, "profdata_tool", return_value="llvm-profdata"), \
                patch.object(subprocess, "run", side_effect=fake_run):
            pgo.main([*self.args, "--art", str(self.art)])
        self.assertEqual(self.out.read_bytes(), b"merged")
        self.assertEqual(list(self.scratch.iterdir()), [])
