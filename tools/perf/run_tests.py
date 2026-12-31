"""Run one Cargo test suite in a disposable directory, including child processes."""
import argparse
import os
from pathlib import Path
import subprocess
import tempfile


ROOT = Path(__file__).resolve().parents[2]


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("flags", nargs=argparse.REMAINDER, help="-- followed by cargo test flags")
    opts = parser.parse_args(argv)
    args = opts.flags
    if args and args[0] == "--":
        args.pop(0)
    root = opts.scratch.resolve()
    root.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=root, prefix="suite-") as tmp:
        env = dict(os.environ, TEMP=tmp, TMP=tmp, TMPDIR=tmp)
        # A caller-supplied cache belongs to the caller. Otherwise the build,
        # fixtures and any child-process profiles have the same lifetime.
        if not env.get("CARGO_TARGET_DIR"):
            env["CARGO_TARGET_DIR"] = str(Path(tmp) / "target")
        # Let Cargo use the compiler pinned by rust-toolchain.toml.
        result = subprocess.run(["cargo", "test", "--locked", *args], cwd=ROOT, env=env)
        return result.returncode


if __name__ == "__main__":
    raise SystemExit(main())
