"""Run one Cargo test suite in a disposable directory, including child processes."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("flags", nargs=argparse.REMAINDER, help="-- followed by cargo test flags")
    opts = parser.parse_args()
    args = opts.flags
    if args and args[0] == "--":
        args.pop(0)
    root = opts.scratch.resolve(strict=True)
    with tempfile.TemporaryDirectory(dir=root, prefix="suite-") as tmp:
        env = dict(os.environ, TEMP=tmp, TMP=tmp, TMPDIR=tmp)
        env.setdefault("CARGO_TARGET_DIR", str(root / "target"))
        result = subprocess.run(["cargo", "+stable", "test", "--locked", *args], env=env)
        return result.returncode


if __name__ == "__main__":
    raise SystemExit(main())
