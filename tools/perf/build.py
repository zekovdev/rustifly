"""Build a local x64 Windows candidate and check the same source offline."""
from pathlib import Path
import argparse
import json
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]


def compile_executable(args, kind, output):
    command = ["cargo", *args, "--locked", "--offline", "--message-format=json-render-diagnostics"]
    artifact = None
    with subprocess.Popen(command, cwd=ROOT, stdout=subprocess.PIPE,
                          text=True, encoding="utf-8") as proc:
        for line in proc.stdout:
            message = json.loads(line)
            if (message.get("reason") == "compiler-artifact" and message.get("executable")
                    and message["target"]["name"] == "rustifly" and kind in message["target"]["kind"]):
                artifact = Path(message["executable"])
    if proc.returncode or artifact is None:
        raise SystemExit(f"Build failed for {kind}.")
    if not artifact.is_file() or output == artifact:
        raise SystemExit("Missing or invalid build output.")
    return artifact


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("baseline", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--jobs", default="4")
    args = parser.parse_args()
    baseline = args.baseline.resolve(strict=True)
    output = args.output.resolve()
    release = compile_executable(["build", "--release", "--target", "x86_64-pc-windows-msvc",
                                  "--bin", "rustifly", "-j", args.jobs], "bin", baseline)
    probe = compile_executable(["test", "--lib", "--all-features", "--no-run", "-j", args.jobs],
                               "lib", baseline)
    subprocess.run([sys.executable, "-B", "tools/perf/verify.py", baseline, probe, output],
                   cwd=ROOT, check=True)
    print(f"Checked Windows build at {release}")


if __name__ == "__main__":
    main()
